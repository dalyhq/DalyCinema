package rest.daly.cinema.core

import java.time.Instant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NotifyTest {
    private fun me(notify: NotifySettings? = null, requests: Boolean = true) =
        Wire.json.decodeFromString<Me>("""{"id":"u","name":"М","roles":["viewer"],"settings":{},"features":{"downloads":true,"requests":$requests}}""").let { it.copy(settings = it.settings.copy(notify = notify)) }
    private fun notice(id: String, kind: NoticeKind = NoticeKind.episode, at: String = "2026-12-20T10:00:00Z", read: Boolean = false) = Notice(id, kind, "Т", "", "/title/t", at = Instant.parse(at), read = read)
    private val noon = Instant.parse("2026-12-20T12:00:00Z")

    /** Пояс человека, а не устройства; концы одинаковые — тихих часов нет */
    @Test fun quietHours() {
        val night = NotifySettings.Quiet("23:00", "08:00", zone = "Asia/Tokyo")
        fun at(s: String, q: NotifySettings.Quiet = night) = q.covers(Instant.parse("2026-12-20T$s:00Z"))
        // Токио впереди на девять часов
        assertEquals(listOf(false, true, true, false), listOf("13:59", "14:00", "22:59", "23:00").map { at(it) })
        val byOffset = NotifySettings.Quiet("13:00", "15:00", zone = "нет такого", offset = 60)
        assertEquals(listOf(false, true, false), listOf("11:59", "12:30", "14:00").map { at(it, byOffset) })
        assertFalse(at("10:00", NotifySettings.Quiet("10:00", "10:00", zone = "UTC")))
    }

    @Test fun freshOnly() {
        val old = notice("a")
        val all = listOf(notice("c", at = "2026-12-20T11:00:00Z"), old, notice("b", read = true), notice("d", NoticeKind.request), notice("e", NoticeKind.friend))
        fun ids(me: Me, shown: Set<String> = emptySet()) = Notify.fresh(all, me, shown, noon).map { it.id }
        assertEquals(listOf("a", "d", "e", "c"), ids(me()))
        // Уже показанное не повторяем, а дополненное сервером — новость
        assertEquals(listOf("d", "e", "c"), ids(me(), setOf(old.trace)))
        assertEquals(listOf("a", "d", "e", "c"), ids(me(), setOf(old.copy(at = noon).trace)))
        // Выключенное человеком и модуль, которого нет
        assertEquals(listOf("a", "c"), ids(me(NotifySettings(off = listOf("friend")), requests = false)))
        assertTrue(ids(me(NotifySettings(quiet = NotifySettings.Quiet("11:00", "13:00", zone = "UTC")))).isEmpty())
    }
    @Test fun notAllAtOnce() {
        val all = (0..20).map { notice("n$it", at = "2026-12-20T10:%02d:00Z".format(it)) }
        assertEquals((13..20).map { "n$it" }, Notify.fresh(all, me(), emptySet(), noon).map { it.id })
    }
}
