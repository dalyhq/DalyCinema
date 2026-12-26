package rest.daly.cinema.core

import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.sin
import kotlin.random.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class QrScanTest {
    private val w = 1280; private val h = 960
    /** Код на светящемся экране в тёмной комнате, каким его видит камера: наклон, поворот, размытие, шум */
    private fun shot(text: String, module: Float, turn: Double, tilt: Double, seed: Int, blur: Int = 1, noise: Int = 10): ByteArray {
        val m = Qr.matrix(text)!!
        val rnd = Random(seed)
        val half = m.size / 2.0
        val cx = w * (0.35 + rnd.nextDouble() * 0.3); val cy = h * (0.35 + rnd.nextDouble() * 0.3)
        val far = 900.0 / module
        val img = IntArray(w * h)
        for (y in 0 until h) for (x in 0 until w) {
            // Луч из камеры на наклонённую плоскость
            val a = (x - cx) / 900; val b = (y - cy) / 900
            val z = far / (1 - b * sin(tilt) / cos(tilt))
            val px = a * z; val py = b * z / cos(tilt)
            val u = px * cos(turn) + py * sin(turn) + half; val v = -px * sin(turn) + py * cos(turn) + half
            val on = u >= 0 && v >= 0 && u < m.size && v < m.size && m[v.toInt()][u.toInt()]
            val page = u > -4 && v > -4 && u < m.size + 4 && v < m.size + 4
            val glow = 150 + 70 * exp(-(a * a + b * b) * 6)
            img[y * w + x] = (if (page) (if (on) 26.0 else glow) else 34 + 20 * sin(x / 37.0) * cos(y / 23.0)).toInt()
        }
        repeat(blur) { val s = img.copyOf(); for (y in 1 until h - 1) for (x in 1 until w - 1) { val i = y * w + x; img[i] = (s[i] * 4 + s[i - 1] + s[i + 1] + s[i - w] + s[i + w]) / 8 } }
        return ByteArray(w * h) { (img[it] + rnd.nextInt(-noise, noise + 1)).coerceIn(0, 255).toByte() }
    }

    @Test fun readsWhatWeDraw() {
        for (len in listOf(1, 14, 26, 42, 62, 84, 106, 122, 152, 180, 213)) {
            val text = "x".repeat(len).mapIndexed { i, _ -> "abcdefghij"[i * 7 % 10] }.joinToString("")
            assertEquals("$len байт", text, QrScan.read(shot(text, 6f, 0.0, 0.0, len), w, h))
        }
    }
    @Test fun readsFromAnyAngle() {
        val text = "https://cinema.example.com/link#Ab3_dEf6hIj9kLm2nOp5qR"
        var seen = 0; var all = 0
        val missed = ArrayList<String>()
        for (module in listOf(3.5f, 5f, 9f, 14f)) for (turn in listOf(0.0, 0.2, 0.8, 2.0, -1.4)) for (tilt in listOf(0.0, 0.35, -0.6)) {
            all++
            if (QrScan.read(shot(text, module, turn, tilt, all), w, h) == text) seen++ else missed += "$module/$turn/$tilt"
        }
        // Камера даёт тридцать кадров в секунду: хватит и одного из нескольких
        println("прочитано $seen из $all, мимо: $missed")
        assertTrue("прочитано $seen из $all, мимо: $missed", seen >= all * 0.9)
    }
    @Test fun survivesDirt() {
        val text = "https://cinema.example.com/link#Ab3_dEf6hIj9kLm2nOp5qR"
        val img = shot(text, 8f, 0.3, 0.2, 7, blur = 3, noise = 25)
        assertEquals(text, QrScan.read(img, w, h))
    }
    @Test fun seesNothingInNoise() {
        val rnd = Random(5)
        assertNull(QrScan.read(ByteArray(w * h) { rnd.nextInt(256).toByte() }, w, h))
        assertNull(QrScan.read(ByteArray(w * h) { (abs(it % 90 - 45) * 5).toByte() }, w, h))
        assertNull(QrScan.read(ByteArray(w * h), w, h))
    }
    @Test fun passes() {
        val p = DevicePass.parse("https://cinema.example.com/link#Ab3_dEf6hIj9kLm2nOp5qR")!!
        assertEquals("https://cinema.example.com" to "Ab3_dEf6hIj9kLm2nOp5qR", p.server to p.key)
        assertEquals("http://192.168.1.5:8500", DevicePass.parse("http://192.168.1.5:8500/link#Ab3_dEf6hIj9kLm2nOp5qR")?.server)
        for (x in listOf("https://example.com", "https://example.com/link?code=ABCD-EFGH", "javascript:alert(1)/link#Ab3_dEf6hIj9kLm2nOp5qR", "https://example.com/link#коротко")) assertNull(x, DevicePass.parse(x))
    }
}
