package rest.daly.cinema.core

import java.time.Instant
import kotlinx.serialization.Serializable

// Скачивание для просмотра без сети: договор с сервером и то, что можно решить без сети и диска.

@Serializable data class OfflineOrder(
    val titleId: String,
    val episodeId: String? = null,
    /** Дорожка другой серии тоже годится: сервер подберёт такую же */
    val audioTrackId: String? = null,
    val quality: Quality? = null,
    val caps: ClientCaps? = null,
)
@Serializable data class OfflineOptions(val audio: List<AudioTrack>, val audioTrackId: String? = null, val qualities: List<Size>) {
    @Serializable data class Size(val quality: Quality, val height: Int, val sizeBytes: Long)
}
@Serializable data class OfflineCopy(
    val id: String,
    val state: State,
    val progress: Double? = null,
    val sizeBytes: Long,
    /** Только в ответе на просьбу */
    val session: PlaybackSession? = null,
) {
    @Serializable(State.Raw::class) enum class State { queued, preparing, ready, failed; object Raw : LenientEnum<State>(entries, queued) }
}
/** Как обстоит дело на сервере после обмена местами */
@Serializable data class OfflineNow(
    val titleId: String,
    val episodeId: String? = null,
    /** Тайтл больше не открыт этому человеку */
    val closed: Boolean,
    val positionMs: Int? = null,
    val watched: Boolean? = null,
    val agoMs: Long? = null,
)

/** Где остановились в скачанном */
@Serializable data class SavedPlace(
    val positionMs: Int = 0,
    val durationMs: Int = 0,
    /** Досмотрено хоть раз; нынешний просмотр досмотрен, если место при этом нулевое */
    val watched: Boolean = false,
    val at: Date,
    /** Сервер об этом месте знает */
    val sent: Boolean = false,
    /** Просмотр в истории: повтор отправки его не удвоит */
    val logId: String,
    val watchedMs: Int = 0,
) {
    val finished: Boolean get() = watched && positionMs == 0
}

/** Одно скачанное видео: фильм или серия */
@Serializable data class SavedVideo(
    val card: TitleCard,
    val episode: Episode? = null,
    val quality: Quality,
    val audioTrackId: String? = null,
    val state: State = State.waiting,
    /** Копия на сервере, пока её не забрали */
    val copyId: String? = null,
    /** Сколько сервер уже приготовил, 0…1 */
    val prepared: Double? = null,
    val bytes: Long = 0,
    val total: Long = 0,
    val error: String? = null,
    val session: PlaybackSession? = null,
    val place: SavedPlace? = null,
    /** Досмотрено здесь, а не когда-то раньше: такое можно убирать само */
    val seenHere: Boolean = false,
) {
    @Serializable enum class State { waiting, preparing, loading, paused, done, failed }
    companion object { fun id(title: String, episode: String?): String = episode ?: title }

    val id: String get() = id(card.id, episode?.id)
    val active: Boolean get() = state == State.preparing || state == State.loading
    val fraction: Double get() = if (total > 0) minOf(1.0, bytes.toDouble() / total) else 0.0
    val watched: Boolean get() = place?.watched ?: episode?.watched ?: card.watched
    val positionMs: Int get() = place?.positionMs ?: session?.positionMs ?: 0
    val durationMs: Int get() = session?.durationMs ?: episode?.durationMs ?: 0
    val progress: Double get() = if (positionMs > 0 && durationMs > 0) minOf(1.0, positionMs.toDouble() / durationMs) else 0.0
}

object Offline {
    /** Столько загрузок идёт сразу: в фоне система будит нас редко, и следующая должна быть уже начата */
    const val atOnce = 4
    /** Место, которое не занимаем никогда */
    const val spareBytes = 500_000_000L

    /** Что начинать теперь, по порядку очереди */
    fun next(items: List<SavedVideo>): List<String> =
        items.filter { it.state == SavedVideo.State.waiting }.take(maxOf(0, atOnce - items.count { it.active })).map { it.id }

    /** Просмотр скачанного сдвинулся: `ended` — доиграло само */
    fun moved(d: SavedVideo, ms: Int, ended: Boolean, watchedMs: Int, logId: String, now: Instant): SavedVideo {
        val s = d.session ?: return d
        val tail = Playback.tailStart(s.markers, s.durationMs) ?: s.durationMs
        val done = ended || (s.durationMs > 0 && (ms >= tail || ms * 100L >= s.durationMs * 93L))
        val before = d.place?.takeIf { it.logId == logId }?.watchedMs ?: 0
        val place = SavedPlace(positionMs = if (done) 0 else ms, durationMs = s.durationMs, watched = done || d.watched, at = now, logId = logId, watchedMs = before + watchedMs)
        return d.copy(place = place, seenHere = done || d.seenHere)
    }

    /** Ответ сервера уже учёл наше место: он и есть правда. Но если за время обмена место сдвинулось, наше свежее */
    fun merged(place: SavedPlace?, sent: SavedPlace?, n: OfflineNow, now: Instant): SavedPlace? {
        if (place != sent) return place
        // Сервер места не запомнил: слишком рано, чтобы это считать просмотром
        val ago = n.agoMs ?: return place?.copy(sent = true)
        return SavedPlace(positionMs = n.positionMs ?: 0, durationMs = place?.durationMs ?: 0, watched = n.watched ?: false, at = now.minusMillis(ago), sent = true,
            logId = place?.logId ?: "", watchedMs = place?.watchedMs ?: 0)
    }

    /** Скачанная следующая серия: та, что назвал сервер, а без неё — ближайшая по номеру */
    fun after(d: SavedVideo, items: List<SavedVideo>): SavedVideo? {
        val e = d.episode ?: return null
        val ready = items.filter { it.state == SavedVideo.State.done && it.card.id == d.card.id }
        d.session?.next?.let { n -> return ready.firstOrNull { it.episode?.id == n.id } }
        return ready.firstOrNull { it.episode?.season == e.season && it.episode.number == e.number + 1 }
    }

    data class Group(val card: TitleCard, val items: List<SavedVideo>) { val id: String get() = card.id }
    /** Последнее скачанное — выше; серии — по порядку */
    fun groups(items: List<SavedVideo>): List<Group> {
        val by = items.groupBy { it.card.id }
        return items.asReversed().map { it.card.id }.distinct().map { id ->
            val list = by.getValue(id)
            Group(list.last().card, list.sortedWith(compareBy({ it.episode?.season ?: 0 }, { it.episode?.number ?: 0 })))
        }
    }

    /** Что убрать само: досмотренное здесь, о чём сервер уже знает */
    fun stale(items: List<SavedVideo>, playing: String?): List<String> =
        items.filter { it.state == SavedVideo.State.done && it.seenHere && it.id != playing && it.place?.finished == true && it.place.sent }.map { it.id }

    /** Одной строкой под названием. `held` — ждём Wi-Fi или сети */
    fun status(d: SavedVideo, held: String?): String = when (d.state) {
        SavedVideo.State.waiting -> held ?: L("В\u00A0очереди")
        SavedVideo.State.preparing -> held ?: d.prepared?.let { L("Сервер готовит · %@\u00A0%%", (it * 100).toInt()) } ?: L("Сервер готовит")
        SavedVideo.State.loading -> held ?: if (d.total > 0) L("%@ из\u00A0%@", Format.size(d.bytes), Format.size(d.total)) else L("Скачивается")
        SavedVideo.State.paused -> L("Пауза · %@\u00A0%%", (d.fraction * 100).toInt())
        SavedVideo.State.failed -> d.error ?: L("Не\u00A0скачалось")
        SavedVideo.State.done ->
            if (d.positionMs > 0) "${Format.left(maxOf(0, d.durationMs - d.positionMs))} · ${Format.size(d.total)}"
            else "${if (d.watched) L("Просмотрено") else Format.quality(d.quality)} · ${Format.size(d.total)}"
    }
}

/** Играет скачанное: сервер о просмотре узнаёт потом */
val PlaybackSession.isLocal: Boolean get() = url.startsWith("file:")
