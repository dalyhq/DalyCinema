package rest.daly.cinema.core

import java.time.Instant
import java.time.ZoneId
import java.time.ZoneOffset

// Уведомления на устройстве: что из колокольчика показать. Сервер приложению сам не пишет, оно спрашивает

/** Сейчас тихие часы: 23:00–08:00 переходит через полночь, одинаковые концы — никогда */
fun NotifySettings.Quiet.covers(now: Instant): Boolean {
    val at = zone?.let { runCatching { ZoneId.of(it) }.getOrNull() } ?: offset?.let { runCatching { ZoneOffset.ofTotalSeconds(it * 60) }.getOrNull() } ?: ZoneId.systemDefault()
    val t = now.atZone(at).let { it.hour * 60 + it.minute }
    val a = NotifySettings.minutes(from); val b = NotifySettings.minutes(to)
    return if (a <= b) t in a until b else t >= a || t < b
}

/** Одна и та же новость, дополненная сервером («ещё две серии»), — новая: вместе с id помним и время */
val Notice.trace: String get() = "$id|${at.toEpochMilli()}"

object Notify {
    /** Больше за раз не показываем: остальное ждёт в колокольчике */
    const val atOnce = 8

    /** Модуль выключили, а новости о прежнем остались. Место на диске касается любого сервера */
    fun fits(n: Notice, me: Me): Boolean = when (n.kind) {
        NoticeKind.request, NoticeKind.approved, NoticeKind.declined -> me.has(Features::requests)
        NoticeKind.problem -> me.has(Features::downloads) || n.href == "/admin/system" || n.href == "/settings/plugins"
        else -> true
    }
    /** Непрочитанное, о чём ещё не говорили и о чём человек хочет знать; старое — первым */
    fun fresh(all: List<Notice>, me: Me, shown: Set<String>, now: Instant): List<Notice> {
        val wishes = me.settings.notify ?: NotifySettings()
        // Отложенное тихими часами показанным не считается и придёт после них
        if (wishes.quiet?.covers(now) == true) return emptyList()
        return all.filter { !it.read && it.trace !in shown && fits(it, me) && wishes.wants(listOf(it.kind.name)) }.sortedBy { it.at }.takeLast(atOnce)
    }
}
