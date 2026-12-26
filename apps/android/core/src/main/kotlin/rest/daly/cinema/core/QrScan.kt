package rest.daly.cinema.core

import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** Чтение QR-кода с кадра камеры, без библиотек: байты, уровень M, версии 1–10 — такие, какие рисует [Qr] */
object QrScan {
    private class Mark(val x: Float, val y: Float, val size: Float, var seen: Int = 1)
    /** Чёрное и белое: порог у каждого места свой, экран телефона рядом с тёмной комнатой его не сбивает */
    private class Bits(val w: Int, val h: Int, val on: BooleanArray) {
        fun at(x: Int, y: Int) = x in 0 until w && y in 0 until h && on[y * w + x]
        fun at(x: Float, y: Float) = at(x.roundToInt(), y.roundToInt())
    }

    /** `luma` — яркость построчно, `stride` — байт в строке. null — кода не видно */
    fun read(luma: ByteArray, width: Int, height: Int, stride: Int = width): String? {
        val sums = LongArray((width + 1) * (height + 1))
        for (y in 0 until height) {
            var row = 0L
            for (x in 0 until width) { row += luma[y * stride + x].toInt() and 255; sums[(y + 1) * (width + 1) + x + 1] = sums[y * (width + 1) + x + 1] + row }
        }
        // Мелкому коду нужно узкое окно, крупному — широкое
        for (part in intArrayOf(12, 5, 28)) read(split(luma, width, height, stride, sums, min(width, height) / part / 2))?.let { return it }
        return null
    }
    private fun split(luma: ByteArray, w: Int, h: Int, stride: Int, sums: LongArray, r: Int): Bits {
        val on = BooleanArray(w * h)
        val n = w + 1
        for (y in 0 until h) {
            val a = max(0, y - r); val b = min(h, y + r + 1)
            for (x in 0 until w) {
                val c = max(0, x - r); val d = min(w, x + r + 1)
                val mean = (sums[b * n + d] - sums[a * n + d] - sums[b * n + c] + sums[a * n + c]) / ((b - a) * (d - c))
                // Ровное поле с шумом — белое, а не рябь
                on[y * w + x] = (luma[y * stride + x].toInt() and 255) < mean * 0.94f - 2
            }
        }
        return Bits(w, h, on)
    }

    private fun read(b: Bits): String? {
        val marks = marks(b).sortedByDescending { it.seen }.take(10)
        val sets = ArrayList<Pair<Float, List<Mark>>>()
        for (i in marks.indices) for (j in i + 1 until marks.size) for (k in j + 1 until marks.size) {
            val t = listOf(marks[i], marks[j], marks[k])
            if (t.maxOf { it.size } > t.minOf { it.size } * 1.8f) continue
            // Угол кода — напротив самой длинной стороны
            val c = t.maxBy { m -> val (p, q) = t.filter { it !== m }; hypot(p.x - q.x, p.y - q.y) }
            val (p, q) = t.filter { it !== c }
            val a = hypot(p.x - c.x, p.y - c.y); val d = hypot(q.x - c.x, q.y - c.y)
            if (min(a, d) < 10 * c.size || max(a, d) > 2 * min(a, d)) continue
            val turn = (p.x - c.x) * (q.y - c.y) - (p.y - c.y) * (q.x - c.x)
            val skew = abs(((p.x - c.x) * (q.x - c.x) + (p.y - c.y) * (q.y - c.y)) / (a * d))
            if (skew > 0.6f) continue
            sets += abs(a - d) / max(a, d) + skew to if (turn > 0) listOf(c, p, q) else listOf(c, q, p)
        }
        for ((_, t) in sets.sortedBy { it.first }.take(12)) {
            val (c, r, d) = t
            val guess = (hypot(r.x - c.x, r.y - c.y) + hypot(d.x - c.x, d.y - c.y)) / 2 / ((c.size + r.size + d.size) / 3) + 7
            // Наклон меняет видимый размер точки, поэтому соседние версии тоже пробуем
            for (v in (1..10).sortedBy { abs(it * 4 + 17 - guess) }.take(5)) grid(b, c, r, d, v)?.let(::decode)?.let { return it }
        }
        return null
    }

    /** Метки по углам: 1:1:3:1:1 поперёк и вдоль */
    private fun marks(b: Bits): List<Mark> {
        val found = ArrayList<Mark>()
        val run = IntArray(5)
        for (y in 0 until b.h step 2) {
            run.fill(0)
            var at = 0
            for (x in 0..b.w) {
                val on = x < b.w && b.on[y * b.w + x]
                if (on == (at % 2 == 0)) { run[at]++; continue }
                if (at == 0 && run[0] == 0) continue
                if (at < 4) { run[++at] = 1; continue }
                if (alike(run)) {
                    val cx = x - run[4] - run[3] - run[2] / 2f
                    cross(b, cx.toInt(), y, 0, 1, run[2])?.let { (cy, tall) ->
                        cross(b, cx.toInt(), cy.toInt(), 1, 0, run[2])?.let { (mx, wide) ->
                            val size = (tall + wide) / 14
                            val old = found.firstOrNull { hypot(it.x - mx, it.y - cy) < 2.5f * size && size < it.size * 1.6f && it.size < size * 1.6f }
                            if (old != null) old.seen++ else found += Mark(mx, cy, size)
                        }
                    }
                }
                // Две последние полосы бывают началом следующей метки
                run[0] = run[2]; run[1] = run[3]; run[2] = run[4]; run[3] = 1; run[4] = 0; at = 3
            }
        }
        return found
    }
    private fun alike(r: IntArray): Boolean {
        val all = r.sum()
        if (all < 7) return false
        val one = all / 7f; val slack = max(one * 0.6f, 0.8f)
        return abs(r[0] - one) < slack && abs(r[1] - one) < slack && abs(r[2] - 3 * one) < 3 * slack && abs(r[3] - one) < slack && abs(r[4] - one) < slack
    }
    /** Середина метки и её размах вдоль (dx, dy) */
    private fun cross(b: Bits, x: Int, y: Int, dx: Int, dy: Int, near: Int): Pair<Float, Float>? {
        if (!b.at(x, y)) return null
        val r = IntArray(5)
        val limit = near * 4 + 8
        fun walk(sign: Int, order: IntArray): Int {
            var i = if (sign > 0) 1 else 0
            for ((n, k) in order.withIndex()) { while (b.at(x + dx * i * sign, y + dy * i * sign) == (n % 2 == 0)) { r[k]++; i++; if (i > limit) return -1 } }
            return i
        }
        val back = walk(-1, intArrayOf(2, 1, 0)); val on = walk(1, intArrayOf(2, 3, 4))
        if (back < 0 || on < 0 || !alike(r)) return null
        val start = (if (dx == 1) x else y) - back + 1
        return start + r[0] + r[1] + (r[2] - 1) / 2f to r.sum().toFloat()
    }

    /** Плоскость кода → кадр: по четырём точкам */
    private class Plane(from: List<Pair<Float, Float>>, to: List<Pair<Float, Float>>) {
        private val k = DoubleArray(8)
        init {
            val m = Array(8) { DoubleArray(9) }
            for (i in 0..3) {
                val (u, v) = from[i]; val (x, y) = to[i]
                m[2 * i] = doubleArrayOf(u.toDouble(), v.toDouble(), 1.0, 0.0, 0.0, 0.0, -u.toDouble() * x, -v.toDouble() * x, x.toDouble())
                m[2 * i + 1] = doubleArrayOf(0.0, 0.0, 0.0, u.toDouble(), v.toDouble(), 1.0, -u.toDouble() * y, -v.toDouble() * y, y.toDouble())
            }
            for (c in 0..7) {
                val p = (c..7).maxBy { abs(m[it][c]) }
                val t = m[p]; m[p] = m[c]; m[c] = t
                if (abs(t[c]) > 1e-9) for (r in 0..7) if (r != c) { val f = m[r][c] / t[c]; for (i in c..8) m[r][i] -= f * t[i] }
            }
            for (i in 0..7) k[i] = if (abs(m[i][i]) > 1e-9) m[i][8] / m[i][i] else 0.0
        }
        fun on(b: Bits, u: Float, v: Float): Boolean {
            val z = k[6] * u + k[7] * v + 1
            return b.at(((k[0] * u + k[1] * v + k[2]) / z).toFloat(), ((k[3] * u + k[4] * v + k[5]) / z).toFloat())
        }
        fun at(u: Float, v: Float): Pair<Float, Float> { val z = k[6] * u + k[7] * v + 1; return ((k[0] * u + k[1] * v + k[2]) / z).toFloat() to ((k[3] * u + k[4] * v + k[5]) / z).toFloat() }
    }
    private fun grid(b: Bits, c: Mark, r: Mark, d: Mark, v: Int): Array<BooleanArray>? {
        val n = v * 4 + 17
        val far = n - 3.5f
        val seen = listOf(c.x to c.y, r.x to r.y, d.x to d.y)
        val corners = listOf(3.5f to 3.5f, far to 3.5f, 3.5f to far)
        var plane = Plane(corners + (far to far), seen + (r.x + d.x - c.x to r.y + d.y - c.y))
        if (v > 1) {
            // Наклон выдаёт четвёртая, маленькая метка: ищем её около того места, где ей быть
            val at = n - 6.5f
            var best = 0; var spot = 0f to 0f; var close = 99f
            val reach = 2 + n / 6
            for (i in -reach * 3..reach * 3) for (j in -reach * 3..reach * 3) {
                val u = at + i / 3f; val w = at + j / 3f
                var hit = 0
                for (y in -2..2) for (x in -2..2) if (plane.on(b, u + x, w + y) == (max(abs(x), abs(y)) != 1)) hit++
                val off = hypot(i / 3f, j / 3f)
                if (hit > best || hit == best && off < close) { best = hit; spot = u to w; close = off }
            }
            if (best >= 22) plane = Plane(corners + (at to at), seen + plane.at(spot.first, spot.second))
        }
        // Полоски «через одну» между метками: не сошлись — версия не та
        var beat = 0
        for (i in 8 until n - 8) { if (plane.on(b, i + .5f, 6.5f) == (i % 2 == 0)) beat++; if (plane.on(b, 6.5f, i + .5f) == (i % 2 == 0)) beat++ }
        if (beat < (n - 16) * 2 * 0.8f) return null
        return Array(n) { y -> BooleanArray(n) { x ->
            var on = 0
            for ((p, q) in NEAR) if (plane.on(b, x + p, y + q)) on++
            on >= 3
        } }
    }
    private val NEAR = listOf(.5f to .5f, .3f to .5f, .7f to .5f, .5f to .3f, .5f to .7f)

    // Точки → текст

    private fun decode(m: Array<BooleanArray>): String? {
        val n = m.size; val v = (n - 17) / 4
        val mask = mask(m) ?: return null
        val fixed = Array(n) { y -> BooleanArray(n) { x -> x == 6 || y == 6 || x < 9 && y < 9 || x < 9 && y >= n - 8 || x >= n - 8 && y < 9 } }
        val al = Qr.ALIGN[v - 1]
        for ((i, cx) in al.withIndex()) for ((j, cy) in al.withIndex()) {
            if (i == 0 && j == 0 || i == 0 && j == al.lastIndex || i == al.lastIndex && j == 0) continue
            for (y in -2..2) for (x in -2..2) fixed[cy + y][cx + x] = true
        }
        if (v >= 7) for (i in 0 until 18) { fixed[i / 3][n - 11 + i % 3] = true; fixed[n - 11 + i % 3][i / 3] = true }
        val (ec, groups) = Qr.BLOCKS[v - 1]
        val sizes = groups.flatMap { (times, len) -> List(times) { len } }
        val stream = IntArray(sizes.sum() + ec * sizes.size)
        var i = 0
        var right = n - 1
        while (right >= 1) {
            if (right == 6) right = 5
            for (step in 0 until n) for (x in intArrayOf(right, right - 1)) {
                val y = if ((right + 1) and 2 == 0) n - 1 - step else step
                if (!fixed[y][x] && i < stream.size * 8) { if (m[y][x] != Qr.MASKS[mask](x, y)) stream[i ushr 3] = stream[i ushr 3] or (128 ushr (i and 7)); i++ }
            }
            right -= 2
        }
        val parts = sizes.map { IntArray(it + ec) }
        var at = 0
        for (k in 0 until sizes.max()) for ((p, len) in parts.zip(sizes)) if (k < len) p[k] = stream[at++]
        for (k in 0 until ec) for ((p, len) in parts.zip(sizes)) p[len + k] = stream[at++]
        val data = parts.zip(sizes).flatMap { (p, len) -> if (mend(p, ec)) p.take(len) else return null }
        fun bits(from: Int, len: Int): Int { var x = 0; for (q in from until from + len) x = x * 2 + (data[q ushr 3] ushr (7 - (q and 7)) and 1); return x }
        val count = if (v < 10) 8 else 16
        if (bits(0, 4) != 4) return null
        val len = bits(4, count)
        if (4 + count + len * 8 > data.size * 8) return null
        return String(ByteArray(len) { bits(4 + count + it * 8, 8).toByte() })
    }
    /** Маска из служебных точек: они записаны дважды и терпят три ошибки */
    private fun mask(m: Array<BooleanArray>): Int? {
        val n = m.size
        var a = 0; var b = 0
        fun put(x: Int, y: Int) = if (m[y][x]) 1 else 0
        for (i in 0 until 15) {
            a = a or ((when { i < 6 -> put(8, i); i == 6 -> put(8, 7); i == 7 -> put(8, 8); i == 8 -> put(7, 8); else -> put(14 - i, 8) }) shl i)
            b = b or ((if (i < 8) put(n - 1 - i, 8) else put(8, n - 15 + i)) shl i)
        }
        val best = (0 until 8).map { k ->
            var r = k
            repeat(10) { r = (r shl 1) xor ((r ushr 9) * 0x537) }
            val w = ((k shl 10) or r) xor 0x5412
            k to min(Integer.bitCount(w xor a), Integer.bitCount(w xor b))
        }.minBy { it.second }
        return best.first.takeIf { best.second <= 3 }
    }
    private val EXP = IntArray(512).also { var x = 1; for (i in 0 until 255) { it[i] = x; it[i + 255] = x; x = Qr.mul(x, 2) } }
    private val LOG = IntArray(256).also { for (i in 0 until 255) it[EXP[i]] = i }
    private fun over(a: Int, b: Int) = if (a == 0) 0 else EXP[LOG[a] + 255 - LOG[b]]
    /** Рид — Соломон: чинит блок на месте. false — ошибок больше, чем можно исправить */
    private fun mend(p: IntArray, ec: Int): Boolean {
        fun syndromes() = IntArray(ec) { k -> p.fold(0) { s, c -> Qr.mul(s, EXP[k]) xor c } }
        val s = syndromes()
        if (s.all { it == 0 }) return true
        // Берлекэмп — Мэсси: многочлен, корни которого — места ошибок
        var c = intArrayOf(1); var old = intArrayOf(1)
        var len = 0; var gap = 1; var last = 1
        for (k in 0 until ec) {
            var d = s[k]
            for (i in 1..len) if (i < c.size) d = d xor Qr.mul(c[i], s[k - i])
            if (d == 0) { gap++; continue }
            val f = over(d, last)
            val next = c.copyOf(max(c.size, old.size + gap))
            for (i in old.indices) next[i + gap] = next[i + gap] xor Qr.mul(f, old[i])
            if (2 * len <= k) { len = k + 1 - len; old = c; last = d; gap = 1 } else gap++
            c = next
        }
        if (len * 2 > ec) return false
        val wrong = IntArray(ec) { k -> (0..min(k, c.size - 1)).fold(0) { x, i -> x xor Qr.mul(c[i], s[k - i]) } }
        fun value(poly: IntArray, x: Int) = poly.foldRight(0) { a, acc -> Qr.mul(acc, x) xor a }
        var fixed = 0
        for (i in p.indices) {
            val power = p.size - 1 - i
            val x = EXP[(255 - power % 255) % 255]
            if (value(c, x) != 0) continue
            // Форни: чему равна ошибка на найденном месте
            var slope = 0
            for (k in 1 until c.size step 2) { var t = c[k]; repeat(k - 1) { t = Qr.mul(t, x) }; slope = slope xor t }
            if (slope == 0) return false
            p[i] = p[i] xor Qr.mul(EXP[power % 255], over(value(wrong, x), slope))
            fixed++
        }
        return fixed == len && syndromes().all { it == 0 }
    }
}

/** Пропуск с сайта: «https://мой-сервер/link#ключ» */
class DevicePass(val server: String, val key: String) {
    companion object {
        private val SHAPE = Regex("(https?://[^\\s#?]+)/link#([A-Za-z0-9_-]{16,64})")
        fun parse(text: String): DevicePass? = SHAPE.matchEntire(text.trim())?.destructured?.let { (server, key) -> DevicePass(server, key) }
    }
}
