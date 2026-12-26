package rest.daly.cinema.core

import java.time.Duration
import java.time.Instant
import kotlinx.serialization.Serializable

/** Последние досмотренные серии перед местом остановки, последняя — первой */
@Serializable data class Recall(val target: PlayTarget, val episodes: Lossy<Episode> = emptyList())

/** За две недели сериал успевает забыться: кнопка становится заметнее. Порог — как на сайте (`utils/recall.ts`) */
fun Format.longAgo(d: Instant, now: Instant = Instant.now()): Boolean = Duration.between(d, now) > Duration.ofDays(14)
fun Format.stopped(t: PlayTarget): String {
    val place = place(t)?.replace(" · ", ", ").orEmpty()
    return if (t.state == PlayState.resume) L("Вы остановились на\u00A0%@-й минуте: %@", t.positionMs / 60_000 + 1, place) else L("Дальше — %@", place)
}
fun Format.lastSeen(d: Instant, now: Instant = Instant.now()): String = L("Последний раз — %@", ago(d, now))
