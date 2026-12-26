package rest.daly.cinema.core

import kotlin.math.abs

/** QR-код без библиотек: байты, уровень M, версии 1–10. Перенос apps/web/app/utils/qr.ts */
object Qr {
    /** Блоки уровня M: байт коррекции на блок, дальше пары «блоков, байт данных» */
    internal val BLOCKS = listOf(
        intArrayOf(10, 1, 16), intArrayOf(16, 1, 28), intArrayOf(26, 1, 44), intArrayOf(18, 2, 32), intArrayOf(24, 2, 43), intArrayOf(16, 4, 27), intArrayOf(18, 4, 31),
        intArrayOf(22, 2, 38, 2, 39), intArrayOf(22, 3, 36, 2, 37), intArrayOf(26, 4, 43, 1, 44),
    ).map { b -> b[0] to b.drop(1).chunked(2).map { it[0] to it[1] } }
    internal val ALIGN = listOf(listOf(), listOf(6, 18), listOf(6, 22), listOf(6, 26), listOf(6, 30), listOf(6, 34), listOf(6, 22, 38), listOf(6, 24, 42), listOf(6, 26, 46), listOf(6, 28, 50))
    internal val MASKS = listOf<(Int, Int) -> Boolean>(
        { x, y -> (x + y) % 2 == 0 }, { _, y -> y % 2 == 0 }, { x, _ -> x % 3 == 0 }, { x, y -> (x + y) % 3 == 0 },
        { x, y -> (x / 3 + y / 2) % 2 == 0 }, { x, y -> x * y % 2 + x * y % 3 == 0 }, { x, y -> (x * y % 2 + x * y % 3) % 2 == 0 }, { x, y -> ((x + y) % 2 + x * y % 3) % 2 == 0 },
    )

    internal fun mul(a: Int, b: Int): Int { var r = 0; for (i in 7 downTo 0) { r = (r shl 1) xor ((r ushr 7) * 0x11D); r = r xor (((b ushr i) and 1) * a) }; return r }
    /** Байты коррекции Рида — Соломона */
    private fun ecc(data: List<Int>, n: Int): IntArray {
        val gen = IntArray(n).also { it[n - 1] = 1 }
        var root = 1
        repeat(n) { for (j in 0 until n) { gen[j] = mul(gen[j], root); if (j + 1 < n) gen[j] = gen[j] xor gen[j + 1] }; root = mul(root, 2) }
        val rem = IntArray(n)
        for (b in data) { val f = b xor rem[0]; rem.copyInto(rem, 0, 1); rem[n - 1] = 0; for (i in 0 until n) rem[i] = rem[i] xor mul(gen[i], f) }
        return rem
    }
    /** Чем меньше, тем легче прочитать: длинные полосы, квадраты 2×2, ложные метки, перекос тёмного */
    private fun penalty(m: Array<BooleanArray>): Int {
        val n = m.size
        var sum = 0; var dark = 0
        for (at in listOf<(Int, Int) -> Boolean>({ i, j -> m[i][j] }, { i, j -> m[j][i] })) for (i in 0 until n) {
            var run = 0
            val bits = StringBuilder()
            for (j in 0 until n) {
                bits.append(if (at(i, j)) 1 else 0)
                run = if (j > 0 && at(i, j) == at(i, j - 1)) run + 1 else 1
                if (run == 5) sum += 3 else if (run > 5) sum++
            }
            for (j in 0..n - 11) { val s = bits.substring(j, j + 11); if (s == "10111010000" || s == "00001011101") sum += 40 }
        }
        for (y in 0 until n) for (x in 0 until n) {
            if (m[y][x]) dark++
            if (x > 0 && y > 0 && m[y][x] == m[y - 1][x] && m[y][x] == m[y][x - 1] && m[y][x] == m[y - 1][x - 1]) sum += 3
        }
        return sum + abs(dark * 20 - n * n * 10) / (n * n) * 10
    }

    /** Точки кода, строка за строкой; null — текст длиннее, чем помещается */
    fun matrix(text: String): Array<BooleanArray>? {
        val bytes = text.toByteArray().map { it.toInt() and 255 }
        val v = BLOCKS.withIndex().indexOfFirst { (i, b) -> b.second.sumOf { it.first * it.second } * 8 >= 4 + (if (i < 9) 8 else 16) + bytes.size * 8 } + 1
        if (v == 0) return null
        val (ec, groups) = BLOCKS[v - 1]
        val cap = groups.sumOf { it.first * it.second }

        val bits = ArrayList<Int>()
        fun put(x: Int, len: Int) { for (i in len - 1 downTo 0) bits += (x ushr i) and 1 }
        put(4, 4); put(bytes.size, if (v < 10) 8 else 16); bytes.forEach { put(it, 8) }
        put(0, minOf(4, cap * 8 - bits.size))
        while (bits.size % 8 != 0) bits += 0
        val data = bits.chunked(8).mapTo(ArrayList()) { it.fold(0) { a, b -> a * 2 + b } }
        var pad = 0xEC
        while (data.size < cap) { data += pad; pad = pad xor 0xEC xor 0x11 }

        val parts = ArrayList<List<Int>>()
        var from = 0
        for ((n, k) in groups) repeat(n) { parts += data.subList(from, from + k); from += k }
        val codes = parts.map { ecc(it, ec) }
        val stream = ArrayList<Int>()
        for (i in 0 until parts.maxOf { it.size }) for (p in parts) if (i < p.size) stream += p[i]
        for (i in 0 until ec) for (c in codes) stream += c[i]

        val n = v * 4 + 17
        val m = Array(n) { BooleanArray(n) }
        // Служебные точки: данные и маска их не касаются
        val fixed = Array(n) { BooleanArray(n) }
        fun dot(x: Int, y: Int, on: Boolean) { if (x in 0 until n && y in 0 until n) { m[y][x] = on; fixed[y][x] = true } }
        for (i in 0 until n) { dot(6, i, i % 2 == 0); dot(i, 6, i % 2 == 0) }
        for ((cx, cy) in listOf(3 to 3, n - 4 to 3, 3 to n - 4)) for (y in -4..4) for (x in -4..4) { val d = maxOf(abs(x), abs(y)); dot(cx + x, cy + y, d != 2 && d != 4) }
        val al = ALIGN[v - 1]
        for ((i, cx) in al.withIndex()) for ((j, cy) in al.withIndex()) {
            if (i == 0 && j == 0 || i == 0 && j == al.lastIndex || i == al.lastIndex && j == 0) continue
            for (y in -2..2) for (x in -2..2) dot(cx + x, cy + y, maxOf(abs(x), abs(y)) != 1)
        }
        if (v >= 7) {
            var r = v
            repeat(12) { r = (r shl 1) xor ((r ushr 11) * 0x1F25) }
            val w = (v shl 12) or r
            for (i in 0 until 18) { val on = (w ushr i) and 1 == 1; val a = n - 11 + i % 3; val b = i / 3; dot(a, b, on); dot(b, a, on) }
        }
        fun format(mask: Int) {
            // Уровень M — биты 00
            var r = mask
            repeat(10) { r = (r shl 1) xor ((r ushr 9) * 0x537) }
            val w = ((mask shl 10) or r) xor 0x5412
            fun bit(i: Int) = (w ushr i) and 1 == 1
            for (i in 0..5) dot(8, i, bit(i))
            dot(8, 7, bit(6)); dot(8, 8, bit(7)); dot(7, 8, bit(8))
            for (i in 9 until 15) dot(14 - i, 8, bit(i))
            for (i in 0 until 8) dot(n - 1 - i, 8, bit(i))
            for (i in 8 until 15) dot(8, n - 15 + i, bit(i))
            dot(8, n - 8, true)
        }
        format(0)

        var i = 0
        var right = n - 1
        while (right >= 1) {
            if (right == 6) right = 5
            for (step in 0 until n) for (x in intArrayOf(right, right - 1)) {
                val y = if ((right + 1) and 2 == 0) n - 1 - step else step
                if (!fixed[y][x] && i < stream.size * 8) { m[y][x] = (stream[i ushr 3] ushr (7 - (i and 7))) and 1 == 1; i++ }
            }
            right -= 2
        }
        fun flip(k: Int) { for (y in 0 until n) for (x in 0 until n) if (!fixed[y][x] && MASKS[k](x, y)) m[y][x] = !m[y][x] }
        val best = (0 until 8).minBy { k -> format(k); flip(k); penalty(m).also { flip(k) } }
        format(best); flip(best)
        return m
    }
}
