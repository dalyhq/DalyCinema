package rest.daly.cinema.core

import kotlin.math.abs
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Те же проверки, что у сайта: apps/web/tests/together.test.ts */
class TogetherTest {
    private val zero = ServerTime("2026-01-01T00:00:00.000Z")!!.ms
    private fun room(state: RoomState = RoomState.playing, ms: Double = 1000.0, people: List<Pair<String, Boolean>> = emptyList(), id: String = "r") =
        Room(id, Wire.json.decodeFromString<TitleCard>("""{"id":"t","kind":"movie","title":"Т"}"""), host = Room.Host("a", "a"), people = people.map { RoomPerson(it.first, it.first, ready = it.second) },
            state = state, positionMs = ms, at = ServerTime(zero))

    private class Point(val t: Int, val d: Double)
    /** Плеер в воображении: идёт со своей скоростью, перемотка занимает `lag` мс */
    private fun play(drift: Double, lag: Double = 0.0, speed: Double = 1.0, ms: Int = 30_000): Pair<List<Point>, Int> {
        val k = Keeper()
        var d = drift
        var hold = 0.0
        var seeks = 0
        val log = mutableListOf<Point>()
        for (t in 0 until ms step 250) {
            if (hold > 0) { val h = minOf(hold, 250.0); hold -= h; d -= h; continue }
            val s = k.next(d, t.toDouble())
            s.seek?.let { seeks++; d = it; hold = lag }
            log += Point(t, d)
            d += 250 * (s.rate * speed - 1)
        }
        return log to seeks
    }

    @Test fun clockTrustsFastestAnswer() {
        val c = ServerClock()
        assertTrue(!c.known && c.now(5.0) == 5.0)
        c.pong(sent = 1000.0, now = 6200.0, got = 1400.0)
        c.pong(sent = 2000.0, now = 7010.0, got = 2020.0)
        assertTrue(c.known && c.now(3000.0) == 8000.0)
        // Мусор не в счёт
        c.pong(sent = 10.0, now = 0.0, got = 0.0)
        c.pong(sent = 0.0, now = Double.NaN, got = 1.0)
        assertEquals(8000.0, c.now(3000.0), 0.0)
    }
    @Test fun clockForgetsOldAnswers() {
        val c = ServerClock()
        c.pong(sent = 0.0, now = 100.0, got = 0.0)
        for (i in 1..8) c.pong(sent = i * 1000.0, now = i * 1000.0 + 510, got = i * 1000.0 + 20)
        assertEquals(500.0, c.now(0.0), 0.0)
    }
    @Test fun serverTimeKeepsMilliseconds() {
        assertEquals(listOf(5010.0, 5000.0, 123.0, null), listOf("2026-01-01T00:00:05.010Z", "2026-01-01T00:00:05Z", "2026-01-01T03:00:00.123456+03:00", "не время").map { s -> ServerTime(s)?.let { it.ms - zero } })
    }

    @Test fun roomPosition() {
        assertEquals(3500.0, room().position(zero + 2500), 0.0)
        assertEquals(1000.0, room(RoomState.paused).position(zero + 2500), 0.0)
        assertEquals(1000.0, room().position(zero - 400), 0.0)
        assertEquals(5000.0, room().position(zero + 9e6, 5000.0), 0.0)
    }

    @Test fun nearIsLeftAlone() = assertEquals(Keeper.Step(), Keeper().next(40.0, 0.0))
    @Test fun rateIsGentle() = listOf(-250.0, -120.0, -61.0, 61.0, 120.0, 250.0).forEach { d ->
        val s = Keeper().next(d, 0.0)
        assertTrue("$d", s.seek == null && s.rate in 0.97..1.03 && (1 - s.rate) * d > 0)
    }
    @Test fun smallDriftNeedsNoSeek() = listOf(-240.0, 240.0).forEach { val (log, seeks) = play(it); assertTrue(seeks == 0 && abs(log.last().d) < 60) }
    @Test fun bigDriftIsOneSeek() { val (log, seeks) = play(4000.0); assertTrue(seeks == 1 && abs(log.last().d) < 60) }
    @Test fun slowSeekIsLearned() { val (log, seeks) = play(-9000.0, lag = 700.0); assertTrue(seeks == 2 && log.filter { it.t > 2500 }.all { abs(it.d) < 300 }) }
    @Test fun fastPlayerStaysClose() { val (log, seeks) = play(0.0, speed = 1.01, ms = 120_000); assertTrue(seeks == 0 && log.all { abs(it.d) < Keeper.farMs }) }
    @Test fun waitsAfterForeignSeek() {
        val k = Keeper()
        k.moved(1000.0)
        assertEquals(Keeper.Step(), k.next(900.0, 1200.0))
    }

    @Test fun reconnectGrowsToCeiling() {
        assertEquals(listOf(500.0, 4000.0, 8000.0), listOf(0, 3, 20).map { Reconnect.delayMs(it, 0.5) })
        assertTrue(Reconnect.delayMs(20, 1.0) <= 10_000)
    }
    @Test fun peopleWeWaitFor() {
        assertEquals(listOf("b"), room(RoomState.paused, people = listOf("a" to false, "b" to false, "c" to true)).waits("a"))
        assertTrue(room(people = listOf("b" to false)).waits(null).isEmpty())
        assertEquals(listOf("b"), room(people = listOf("a" to true, "b" to true)).joined(room(people = listOf("a" to true))))
    }

    @Test fun jumpsPastUs() {
        val w = JumpWatch()
        fun jump(ms: Double, now: Double, playing: Boolean = true) = w.jumped(ms, now, playing)
        assertEquals(listOf(false, false, true, false, true), listOf(jump(1000.0, 0.0), jump(1250.0, 250.0), jump(11_500.0, 500.0), jump(11_750.0, 750.0), jump(1750.0, 1000.0, false)))
        // Подгрузка и сон — не перемотка
        assertEquals(listOf(false, false), listOf(jump(1750.0, 1250.0), jump(90_000.0, 60_000.0)))
        // Вдвое быстрее — ещё не перемотка
        w.reset()
        assertFalse(w.jumped(0.0, 0.0, playing = true, rate = 2.0) || w.jumped(1980.0, 990.0, playing = true, rate = 2.0))
        w.reset()
        assertFalse(jump(5.0, 60_250.0))
    }

    private fun hear(s: String) = Wire.json.decodeFromString<RoomHear>(s)
    @Test fun messagesWeSend() {
        fun says(want: String, m: RoomSay) = assertEquals(Json.decodeFromString<JsonObject>(want), Json.decodeFromString<JsonObject>(m.text))
        says("""{"type":"seek","positionMs":1500}""", RoomSay.Seek(1500.4))
        says("""{"type":"ready","ready":false}""", RoomSay.Ready(false))
        says("""{"type":"ping","t":1700000000123}""", RoomSay.Ping(1_700_000_000_123.0))
        says("""{"type":"episode","episodeId":"e"}""", RoomSay.Episode("e"))
        says("""{"type":"rate","rate":1.5}""", RoomSay.Rate(1.5))
        says("""{"type":"audio","audioTrackId":"x"}""", RoomSay.Audio("x"))
        says("""{"type":"chat","text":"да"}""", RoomSay.Chat("да"))
        says("""{"type":"react","emoji":"🔥"}""", RoomSay.React("🔥"))
        says("""{"type":"sticker","sticker":"boom","x":0.5,"y":0.25,"size":0.2}""", RoomSay.Sticker("boom", RoomSay.Spot(0.5, 0.25, 0.2)))
        says("""{"type":"gif","gif":{"url":"https://gifs.example.org/a.gif","name":"а","width":2.5,"height":1.5},"x":0.5,"y":0.25,"size":0.2}""",
            RoomSay.Gif(Sticker(id = "a", name = "а", imageUrl = "https://gifs.example.org/a.gif", width = 2.5, height = 1.5), RoomSay.Spot(0.5, 0.25, 0.2)))
    }
    @Test fun messagesWeHear() {
        assertEquals(RoomHear.Pong(5.0, ServerTime(zero + 250)), hear("""{"type":"pong","t":5,"now":"2026-01-01T00:00:00.250Z"}"""))
        assertEquals(RoomHear.Pong(5.0, ServerTime(7.0)), hear("""{"type":"pong","t":5,"now":7}"""))
        assertEquals(RoomHear.Unknown, hear("""{"type":"чат"}"""))
        assertEquals(RoomHear.Hush("а"), hear("""{"type":"hush","text":"а"}"""))
        assertEquals("Привет", (hear("""{"type":"chat","messages":[{"id":"1","by":"a","name":"Лея","avatarUrl":null,"text":"Привет","at":"2026-01-01T00:00:00.123Z"}]}""") as RoomHear.Chat).messages[0].text)
        val s = (hear("""{"type":"sticker","id":"0a","by":"a","name":"Лея","sticker":{"id":"boom","name":"","width":1,"height":1,"mine":false},"x":0.5,"y":0.4,"size":0.2}""") as RoomHear.Sticker).thrown
        assertTrue(s.sticker.id == "boom" && s.y == 0.4)
        val r = (hear("""{"type":"room","room":{"id":"r","title":{"id":"t","kind":"series","title":"Т"},"episode":null,"host":{"id":"a","name":"Мира"},
            "people":[{"id":"a","name":"Мира","avatarUrl":null,"ready":true}],"state":"playing","positionMs":92000,"at":"2026-01-01T00:00:00.500Z",
            "audio":{"id":"x","lang":"ru","studio":"Тихая студия","dubType":"multi","by":"Мира"},"rate":1.5,"rateBy":"a"}}""") as RoomHear.Room).room
        assertTrue(r.position(zero + 1500) == 93_500.0 && r.people[0].ready && r.episode == null)
        fun track(id: String, lang: String, studio: String?, type: DubType) = AudioTrack(id = id, lang = lang, langName = lang, studio = studio, dubType = type, codec = "aac", channels = 2)
        val other = listOf(track("1", "ja", null, DubType.original), track("2", "ru", "Другая", DubType.multi), track("3", "ru", "Тихая студия", DubType.multi))
        assertEquals(listOf("3", null, "2"), listOf(other, other.take(1), other.subList(1, 2)).map { r.audio?.same(it)?.id })
    }

    @Test fun invites() {
        val id = "019b0000-0000-7000-8000-000000000001"
        val base = "http://cinema.local:8500".toHttpUrl()
        val link = Invite.link(room(id = id), base).toString()
        assertEquals("http://cinema.local:8500/watch/t?room=$id", link)
        val here = Invite.Found.Room(id)
        assertEquals(here, Invite.parse(" $link\n", base))
        assertEquals(here, Invite.parse("http://cinema.local:8500/watch/t?e=1&room=$id", base))
        assertEquals(here, Invite.parse("dalycinema://watch/t?room=$id", base))
        assertEquals(here, Invite.parse("http://cinema.example/watch/t?room=$id", "https://cinema.example".toHttpUrl()))
        assertEquals(Invite.Found.OtherServer, Invite.parse("https://other.example/watch/t?room=$id", base))
        assertEquals(Invite.Found.OtherServer, Invite.parse("http://cinema.local/watch/t?room=$id", base))
        for (s in listOf("http://cinema.local:8500/watch/t", "тихий маяк", "http://cinema.local:8500/watch/t?room=../../me", "http://cinema.local:8500/title/t?room=$id")) assertNull(s, Invite.parse(s, base))
    }
}
