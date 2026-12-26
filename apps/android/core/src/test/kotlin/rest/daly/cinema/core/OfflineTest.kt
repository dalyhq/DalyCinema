package rest.daly.cinema.core

import java.time.Instant
import kotlinx.serialization.encodeToString
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import rest.daly.cinema.core.SavedVideo.State

class OfflineTest {
    private val now = Instant.ofEpochSecond(1_800_000_000)
    private fun card(id: String) = Wire.json.decodeFromString<TitleCard>("""{"id":"$id","kind":"series","title":"$id","addedAt":"2026-12-20T10:00:00Z"}""")
    private fun session(episode: Episode?, markers: String = "[]") = Wire.json.decodeFromString<PlaybackSession>("""
        {"id":"c","title":{"id":"t","kind":"series","anime":false,"title":"Т","genres":[],"hasDub":false,"hasSubs":false,"inList":false,"liked":0,"watched":false,"addedAt":"2026-12-20T10:00:00Z"},
         "mode":"direct","url":"/api/offline/c/file","quality":"720","qualities":["720"],"durationMs":100000,"positionMs":5000,"versions":[],"selection":{},"subtitles":[],"skip":{"recap":"ask","opening":"ask","ending":"ask","credits":"ask"},"streaming":false,
         "version":{"id":"v","label":"720p","height":720,"codec":"h264","sizeBytes":1,"durationMs":100000,"audio":[],"subtitles":[],"streaming":false},"markers":$markers}""").copy(episode = episode)
    private fun episode(n: Int, season: Int = 1) = Episode(id = "e$season-$n", season = season, number = n, available = true, hasDub = true)
    private fun saved(n: Int, state: State = State.done, season: Int = 1, title: String = "t") = episode(n, season).let { SavedVideo(card(title), it, Quality.p720, state = state, session = session(it)) }

    /** Одновременно идёт немного, начатые и поставленные на паузу место в очереди не занимают дважды */
    @Test fun queue() {
        val list = listOf(saved(1), saved(2, State.loading), saved(3, State.preparing), saved(4, State.paused), saved(5, State.failed), saved(6, State.waiting), saved(7, State.waiting), saved(8, State.waiting))
        assertEquals(listOf("e1-6", "e1-7"), Offline.next(list))
        assertTrue(Offline.next((1..4).map { saved(it, State.loading) } + saved(9, State.waiting)).isEmpty())
    }

    @Test fun placeMovesAndFinishes() {
        var d = Offline.moved(saved(1), 40_000, ended = false, watchedMs = 9000, logId = "a", now = now)
        assertEquals(SavedPlace(positionMs = 40_000, durationMs = 100_000, at = now, logId = "a", watchedMs = 9000), d.place)
        assertEquals(0.4, d.progress, 0.0)
        d = Offline.moved(d, 50_000, ended = false, watchedMs = 10_000, logId = "a", now = now)
        assertEquals(19_000, d.place?.watchedMs)
        // Почти конец — досмотрено, место с начала
        d = Offline.moved(d, 94_000, ended = false, watchedMs = 0, logId = "a", now = now)
        assertTrue(d.place?.finished == true && d.positionMs == 0 && d.seenHere)
        // Пересматривают: отметка остаётся, просмотр в истории — новый
        d = Offline.moved(d, 10_000, ended = false, watchedMs = 4000, logId = "b", now = now)
        assertEquals(listOf(true, false, 4000), d.place?.run { listOf(watched, finished, watchedMs) })
        // Титры начались раньше последних процентов
        val film = saved(2).copy(session = session(null, """[{"id":"m","type":"credits","startMs":80000,"endMs":100000,"confidence":0.95,"verified":true,"source":"chapters"}]"""))
        assertEquals(true, Offline.moved(film, 81_000, ended = false, watchedMs = 0, logId = "c", now = now).place?.finished)
        // Шесть часов в миллисекундах, умноженные на сто, в Int не помещаются
        val long = saved(3).run { copy(session = session?.copy(durationMs = 21_600_000)) }
        assertEquals(listOf(false, true), listOf(10_000_000, 21_000_000).map { Offline.moved(long, it, ended = false, watchedMs = 0, logId = "d", now = now).seenHere })
    }

    /** Сервер решил, чьё место свежее; но сдвинувшееся за время обмена он ещё не видел */
    @Test fun placesMerge() {
        val mine = SavedPlace(positionMs = 40_000, durationMs = 100_000, at = now.minusSeconds(60), logId = "a")
        val theirs = OfflineNow("t", closed = false, positionMs = 70_000, watched = false, agoMs = 5000)
        val nothing = OfflineNow("t", closed = false)
        assertEquals(mine.copy(positionMs = 70_000, sent = true, at = now.minusSeconds(5)), Offline.merged(mine, mine, theirs, now))
        val later = mine.copy(positionMs = 45_000, at = now)
        assertEquals(later, Offline.merged(later, mine, theirs, now))
        // Первые секунды сервер просмотром не считает и ничего не помнит: своё место остаётся
        assertEquals(mine.copy(sent = true), Offline.merged(mine, mine, nothing, now))
        assertEquals(70_000, Offline.merged(null, null, theirs, now)?.positionMs)
        assertNull(Offline.merged(null, null, nothing, now))
    }

    @Test fun nextEpisode() {
        val first = saved(1)
        val list = listOf(first, saved(3), saved(2), saved(2, title = "other"))
        fun after(next: Int?) = Offline.after(first.copy(session = first.session?.copy(next = next?.let { episode(it) })), list)?.id
        // Сервер назвал следующей другую: пропуск лишнего решает он
        assertEquals(listOf("e1-2", "e1-3", null), listOf(null, 3, 4).map(::after))
        assertNull(Offline.after(saved(1), listOf(saved(1), saved(2, State.loading))))
    }

    @Test fun groupsAndCleaning() {
        val g = Offline.groups(listOf(saved(2), saved(1), saved(1, season = 2), saved(5, title = "b"), saved(3)))
        assertEquals(listOf("t", "b"), g.map { it.id })
        assertEquals(listOf("e1-1", "e1-2", "e1-3", "e2-1"), g[0].items.map { it.id })
        val fresh = Offline.moved(saved(1), 99_000, ended = true, watchedMs = 0, logId = "a", now = now)
        // Сервер ещё не знает, что досмотрено: убирать рано
        assertTrue(Offline.stale(listOf(fresh), null).isEmpty())
        val seen = fresh.copy(place = fresh.place?.copy(sent = true))
        assertEquals(listOf("e1-1"), Offline.stale(listOf(seen), null))
        assertTrue(Offline.stale(listOf(seen), "e1-1").isEmpty())
        // Досмотрено когда-то раньше, а скачано, чтобы пересмотреть
        assertTrue(Offline.stale(listOf(seen.copy(seenHere = false)), null).isEmpty())
    }

    @Test fun survivesDisk() {
        val d = Offline.moved(saved(1), 40_000, ended = false, watchedMs = 9000, logId = "a", now = now).copy(copyId = "c", total = 10, bytes = 5)
        assertEquals(d, Wire.json.decodeFromString<SavedVideo>(Wire.json.encodeToString(d)))
    }

    @Test fun statusText() {
        fun text(d: SavedVideo, held: String? = null) = Offline.status(d, held).replace(Format.nb, " ")
        val d = saved(1, State.loading).copy(bytes = 250_000_000, total = 1_000_000_000)
        assertEquals(0.25, d.fraction, 0.0)
        assertEquals("Ждёт Wi-Fi", text(d, "Ждёт Wi-Fi"))
        assertEquals("Пауза · 25 %", text(d.copy(state = State.paused)))
        assertEquals("Сервер готовит · 40 %", text(d.copy(state = State.preparing, prepared = 0.4)))
        assertEquals("В очереди, Скачивается, Не скачалось", listOf(d.copy(state = State.waiting), d.copy(total = 0), d.copy(state = State.failed)).joinToString { text(it) })
        assertEquals(listOf(false, true), d.session?.run { listOf(isLocal, copy(url = "file:///a.mp4").isLocal) })
    }
}
