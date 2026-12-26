package rest.daly.cinema.core

import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.temporal.ChronoUnit
import kotlin.math.abs
import kotlinx.serialization.Serializable

/** Фильм ещё не вышел в хорошем качестве */
@Serializable data class Premiere(
    /** Уже идёт в кино */
    val showing: Boolean = false,
    /** Дни без времени: 2026-12-03 */
    val cinema: String,
    /** null — выпуск не объявлен */
    val home: String? = null,
    /** Просили сказать, когда выйдет */
    val waiting: Boolean = false,
) {
    /** Чего ждать: выхода, если день объявлен, иначе — премьеры. В Swift — `when`, здесь это слово языка */
    fun date(now: Instant = Instant.now()): String =
        if (home != null) L("Выйдет %@", day(home, now)) else L("В\u00A0кино %@%@", if (showing) L("с\u00A0") else "", day(cinema, now))
    /** Строка на странице фильма */
    fun line(now: Instant = Instant.now()): String =
        listOfNotNull(if (showing) L("Пока только в\u00A0кино") else L("Ещё не\u00A0вышел"), if (showing && home == null) null else date(now)).joinToString(" · ")

    companion object {
        /** Год нужен, только когда день далеко */
        fun day(s: String, now: Instant = Instant.now()): String {
            val d = runCatching { LocalDate.parse(s.take(10)) }.getOrNull() ?: return s
            return Format.date(d, year = abs(ChronoUnit.DAYS.between(now.atZone(ZoneId.systemDefault()).toLocalDate(), d)) > 300)
        }
    }
}

/** Другие виды одной полки: берутся по нажатию */
@Serializable data class ShelfChoice(val id: String, val title: String)

/** out — уже вышла, progress — 0…1 у начатой */
@Serializable data class SagaPart(val item: DiscoverItem, val date: String? = null, val out: Boolean = false, val watched: Boolean = false, val progress: Double)
/** Франшиза по порядку. total и watched считают вышедшие части */
@Serializable data class Saga(
    val id: String,
    val name: String,
    val posterUrl: String? = null,
    val backdropUrl: String? = null,
    val total: Int,
    val watched: Int,
    /** null — просмотрено всё, что вышло */
    val next: SagaPart? = null,
    /** Только на странице саги */
    val parts: Lossy<SagaPart>? = null,
) {
    val begun get() = watched > 0 || (next?.progress ?: 0.0) > 0
    val seen get() = if (begun) L("Посмотрено %@ из\u00A0%@", watched, total) else count(total, "часть", "части", "частей")
    /** Место следующей среди всех частей, с нуля */
    val nextIndex: Int? get() = parts?.indexOfFirst { it.item == next?.item }?.takeIf { it >= 0 }
}
@Serializable data class SagaRef(val id: String, val name: String)
