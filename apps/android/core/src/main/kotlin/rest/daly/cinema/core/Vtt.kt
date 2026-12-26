package rest.daly.cinema.core

import kotlin.math.roundToLong

/** Реплика субтитров: текст с курсивом и полужирным, место на кадре. `top` — песни и надписи сверху */
data class Cue(val startMs: Int, val endMs: Int, val runs: List<Run>, val top: Boolean = false) {
    data class Run(val text: String, val italic: Boolean = false, val bold: Boolean = false)
    val text: String get() = runs.joinToString("") { it.text }
}

/** Разбор WebVTT. Чужие и битые блоки пропускаются, остальные реплики живут */
object VTT {
    private val order = compareBy(Cue::startMs, Cue::endMs)
    private val gap = Regex("""[\s\p{Z}]+""")

    fun parse(source: String): List<Cue> {
        val lines = source.replace("\r\n", "\n").replace('\r', '\n').replace("\uFEFF", "").split('\n')
        val cues = mutableListOf<Cue>()
        var i = 0
        while (i < lines.size) {
            val line = lines[i++]
            val arrow = line.indexOf("-->")
            val start = if (arrow < 0) null else time(line.take(arrow))
            if (start == null) continue
            val rest = line.drop(arrow + 3).split(gap).filter { it.isNotEmpty() }
            val end = rest.firstOrNull()?.let(::time) ?: continue
            val from = i
            while (i < lines.size && lines[i].isNotBlank()) i++
            if (end <= start) continue
            val runs = markup(lines.subList(from, i).joinToString("\n"))
            if (runs.any { it.text.isNotBlank() }) cues += Cue(start, end, runs, isTop(rest.drop(1)))
        }
        return cues.sortedWith(order)
    }

    /** Куски субтитров захватывают немного прошлого: повторы на стыке выбрасываются */
    fun merge(a: List<Cue>, b: List<Cue>): List<Cue> {
        val known = a.toHashSet()
        return (a + b.filter { it !in known }).sortedWith(order)
    }

    /** Реплики, видимые в этот момент. Список отсортирован по началу */
    fun active(cues: List<Cue>, ms: Int): List<Cue> {
        var lo = 0
        var hi = cues.size
        while (lo < hi) { val m = (lo + hi) / 2; if (cues[m].startMs <= ms) lo = m + 1 else hi = m }
        return cues.subList(maxOf(0, lo - 64), lo).filter { it.endMs > ms }
    }

    fun time(s: String): Int? {
        val parts = s.trim().replace(',', '.').split(':').filter { it.isNotEmpty() }
        if (parts.size !in 2..3) return null
        val sec = parts.last().toDoubleOrNull()?.takeIf { it.isFinite() } ?: return null
        val minutes = parts.dropLast(1).fold(0L) { sum, p -> sum * 60 + (p.toIntOrNull() ?: return null) }
        return (minutes * 60_000 + (sec * 1000).roundToLong()).takeIf { it in Int.MIN_VALUE..Int.MAX_VALUE }?.toInt()
    }

    private fun isTop(settings: List<String>): Boolean {
        for (s in settings) if (s.startsWith("line:")) {
            val v = s.drop(5).split(',').firstOrNull { it.isNotEmpty() } ?: ""
            if (v.endsWith("%")) return (v.dropLast(1).toDoubleOrNull() ?: 100.0) < 50
            v.toIntOrNull()?.let { return it in 0..7 }
        }
        return false
    }

    fun markup(s: String): List<Cue.Run> {
        val runs = mutableListOf<Cue.Run>()
        var italic = 0
        var bold = 0
        val buffer = StringBuilder()
        fun flush() {
            if (buffer.isNotEmpty()) runs += Cue.Run(entities(buffer.toString()), italic > 0, bold > 0)
            buffer.clear()
        }
        var i = 0
        while (i < s.length) {
            val close = if (s[i] == '<') s.indexOf('>', i) else -1
            if (close < 0) { buffer.append(s[i++]); continue }
            when (s.substring(i + 1, close).lowercase().split('.', ' ').firstOrNull { it.isNotEmpty() }) {
                "i" -> { flush(); italic++ }
                "/i" -> { flush(); italic = maxOf(0, italic - 1) }
                "b" -> { flush(); bold++ }
                "/b" -> { flush(); bold = maxOf(0, bold - 1) }
            }
            i = close + 1
        }
        flush()
        return runs
    }

    // Амперсанд — последним: иначе «&amp;lt;» раскрылось бы дважды
    private val names = listOf("&lt;" to "<", "&gt;" to ">", "&nbsp;" to "\u00A0", "&lrm;" to "\u200E", "&rlm;" to "\u200F", "&quot;" to "\"", "&#39;" to "'", "&amp;" to "&")
    private fun entities(s: String): String = if ('&' !in s) s else names.fold(s) { t, (name, sign) -> t.replace(name, sign) }
}
