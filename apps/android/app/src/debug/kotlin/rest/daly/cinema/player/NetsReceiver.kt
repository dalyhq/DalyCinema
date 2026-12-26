package rest.daly.cinema.player

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.opengl.GLES30.*
import android.util.Log
import java.nio.ByteBuffer
import kotlin.concurrent.thread
import kotlin.math.abs
import kotlin.math.max
import rest.daly.cinema.core.NeuralNet

/** Сверка сетей улучшения картинки с эталоном на видеоядре этого устройства и замер: миллисекунды на кадр. Шаг `nets` в scripts/droid.py */
class NetsReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        val wait = goAsync()
        thread { try { check(c) } catch (e: Throwable) { say("сорвалось: $e") } finally { say("всё"); wait.finish() } }
    }
    private fun say(s: String) { Log.i("nets", s) }
    private fun check(c: Context) {
        fun read(name: String) = c.assets.open(name).use { it.readBytes() }
        val egl = Egl(); val painter = Painter()
        say("${glGetString(GL_RENDERER)} · ${glGetString(GL_VERSION)}")
        for (name in listOf("light", "fine", "fine-clean", "max", "max-clean")) {
            val began = System.nanoTime()
            val net = painter.Loaded(NeuralNet.parse(read("upscale/$name.nn")))
            while (!net.ready) net.build()
            val built = (System.nanoTime() - began) / 1_000_000
            val src = read("samples/in.rgb"); val want = read("samples/$name.rgb")
            painter.put(rgba(64, 48) { p, k -> src[p * 3 + k] }, 64, 48)
            val out = ByteBuffer.allocateDirect(128 * 96 * 4)
            target(128, 96) { painter.paint(net, it, 128, 96); glReadPixels(0, 0, 128, 96, GL_RGBA, GL_UNSIGNED_BYTE, out) }
            var worst = 0
            for (p in 0 until 128 * 96) for (k in 0..2) worst = max(worst, abs((out.get(p * 4 + k).toInt() and 255) - (want[p * 3 + k].toInt() and 255)))
            val times = listOf(1280 to 720, 1920 to 1080).map { (w, h) ->
                painter.put(rgba(w, h) { p, k -> (p * 7 + k * 31).toByte() }, w, h)
                var ms = emptyList<Float>()
                target(w * 2, h * 2) { t -> ms = List(8) { val at = System.nanoTime(); painter.paint(net, t, w * 2, h * 2); painter.settle(); painter.elapsed() ?: ((System.nanoTime() - at) / 1e6f) }.drop(2).sorted() }
                "${h}p ${"%.1f".format(ms[ms.size / 2])}"
            }
            say("$name: расхождение $worst из 255${if (worst > 3) " — МНОГО" else ""} · сборка $built мс · кадр, мс: ${times.joinToString(", ")}${if (painter.healthy()) "" else " · ОШИБКА GL"}")
            net.free()
        }
        egl.close()
    }
    private fun rgba(w: Int, h: Int, at: (Int, Int) -> Byte) = ByteBuffer.allocateDirect(w * h * 4).apply { for (p in 0 until w * h) { for (k in 0..2) put(at(p, k)); put(-1) }; rewind() }
    private fun target(w: Int, h: Int, work: (Int) -> Unit) {
        val t = IntArray(1); val f = IntArray(1)
        glGenTextures(1, t, 0); glBindTexture(GL_TEXTURE_2D, t[0]); glTexStorage2D(GL_TEXTURE_2D, 1, GL_RGBA8, w, h)
        glGenFramebuffers(1, f, 0); glBindFramebuffer(GL_FRAMEBUFFER, f[0]); glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t[0], 0)
        work(f[0])
        glDeleteFramebuffers(1, f, 0); glDeleteTextures(1, t, 0)
    }
}
