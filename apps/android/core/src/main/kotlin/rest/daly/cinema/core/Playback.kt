package rest.daly.cinema.core

import okhttp3.HttpUrl

/** Решения плеера без самого плеера: отметки, автопропуск, следующая серия, спрайты превью */
object Playback {
    /** Сомнительные отметки сами не пропускаются */
    const val autoConfidence = 0.8
    const val countdownMs = 10_000
    /** Сколько кнопка «Пропустить» видна без управления */
    const val freshMs = 6_000

    fun marker(ms: Int, markers: List<Marker>): Marker? = markers.firstOrNull { it.startMs <= ms && ms < it.endMs && it.type != MarkerType.unknown }

    fun mode(type: MarkerType, s: SkipSettings): SkipMode = when (type) {
        MarkerType.recap -> s.recap
        MarkerType.opening -> s.opening
        MarkerType.ending -> s.ending
        MarkerType.credits -> s.credits
        MarkerType.preview, MarkerType.unknown -> SkipMode.ask
    }

    sealed interface Offer {
        data object None : Offer
        data class Skip(val marker: Marker) : Offer
        data class AutoSkip(val marker: Marker) : Offer
        data class Next(val fromMs: Int) : Offer
    }

    /** Что предложить в этот момент */
    fun offer(ms: Int, markers: List<Marker>, skip: SkipSettings, durationMs: Int, hasNext: Boolean): Offer {
        if (hasNext) tailStart(markers, durationMs)?.let { if (ms >= it) return Offer.Next(it) }
        val m = marker(ms, markers) ?: return Offer.None
        // Конец фильма или последней серии: пропускать титры некуда
        if (durationMs - m.endMs < 2_000 && m.type != MarkerType.opening && m.type != MarkerType.recap) return Offer.None
        return when (mode(m.type, skip)) {
            SkipMode.never -> Offer.None
            SkipMode.ask -> Offer.Skip(m)
            SkipMode.auto -> if (m.verified || m.confidence >= autoConfidence) Offer.AutoSkip(m) else Offer.Skip(m)
        }
    }

    /**
     * Откуда до конца серии идут только титры и анонс. Сцена после титров «хвостом» не считается:
     * там предлагаем пропустить эндинг, а не уйти на следующую серию. Без отметок — последние 15 с
     */
    fun tailStart(markers: List<Marker>, durationMs: Int): Int? {
        if (durationMs <= 60_000) return null
        val tail = markers.filter { it.type == MarkerType.ending || it.type == MarkerType.credits || it.type == MarkerType.preview }.sortedByDescending { it.startMs }
        val from = tail.fold(durationMs) { from, m -> if (from - m.endMs <= 15_000) minOf(from, m.startMs) else from }
        if (from < durationMs) return from
        return if (tail.isEmpty()) durationMs - 15_000 else null
    }

    data class Tile(val sheet: Int, val column: Int, val row: Int)
    /** Плитка спрайта для момента: номер листа и место в нём */
    fun tile(s: Storyboard, ms: Int): Tile? {
        val per = s.columns * s.rows
        if (per <= 0 || s.intervalMs <= 0 || s.count <= 0) return null
        val i = (ms / s.intervalMs).coerceIn(0, s.count - 1)
        return Tile(i / per, i % per % s.columns, i % per / s.columns)
    }

    /** Дорожка плеера для дорожки сервера: по имени (NAME = id), иначе по порядку */
    fun audioIndex(id: String, tracks: List<AudioTrack>, options: List<String>): Int? {
        options.indexOf(id).let { if (it >= 0) return it }
        return tracks.indexOfFirst { it.id == id }.takeIf { it >= 0 && options.size == tracks.size }
    }
}

/** Подменяет в master.m3u8 служебные NAME на подписи: системное меню телевизора показывает их человеку */
object MasterPlaylist {
    private val URI = Regex("""URI="([^"]+)"""")
    fun rewrite(text: String, base: HttpUrl, names: Map<String, String>): String = text.split("\n").joinToString("\n") { raw ->
        if (!raw.startsWith("#")) return@joinToString if (raw.isBlank()) raw else base.resolve(raw)?.toString() ?: raw
        val line = names.entries.fold(raw) { l, (id, name) -> l.replace("NAME=\"$id\"", "NAME=\"${name.replace('"', '\'')}\"") }
        val uri = URI.find(line)?.groupValues?.get(1) ?: return@joinToString line
        base.resolve(uri)?.let { line.replace("URI=\"$uri\"", "URI=\"$it\"") } ?: line
    }
}
