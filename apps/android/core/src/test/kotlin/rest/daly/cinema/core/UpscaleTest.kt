package rest.daly.cinema.core

import java.io.File
import kotlin.math.abs
import kotlin.math.max
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpscaleTest {
    private val nets = File("../../web/public/upscale")
    private val samples = File("../../../tools/upscale/samples")
    private val names = listOf("light", "fine", "fine-clean", "max", "max-clean")
    private fun net(name: String) = NeuralNet.parse(File(nets, "$name.nn").readBytes())

    /** Та же арифметика, что в шейдерах, но на процессоре: разбор файла, порядок весов и места картинок сходятся с эталоном */
    @Test fun filesMatchTheReference() {
        val w = 64; val h = 48
        val src = File(samples, "in.rgb").readBytes().map { (it.toInt() and 255) / 255f }
        for (name in names) {
            val net = net(name)
            val frame = Array(w * h) { i -> val (r, g, b) = src.subList(i * 3, i * 3 + 3); if (net.luma) floatArrayOf(0.2126f * r + 0.7152f * g + 0.0722f * b, 0f, 0f, 0f) else floatArrayOf(r, g, b, 0f) }
            val pictures = arrayOfNulls<Array<FloatArray>>(net.pictures)
            for ((n, l) in net.layers.withIndex()) {
                val inputs = l.inputs.flatMap { i ->
                    val own = if (i < 0) listOf(frame) else net.places[i].map { pictures[it]!! }
                    fun each(f: (Float) -> Float) = own.map { p -> Array(w * h) { k -> FloatArray(4) { c -> f(p[k][c]) } } }
                    when (l.act) { NeuralNet.Act.none -> own; NeuralNet.Act.relu -> each { max(it, 0f) }; NeuralNet.Act.crelu -> each { max(it, 0f) } + each { max(-it, 0f) } }
                }
                assertEquals(l.quads, inputs.size)
                val out = List(l.outs) { o ->
                    Array(w * h) { k ->
                        val r = FloatArray(4) { net.weights[l.biases + o * 4 + it] }
                        var m = l.at + o * l.matrices * 16
                        for (p in inputs) for (dy in 0 until l.side) for (dx in 0 until l.side) {
                            val v = p[(k / w + dy - l.side / 2).coerceIn(0, h - 1) * w + (k % w + dx - l.side / 2).coerceIn(0, w - 1)]
                            for (c in 0..3) for (e in 0..3) r[e] += net.weights[m + c * 4 + e] * v[c]
                            m += 16
                        }
                        l.add?.let { a -> val v = pictures[net.places[a][o]]!![k]; for (e in 0..3) r[e] += v[e] }
                        r
                    }
                }
                net.places[n].forEachIndexed { o, p -> pictures[p] = out[o] }
            }
            val last = pictures[net.places.last()[0]]!!
            val want = File(samples, "$name.rgb").readBytes()
            var worst = 0
            for (y in 0 until h * 2) for (x in 0 until w * 2) {
                val v = last[y / 2 * w + x / 2][y % 2 * 2 + x % 2]
                val c = FloatArray(3) { c ->
                    fun at(px: Int, py: Int) = src[(py.coerceIn(0, h - 1) * w + px.coerceIn(0, w - 1)) * 3 + c]
                    val x0 = (x + 1) / 2 - 1; val y0 = (y + 1) / 2 - 1
                    val fx = if (x % 2 == 0) 0.75f else 0.25f; val fy = if (y % 2 == 0) 0.75f else 0.25f
                    (at(x0, y0) * (1 - fx) + at(x0 + 1, y0) * fx) * (1 - fy) + (at(x0, y0 + 1) * (1 - fx) + at(x0 + 1, y0 + 1) * fx) * fy
                }
                val delta = if (net.luma) v.coerceIn(0f, 1f) - (0.2126f * c[0] + 0.7152f * c[1] + 0.0722f * c[2]) else v
                for (i in 0..2) worst = max(worst, abs(Math.round((c[i] + delta).coerceIn(0f, 1f) * 255) - (want[(y * w * 2 + x) * 3 + i].toInt() and 255)))
            }
            assertTrue("$name: $worst", worst <= 1)
        }
    }

    @Test fun picturesAreReused() {
        // Семь слоёв лёгкой нужны последнему все разом; у остальных живут кадр «до», «после» и тот, что прибавят
        assertEquals(listOf(8, 12, 12, 24, 24), names.map { net(it).pictures })
        for (name in names) { val net = net(name); for ((n, l) in net.layers.withIndex()) for (i in l.inputs + listOfNotNull(l.add)) if (i >= 0) assertTrue(net.places[n].none { it in net.places[i] }) }
    }
    @Test fun shadersStayWithinTheLimits() {
        for (name in names) {
            val net = net(name)
            for ((n, l) in net.layers.withIndex()) for (from in 0 until l.outs step UpscaleShaders.TARGETS) {
                val s = UpscaleShaders.pass(net, n, from)
                // Обещания OpenGL ES 3.0: 16 картинок на вход, 4 на выход, 16 КБ на блок весов
                assertTrue(Regex("uniform sampler2D").findAll(s).count() <= 16)
                assertTrue(Regex("layout\\(location").findAll(s).count() <= 4)
                assertTrue(l.matrices * 64 + 16 <= 16384)
            }
        }
    }
    @Test fun halvesBecomeFloats() {
        assertEquals(listOf(0f, 1f, -2f, 0.5f, 65504f, 5.9604645e-8f), listOf(0, 0x3C00, 0xC000, 0x3800, 0x7BFF, 1).map(NeuralNet::float))
    }

    @Test fun sizeFollowsTheScreenButNotPastTwice() {
        assertEquals(1920 to 1080, Upscale.size(1280 to 720, 1920 to 1080))
        assertEquals(2560 to 1440, Upscale.size(1280 to 720, 3840 to 2160))
        assertNull(Upscale.size(1920 to 1080, 1920 to 1080))
        assertNull(Upscale.size(1920 to 1080, 1080 to 608))
        // 1080p на планшете и телефоне: разницы не видно
        assertNull(Upscale.size(1920 to 1080, 2388 to 1343)); assertNull(Upscale.size(1920 to 1080, 2144 to 1206))
        assertEquals(2560 to 1440, Upscale.size(1920 to 1080, 2560 to 1440))
        assertNull(Upscale.size(0 to 0, 1920 to 1080))
    }
    @Test fun shrunkFrameIsRestored() {
        // Буфер 1088 строк, видно 1080: система берёт на точку меньше с каждого края и переворачивает ось
        val (s, t) = Upscale.unshrink(-1078f / 1088, 1079f / 1088, 1080)
        assertEquals(-1080f / 1088, s, 1e-5f); assertEquals(1080f / 1088, t, 1e-5f)
        val (a, b) = Upscale.unshrink(1919f / 1984, 0.5f / 1984, 1920)
        assertEquals(1920f / 1984, a, 1e-5f); assertEquals(0f, b, 1e-5f)
        assertEquals(1f to 0f, Upscale.unshrink(1f, 0f, 1920))
    }
    @Test fun onlyDrawnTitles() {
        fun card(anime: Boolean, vararg g: String) = TitleCard("1", Kind.movie, anime, "Имя", genres = g.toList())
        assertEquals(listOf(true, true, true, false), listOf(card(true), card(false, "Драма", "Мультфильм"), card(false, "Animation"), card(false, "Драма")).map { Upscale.suits(it, listOf("Animation", "Мультфильм")) })
    }

    private val all = Grade.entries.toList()
    /** Кадры по 42 мс: что сеть успела решить */
    private fun Ladder.play(frames: Int, from: Long = 0, cost: (Grade) -> Float): List<Pair<Grade?, Boolean>> =
        (0 until frames).mapNotNull { i -> now?.let { g -> frame(from + i * 42L, cost(g), 42f)?.let { it.to to it.tired } } }

    @Test fun autoTakesTheStrongestThatFitsHalfOfTheFrame() {
        val strong = Ladder(all, true)
        assertEquals(listOf(Grade.fine to false, Grade.max to false), strong.play(100) { when (it) { Grade.light -> 1f; Grade.fine -> 4f; Grade.max -> 15f } })
        assertEquals(Grade.max, strong.now)
        val middle = Ladder(all, true)
        assertEquals(listOf(Grade.fine to false, Grade.light to false), middle.play(100) { when (it) { Grade.light -> 6f; else -> 30f } })
        // Тяжёлую и не пробовали: лёгкая уже занимает почти всё
        assertEquals(emptyList<Any>(), Ladder(all, true).play(100) { 18f })
    }
    @Test fun tiredDeviceStepsDownAndThenGivesUp() {
        val l = Ladder(listOf(Grade.light, Grade.fine), false)
        assertEquals(Grade.light, l.now)
        assertEquals(listOf(Grade.fine to false), l.play(60) { 3f })
        assertEquals(listOf(Grade.light to true, null to true), l.play(400, 60 * 42) { 60f })
        // Одна заминка — ещё не усталость
        val once = Ladder(listOf(Grade.light), false)
        assertEquals(emptyList<Any>(), once.play(60) { 60f } + once.play(60, 60 * 42) { 10f } + once.play(60, 120 * 42) { 60f })
    }
    /** Просили сильнее, чем тянет устройство: рывков не было, а сказать об этом надо — один раз */
    @Test fun askedForMoreThanItCan() {
        val l = Ladder(all, false)
        assertEquals(listOf(Grade.light to true), l.play(300) { if (it == Grade.light) 9f else 60f })
        val m = Ladder(all, false)
        assertEquals(listOf(Grade.fine to false, Grade.fine to true), m.play(300) { if (it == Grade.light) 2f else 18f })
    }
    @Test fun heatIsForgivenForHalfAMinute() {
        val l = Ladder(all, false)
        l.play(100) { 2f }; assertEquals(Grade.max, l.now)
        assertNull(l.heat(0, true)); assertNull(l.heat(20_000, true)); assertNull(l.heat(25_000, false)); assertNull(l.heat(40_000, true))
        assertEquals(Grade.fine, l.heat(70_000, true)?.to)
    }
}
