package rest.daly.cinema.player

import android.graphics.SurfaceTexture
import android.opengl.EGL14.*
import android.opengl.EGLConfig
import android.opengl.EGLExt
import android.opengl.EGLSurface
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.Process
import android.util.Log
import android.view.Surface
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.abs
import rest.daly.cinema.core.NeuralNet
import rest.daly.cinema.core.Upscale

/** Контекст OpenGL ES 3 без сторонних обёрток. Живёт на одном потоке */
internal class Egl {
    private val display = eglGetDisplay(EGL_DEFAULT_DISPLAY)
    private val config: EGLConfig
    private val context: android.opengl.EGLContext
    /** Пока окна нет, рисовать можно и без него: для этого — поверхность в одну точку */
    private val spot: EGLSurface
    init {
        if (!eglInitialize(display, IntArray(1), 0, IntArray(1), 0)) error("нет EGL")
        val found = arrayOfNulls<EGLConfig>(1)
        eglChooseConfig(display, intArrayOf(EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_RENDERABLE_TYPE, EGLExt.EGL_OPENGL_ES3_BIT_KHR, EGL_SURFACE_TYPE, EGL_WINDOW_BIT or EGL_PBUFFER_BIT, EGL_NONE), 0, found, 0, 1, IntArray(1), 0)
        config = found[0] ?: error("нет OpenGL ES 3")
        context = eglCreateContext(display, config, EGL_NO_CONTEXT, intArrayOf(EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE), 0)
        if (context == EGL_NO_CONTEXT) error("нет OpenGL ES 3")
        spot = eglCreatePbufferSurface(display, config, intArrayOf(EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE), 0)
        use(null)
    }
    fun window(s: Surface): EGLSurface? = runCatching { eglCreateWindowSurface(display, config, s, intArrayOf(EGL_NONE), 0) }.getOrNull()?.takeIf { it != EGL_NO_SURFACE }
    fun use(s: EGLSurface?): Boolean = (s ?: spot).let { eglMakeCurrent(display, it, it, context) }
    fun size(s: EGLSurface): Pair<Int, Int> { val v = IntArray(2); eglQuerySurface(display, s, EGL_WIDTH, v, 0); eglQuerySurface(display, s, EGL_HEIGHT, v, 1); return v[0] to v[1] }
    /** `at` — когда показать, по часам System.nanoTime */
    fun swap(s: EGLSurface, at: Long?): Boolean { if (at != null) EGLExt.eglPresentationTimeANDROID(display, s, at); return eglSwapBuffers(display, s) }
    fun drop(s: EGLSurface) { use(null); eglDestroySurface(display, s) }
    fun close() { eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT); eglDestroySurface(display, spot); eglDestroyContext(display, context); eglReleaseThread() }
}

/**
 * Свой поток видеоядра между декодером и экраном: декодер пишет кадры в `input`, отсюда они уходят в окно плеера дорисованными.
 * ExoPlayer отпускает кадр заранее, до 50 мс, и подписывает, когда его показать: если сеть укладывается, звук и картинка сходятся так же, как без неё.
 */
internal class Engine(private val told: Told) {
    /** Всё — на главном потоке */
    interface Told {
        fun ready(input: Surface)
        /** Кадр показан: сколько занял и сколько времени есть на кадр, мс; `net` — сеть уже в работе */
        fun frame(cost: Float, step: Float, net: Boolean)
        /** Сеть не собралась или не поместилась; `all` — видеоядро не годится вовсе */
        fun failed(all: Boolean)
    }
    private val thread = HandlerThread("upscale", Process.THREAD_PRIORITY_DISPLAY).apply { start() }
    private val on = Handler(thread.looper)
    private val main = Handler(Looper.getMainLooper())
    private lateinit var egl: Egl
    private lateinit var painter: Painter
    private lateinit var frames: SurfaceTexture
    private lateinit var input: Surface
    private var texture = 0
    private var window: Window? = null
    private var net: Painter.Loaded? = null
    private var coming: Painter.Loaded? = null
    private var w = 0; private var h = 0
    private var pending = 0
    private var asked = false
    private var stamp = 0L
    private val matrix = FloatArray(16)
    /** Частота, которую назвал файл; 0 — меряем сами */
    private var named = 0f
    private val stamps = ArrayDeque<Long>()
    private var measured = 0f
    private var rated = 0f
    private var dead = false

    init {
        on.post {
            guard {
                egl = Egl(); painter = Painter()
                texture = Painter.external()
                frames = SurfaceTexture(texture)
                frames.setOnFrameAvailableListener({ pending++; if (!asked) { asked = true; on.post { asked = false; next() } } }, on)
                input = Surface(frames)
                main.post { told.ready(input) }
            }
        }
    }
    /** Отказала сеть — дальше кадр идёт как есть, пока не дадут другую; отказало что-то без сети — видеоядро не годится */
    private inline fun guard(work: () -> Unit) {
        if (dead) return
        try { work() } catch (e: RuntimeException) {
            Log.w("upscale", "${e.message}")
            val all = net == null && coming == null
            net?.free(); coming?.free(); net = null; coming = null
            if (all) dead = true
            main.post { told.failed(all) }
        }
    }

    /** Размер кадра и его частота на нынешней скорости: 0 — неизвестна */
    fun source(width: Int, height: Int, fps: Float) = on.post { if (width != w || height != h || fps != named) { stamps.clear(); measured = 0f; rated = 0f }; w = width; h = height; named = fps }
    /** Прежняя сеть работает, пока новая собирается */
    fun use(load: () -> NeuralNet) = on.post { guard { coming?.free(); coming = painter.Loaded(load()); build() } }
    private fun build() {
        val c = coming ?: return
        guard {
            if (!c.ready) c.build()
            if (!c.ready) { on.post { if (coming === c) build() }; return }
            net?.free(); net = c; coming = null
            again()
        }
    }
    /** Прежнее окно уходит, только когда в новом уже есть кадр */
    fun show(make: (Egl, Handler) -> Window) = on.post {
        guard {
            val old = window
            // Два рисующих в одно окно система не пускает
            if (old is PlainWindow) { old.free(); window = null }
            window = make(egl, on)
            rated = 0f
            again()
            if (old !is PlainWindow) old?.free()
        }
    }
    /** Вернётся, когда окно уже свободно: им тут же займётся декодер */
    fun leave() { val done = CountDownLatch(1); on.post { if (!dead) { window?.free(); window = null }; done.countDown() }; done.await(1500, TimeUnit.MILLISECONDS) }
    fun fit(width: Int, height: Int) = on.post { window?.fit(width, height) }
    /** Окно сменило размер, а видео могло стоять на паузе */
    fun resized() = on.post { again() }
    fun close() = on.post {
        if (!dead) { window?.free(); window = null; net?.free(); coming?.free(); input.release(); frames.release(); egl.close() }
        dead = true
        thread.quitSafely()
    }

    private fun again() { if (stamp != 0L && !dead) guard { frames.getTransformMatrix(matrix); paint(false) } }
    private fun next() {
        if (dead) return
        var fresh = false
        while (pending > 0) {
            pending--
            frames.updateTexImage()
            val t = frames.timestamp
            if (t != stamp) { fresh = true; count(t); stamp = t }
            // Опоздавший больше чем на кадр пропускаем: очередь не копим
            if (t >= System.nanoTime() - step * 1_000_000) break
        }
        if (pending > 0 && !asked) { asked = true; on.post { asked = false; next() } }
        if (!fresh) return
        frames.getTransformMatrix(matrix)
        guard { paint(true) }
    }
    private val step: Float get() = if (named > 0) 1000 / named else measured
    /** Время показа подогнано под обновления экрана, поэтому берём среднее за секунду; пропуски его только завышают — держим наименьшее */
    private fun count(t: Long) {
        val gap = (t - (stamps.lastOrNull() ?: t)) / 1e6
        if (gap < 0 || gap > 200) stamps.clear()
        stamps += t
        if (stamps.size <= 24) return
        stamps.removeFirst()
        val mean = (stamps.last() - stamps.first()) / 1e6f / (stamps.size - 1)
        measured = if (measured == 0f) mean else minOf(measured, mean)
        rate(1000 / step)
    }
    /** Экран подстраивает частоту под кадры, как и при обычном показе: без нас об этом просит сам плеер */
    private fun rate(fps: Float) {
        if (abs(fps - rated) < 0.5f) return
        rated = fps
        runCatching { window?.rate(fps) }
    }

    private fun paint(fresh: Boolean) {
        val s = window ?: return
        if (w <= 0 || h <= 0 || !egl.use(s.surface)) return
        val began = System.nanoTime()
        val (sx, tx) = Upscale.unshrink(matrix[0], matrix[12], w)
        val (sy, ty) = Upscale.unshrink(matrix[5], matrix[13], h)
        matrix[0] = sx; matrix[12] = tx; matrix[5] = sy; matrix[13] = ty
        painter.take(texture, matrix, w, h)
        val (ow, oh) = egl.size(s.surface)
        val rough = painter.paint(net, 0, ow, oh)
        s.present(stamp.takeIf { fresh && it > began }, if (Build.VERSION.SDK_INT >= 33) frames.dataSpace else 0)
        painter.settle()
        val end = System.nanoTime()
        if (!painter.healthy()) error("видеоядро отказало")
        if (!fresh) return
        var cost = painter.elapsed() ?: rough
        // Опоздали по-настоящему — считается всё время, а не только работа видеоядра. Успели — ждали лишь свободного окна
        if (end > stamp + step * 500_000) cost = maxOf(cost, (end - began) / 1e6f)
        val per = step; val works = net != null
        main.post { told.frame(cost, per, works) }
    }
}
