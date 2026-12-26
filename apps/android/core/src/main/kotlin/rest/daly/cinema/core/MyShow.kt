package rest.daly.cinema.core

import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import kotlinx.serialization.Serializable

/** date — день выхода, «2026-12-29» */
@Serializable data class EpisodePlace(val season: Int, val episode: Int, val title: String? = null, val date: String? = null)

/** Сериал, который человек смотрит: что включить, чего ещё нет на сервере и чего ждать */
@Serializable data class MyShow(
    val title: TitleCard,
    /** Сколько вышло и не просмотрено; ready — сколько из них есть на сервере */
    val left: Int,
    val ready: Int,
    val target: PlayTarget? = null,
    val still: String? = null,
    val absent: EpisodePlace? = null,
    val next: EpisodePlace? = null,
) {
    enum class State { play, absent, wait }
    val id get() = title.id
    val state get() = if (target != null) State.play else if (left > 0) State.absent else State.wait
}

private fun place(p: EpisodePlace): String = L("%@ сезон · %@ серия", p.season, p.episode)

/** «завтра», «29 декабря», а через полгода и дальше — ещё и год */
fun Format.day(date: String, now: Instant = Instant.now()): String? {
    val at = runCatching { LocalDate.parse(date) }.getOrNull() ?: return null
    return when (val days = ChronoUnit.DAYS.between(now.atZone(ZoneId.systemDefault()).toLocalDate(), at)) {
        0L -> L("сегодня")
        1L -> L("завтра")
        else -> at.format(DateTimeFormatter.ofPattern(if (days > 180) "d MMMM yyyy" else "d MMMM", Lang.locale))
    }
}

data class ShowText(val sub: String, val note: String)
/** Под карточкой — одна строка: что дальше и сколько осталось */
fun Format.brief(s: MyShow, now: Instant = Instant.now()): String = show(s, now).sub.let { if (s.state == MyShow.State.play) L("%@ · осталось %@", it, s.left) else it }
/** Какая серия, сколько осталось и, своей строкой, когда новая */
fun Format.show(s: MyShow, now: Instant = Instant.now()): ShowText {
    val next = s.next?.date?.let { day(it, now) }
    if (s.state == MyShow.State.wait) {
        return if (s.next == null || next == null) ShowText(L("Вышедшее просмотрено"), L("Дата новой серии неизвестна")) else ShowText(L("Новая серия %@", next), place(s.next))
    }
    val left = plural(s.left, "Осталась\u00A0{n} серия", "Осталось\u00A0{n} серии", "Осталось\u00A0{n} серий").replace("{n}", "${s.left}") +
        if (s.ready > 0 && s.ready < s.left) L(", на\u00A0сервере\u00A0— %@", s.ready) else ""
    val sub = if (s.target != null) place(s.target).orEmpty() else (s.absent?.let { "${place(it)} · " } ?: "") + L("на\u00A0сервере нет")
    return ShowText(sub, listOfNotNull(left, next?.let { L("Новая серия %@", it) }).joinToString("\n"))
}
