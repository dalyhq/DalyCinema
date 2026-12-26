@file:androidx.annotation.OptIn(UnstableApi::class)

package rest.daly.cinema.player

import android.app.ActivityManager
import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import android.os.PowerManager
import android.util.Log
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.core.content.getSystemService
import androidx.media3.common.ColorInfo
import androidx.media3.common.ForwardingPlayer
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.Tracks
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import java.util.Locale
import kotlin.math.max
import kotlin.math.roundToInt
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import rest.daly.cinema.core.Enhance
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.Grade
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Ladder
import rest.daly.cinema.core.NeuralNet
import rest.daly.cinema.core.Upscale
import rest.daly.cinema.core.UpscaleLimits
import rest.daly.cinema.core.UpscaleSettings
import rest.daly.cinema.core.body
import rest.daly.cinema.ui.Metrics

/**
 * «Улучшение»: сеть дорисовывает кадр вдвое прямо на устройстве. Правила — docs/upscale.md.
 *
 * Выключено — декодер пишет прямо в окно, как обычно. Включено — в `Engine`, а он в то же окно: у декодера на ходу меняется только выход,
 * поэтому видео и звук не прерываются.
 */
class Enhancer(private val model: PlayerModel) {
    private companion object { /** Видеоядро уже отказало: до перезапуска не пробуем */ var broken = false }
    private val context: Context = model.app.context
    private val power = context.getSystemService<PowerManager>()
    private val able = (context.getSystemService<ActivityManager>()?.deviceConfigurationInfo?.reqGlEsVersion ?: 0) >= 0x30000

    private val wish: UpscaleSettings get() = model.app.settings?.upscale ?: UpscaleSettings()
    val choice: Enhance get() = wish.mode
    val clean: Boolean get() = wish.clean
    /** Почему работать нечему */
    var why by mutableStateOf<String?>(null)
        private set
    /** Сеть в работе */
    var running by mutableStateOf<Grade?>(null)
        private set
    private val drawn by lazy { context.assets.open("upscale/drawn.txt").bufferedReader().use { it.readLines() } }
    /** Только у аниме и мультфильмов */
    val suits: Boolean get() = model.session?.title?.let { Upscale.suits(it, drawn) } == true

    /** Тихая подпись к варианту — имя сети; у «Авто» — та, что выбрана сейчас */
    fun net(e: Enhance): String? = when (e) { Enhance.off -> null; Enhance.auto -> running?.net?.takeIf { choice == e }; else -> Grade.valueOf(e.name).net }
    /** У «Лёгкого» пары для старых серий нет */
    val cleans: Boolean get() = choice != Enhance.off && choice != Enhance.light
    fun choose(e: Enhance) = change("mode" to e.name)
    fun chooseClean(on: Boolean) = change("clean" to on)
    /** Выбрали рукой — устройство пробует заново, даже если раньше не тянуло */
    private fun change(touched: Pair<String, Any>) {
        limits.clear(); tired = null; ladder = null
        model.app.updateSettings(body("upscale" to mapOf(touched)))
        refresh()
    }

    /** Строка «Статистики»: сеть, размеры, мс на кадр */
    val about: String? get() {
        if (!suits || choice == Enhance.off) return null
        val g = running ?: return why ?: L("Выключено")
        val (w, h) = source
        return listOfNotNull(g.net, size?.let { "$w×$h → ${it.first}×${it.second}" }, cost.takeIf { it > 0 }?.let { L("%@\u00A0мс", if (it < 10) String.format(Locale.ROOT, "%.1f", it).replace(".", Format.comma) else it.roundToInt()) }).joinToString(" · ")
    }

    private var view: SurfaceView? = null
    private var engine: Engine? = null
    private var input: Surface? = null
    /** Декодер пишет в `engine`, а не в окно */
    private var routed = false
    /** С Android 13 кадр уходит своим слоем, раньше — прямо в окно */
    private val signed = Build.VERSION.SDK_INT >= 33
    private var shown: Any? = null
    /** Снять слой, который уже не нужен */
    private var gone: (() -> Unit)? = null
    private var loaded: String? = null
    private var ladder: Ladder? = null
    private var shape: Any? = null
    /** Устройство перегрелось на этой сети: легче — до конца просмотра */
    private var tired: Grade? = null
    /** Чего устройство не тянет вовсе — для каждого размера кадра */
    private val limits = Limits(model.app.prefs)
    private var cost = 0f
    private var size: Pair<Int, Int>? = null
    private var watch: Job? = null
    private var soon: Job? = null
    private var closed = false

    /** Окно кадра приходит сюда: кто в него пишет — декодер или сеть, — решаем здесь */
    val screen: Player = object : ForwardingPlayer(model.exo) {
        override fun setVideoSurfaceView(surfaceView: SurfaceView?) { if (surfaceView == null) clearVideoSurfaceView(view) else place(surfaceView) }
        override fun clearVideoSurfaceView(surfaceView: SurfaceView?) { if (surfaceView != null && surfaceView === view) remove() }
    }
    private val moved = View.OnLayoutChangeListener { v, l, t, r, b, ol, ot, or, ob -> if (r - l != or - ol || b - t != ob - ot) { engine?.fit(r - l, b - t); later() } }
    private val holder = object : SurfaceHolder.Callback {
        override fun surfaceCreated(h: SurfaceHolder) { shown = null; if (routed) open() }
        override fun surfaceChanged(h: SurfaceHolder, format: Int, width: Int, height: Int) { if (routed) engine?.resized() }
        override fun surfaceDestroyed(h: SurfaceHolder) { if (routed) engine?.leave(); gone?.invoke(); shown = null }
    }

    init {
        model.exo.addListener(object : Player.Listener {
            override fun onVideoSizeChanged(size: VideoSize) = refresh()
            override fun onRenderedFirstFrame() { if (!routed) gone?.invoke() }
            override fun onTracksChanged(tracks: Tracks) = refresh()
            override fun onPlaybackParametersChanged(p: PlaybackParameters) = refresh()
        })
    }

    private fun place(v: SurfaceView) {
        remove()
        view = v
        v.addOnLayoutChangeListener(moved)
        v.holder.addCallback(holder)
        model.exo.setVideoSurfaceView(v)
        refresh()
    }
    private fun remove() {
        val v = view ?: return
        plain()
        v.removeOnLayoutChangeListener(moved)
        v.holder.removeCallback(holder)
        model.exo.clearVideoSurfaceView(v)
        view = null
    }
    fun close() { closed = true; gone?.invoke(); soon?.cancel(); watch?.cancel(); input = null; engine?.close(); engine = null; running = null }

    /** Окно тянут или поворачивают: дождёмся, пока встанет */
    private fun later() { soon?.cancel(); soon = model.scope.launch { delay(200); refresh() } }

    private val source: Pair<Int, Int> get() = model.exo.videoSize.let { it.width to it.height }
    /** Точек экрана под кадром. У телевизора интерфейс бывает 1080p, а сама панель — 4K */
    private fun points(v: SurfaceView): Pair<Int, Int> {
        val d = v.display ?: return v.width to v.height
        @Suppress("DEPRECATION") val seen = android.util.DisplayMetrics().also(d::getRealMetrics)
        val k = max(1f, max(d.mode.physicalWidth, d.mode.physicalHeight).toFloat() / max(seen.widthPixels, seen.heightPixels).coerceAtLeast(1))
        return (v.width * k).roundToInt() to (v.height * k).roundToInt()
    }
    private val hdr: Boolean get() {
        val s = model.session ?: return false
        return ColorInfo.isTransferHdr(model.exo.videoFormat?.colorInfo) || s.version.hdr != null && s.decision?.video != "transcode"
    }
    /** Сильнее этой «Авто» не берёт. От батареи и на телефоне — не выше `fine`; сильной нужно полгигабайта одних только промежуточных картинок */
    private val top: Grade get() {
        val hot = Build.VERSION.SDK_INT >= 29 && (power?.currentThermalStatus ?: 0) >= PowerManager.THERMAL_STATUS_MODERATE
        if (hot || power?.isPowerSaveMode == true) return Grade.light
        val memory = ActivityManager.MemoryInfo().also { context.getSystemService<ActivityManager>()?.getMemoryInfo(it) }.totalMem
        return if (Metrics.tv && memory > 5_000_000_000) Grade.max else Grade.fine
    }

    /** Сверяет, что должно работать, с тем, что работает */
    fun refresh() {
        if (closed) return
        val v = view
        val from = source
        size = if (v == null || v.width == 0) null else Upscale.size(from, points(v))
        why = when {
            !suits -> null
            broken || !able -> L("Видеоядро этого устройства так не умеет")
            hdr -> L("В\u00A0HDR не\u00A0работает")
            v != null && v.width > 0 && from.first > 0 && size == null -> L("Для этого экрана видео и\u00A0так чёткое")
            choice != Enhance.off && weak(Grade.light) -> L("Устройство не\u00A0успевает — улучшение выключено")
            else -> null
        }
        val g = if (!suits || choice == Enhance.off || why != null || size == null || model.pictureInPicture) null else grade()
        if (g == null) plain() else enhance(g)
    }
    private fun weak(g: Grade) = limits[source]?.let { g >= it } == true || tired?.let { g >= it } == true
    private fun grade(): Grade? {
        val auto = choice == Enhance.auto
        val most = if (auto) top else Grade.valueOf(choice.name)
        val now = Triple(auto, most, source)
        if (ladder == null || shape != now) { shape = now; ladder = Ladder(Grade.entries.filter { it <= most && !weak(it) }, auto) }
        return ladder?.now
    }

    private fun enhance(g: Grade) {
        val v = view ?: return
        val to = size ?: return
        val e = engine ?: Engine(told).also { engine = it; loaded = null; look() }
        val f = model.exo.videoFormat?.frameRate ?: 0f
        e.source(source.first, source.second, if (f > 0) f * model.exo.playbackParameters.speed else 0f)
        val file = g.file(clean)
        if (file != loaded) { loaded = file; cost = 0f; e.use { NeuralNet.parse(context.assets.open(file).use { it.readBytes() }) } }
        running = g
        // Рисуем ровно столько точек, сколько покажет экран: дальше растягивает он сам
        if (!signed) if (to == v.width to v.height) v.holder.setSizeFromLayout() else v.holder.setFixedSize(to.first, to.second)
        if (routed) open() else route()
    }
    private fun route() {
        if (engine == null) return
        val i = input ?: return
        if (routed || view == null || model.app.hall) return
        routed = true
        gone?.invoke()
        model.exo.setVideoSurface(i)
        open()
    }
    /** Окно под дорисованный кадр: заново — только если стало другим */
    private fun open() {
        val e = engine ?: return
        val v = view ?: return
        val to = size ?: return
        val s = v.holder.surface?.takeIf { it.isValid } ?: return
        val now: Any = if (signed) to else s
        if (shown == now) return
        shown = now
        val (w, h) = v.width to v.height
        if (Build.VERSION.SDK_INT >= 33 && signed) v.surfaceControl.let { c -> e.show { egl, on -> SignedWindow(egl, on, c, to.first, to.second, w, h) } }
        else e.show { egl, _ -> PlainWindow(egl, s) }
    }
    /** Обычный путь: декодер пишет в окно сам */
    private fun plain() {
        val e = engine ?: return
        engine = null; input = null; running = null; loaded = null; shown = null
        watch?.cancel()
        if (!signed || !routed) e.leave()
        // Кадр уже забрал кинозал шлема — окно его обратно не тянет
        view?.let { if (!signed) it.holder.setSizeFromLayout(); if (routed && !model.app.hall) model.exo.setVideoSurfaceView(it) }
        // Свой слой держит последний кадр, пока декодер не покажет первый: иначе мелькнул бы старый
        if (signed && routed && view != null) {
            gone = { gone = null; e.close() }
            model.scope.launch { delay(600); gone?.invoke() }
        } else e.close()
        routed = false
    }
    /** Экономия заряда и нагрев меняются на ходу */
    private fun look() {
        watch?.cancel()
        watch = model.scope.launch {
            while (true) {
                delay(2000)
                if (choice == Enhance.auto && shape != Triple(true, top, source)) refresh()
                if (Build.VERSION.SDK_INT >= 29) turn(ladder?.heat(System.currentTimeMillis(), (power?.currentThermalStatus ?: 0) >= PowerManager.THERMAL_STATUS_SEVERE), hot = true)
            }
        }
    }
    private fun turn(m: Ladder.Move?, hot: Boolean = false) {
        if (m == null) return
        if (m.tired) {
            (m.failed ?: running)?.let { if (hot) tired = it else limits[source] = it }
            model.tell(m.to?.let { L("Устройство не\u00A0успевает — включили «%@»", Format.enhance(Enhance.valueOf(it.name))) } ?: L("Устройство не\u00A0успевает — улучшение выключено"))
        }
        refresh()
    }

    private val told = object : Engine.Told {
        override fun ready(input: Surface) { if (engine == null || closed) return; this@Enhancer.input = input; route() }
        override fun frame(cost: Float, step: Float, net: Boolean) {
            if (engine == null || closed || !net) return
            this@Enhancer.cost = if (this@Enhancer.cost == 0f) cost else this@Enhancer.cost * 0.9f + cost * 0.1f
            turn(ladder?.frame(System.currentTimeMillis(), cost, step))
        }
        override fun failed(all: Boolean) {
            if (engine == null || closed) return
            Log.w("upscale", "сеть $loaded не заработала")
            if (all) { broken = true; refresh() } else turn(ladder?.lower())
        }
    }
}

/** Размер кадра — сеть, которую устройство не потянуло. Помнит только оно, и три дня: завтра видеоядро может быть свободнее */
private class Limits(private val prefs: SharedPreferences) {
    private val all = UpscaleLimits.parse(prefs.getString(NAME, null))
    operator fun get(frame: Pair<Int, Int>): Grade? = all[frame, System.currentTimeMillis()]
    operator fun set(frame: Pair<Int, Int>, g: Grade) { all[frame, System.currentTimeMillis()] = g; prefs.edit { putString(NAME, all.text) } }
    fun clear() { all.clear(); prefs.edit { remove(NAME) } }
    private companion object { const val NAME = "upscaleLimits" }
}

fun Format.enhance(e: Enhance): String = when (e) {
    Enhance.off -> L("Выключено")
    Enhance.auto -> L("Авто")
    Enhance.light -> L("Лёгкое")
    Enhance.fine -> L("Чёткое")
    Enhance.max -> L("Максимальное")
}
