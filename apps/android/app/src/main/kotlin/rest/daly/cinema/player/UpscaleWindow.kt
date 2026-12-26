package rest.daly.cinema.player

import android.graphics.PixelFormat
import android.hardware.DataSpace
import android.hardware.HardwareBuffer
import android.media.ImageReader
import android.opengl.EGLSurface
import android.os.Build
import android.os.Handler
import android.view.Surface
import android.view.SurfaceControl
import androidx.annotation.RequiresApi

/** Куда уходит дорисованный кадр. Всё — на потоке `Engine` */
internal interface Window {
    val surface: EGLSurface
    /** `at` — когда показать, по System.nanoTime; `space` — цвет кадра, каким его назвал декодер */
    fun present(at: Long?, space: Int): Boolean
    /** Кадр уже на экране, меняется только место под него */
    fun fit(width: Int, height: Int) {}
    fun rate(fps: Float)
    fun free()
}

/** До Android 13: рисуем прямо в окно плеера */
internal class PlainWindow(private val egl: Egl, private val out: Surface) : Window {
    // Декодер отпускает окно не мгновенно
    override val surface = (0..9).firstNotNullOfOrNull { egl.window(out) ?: run { Thread.sleep(10); null } } ?: error("окно занято")
    override fun present(at: Long?, space: Int) = egl.swap(surface, at)
    override fun rate(fps: Float) {
        if (Build.VERSION.SDK_INT >= 31) out.setFrameRate(fps, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE, Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS)
        else if (Build.VERSION.SDK_INT >= 30) out.setFrameRate(fps, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE)
    }
    override fun free() = egl.drop(surface)
}

/**
 * Свой слой поверх кадра декодера. Нужен ради цвета: гамма видео — не гамма окна, и система показывает их по-разному.
 * Подписать цвет окна OpenGL нельзя, а слою — можно: тени остаются теми же, что без улучшения.
 */
@RequiresApi(33)
internal class SignedWindow(private val egl: Egl, private val on: Handler, parent: SurfaceControl, private val w: Int, private val h: Int, width: Int, height: Int) : Window {
    private val reader = ImageReader.newInstance(w, h, PixelFormat.RGBA_8888, 5, HardwareBuffer.USAGE_GPU_COLOR_OUTPUT or HardwareBuffer.USAGE_GPU_SAMPLED_IMAGE or HardwareBuffer.USAGE_COMPOSER_OVERLAY)
    override val surface = egl.window(reader.surface) ?: error("нет окна под слой")
    private val layer = SurfaceControl.Builder().setName("upscale").setParent(parent).setOpaque(true).build()
    private var open = true
    init { SurfaceControl.Transaction().setLayer(layer, 1).setScale(layer, width.toFloat() / w, height.toFloat() / h).setVisibility(layer, true).apply() }

    override fun present(at: Long?, space: Int): Boolean {
        if (!egl.swap(surface, null)) return false
        // Все буферы ещё на экране или ждут его — этот кадр пропускаем
        val image = runCatching { reader.acquireNextImage() }.getOrNull() ?: return true
        val buffer = image.hardwareBuffer ?: return true.also { image.close() }
        val t = SurfaceControl.Transaction().setBuffer(layer, buffer, image.fence) { done -> runCatching { image.setFence(done); image.close() } }
        if (space != DataSpace.DATASPACE_UNKNOWN) t.setDataSpace(layer, full(space))
        fun go() { if (open) t.apply() else image.close(); buffer.close() }
        val wait = ((at ?: 0) - System.nanoTime()) / 1_000_000 - 10
        if (at != null && Build.VERSION.SDK_INT >= 35) { t.setDesiredPresentTimeNanos(at); go() } else if (at != null && wait > 0) on.postDelayed(::go, wait) else go()
        return true
    }
    /** Тот же цвет, но в полном диапазоне: сеть отдаёт RGB. Декодеры называют цвет и прежними короткими числами */
    private fun full(space: Int): Int {
        val old = when (space) { 0x101, 0x102 -> DataSpace.STANDARD_BT601_625; 0x103 -> DataSpace.STANDARD_BT601_525; 0x104 -> DataSpace.STANDARD_BT709; else -> null }
        return DataSpace.pack(old ?: DataSpace.getStandard(space), if (old != null) DataSpace.TRANSFER_SMPTE_170M else DataSpace.getTransfer(space), DataSpace.RANGE_FULL)
    }
    override fun fit(width: Int, height: Int) { SurfaceControl.Transaction().setScale(layer, width.toFloat() / w, height.toFloat() / h).apply() }
    override fun rate(fps: Float) { SurfaceControl.Transaction().setFrameRate(layer, fps, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE, Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS).apply() }
    override fun free() {
        open = false
        egl.drop(surface)
        SurfaceControl.Transaction().reparent(layer, null).apply()
        layer.release(); reader.close()
    }
}
