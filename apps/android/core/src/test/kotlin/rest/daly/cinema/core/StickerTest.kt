package rest.daly.cinema.core

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Те же проверки, что у сайта: apps/web/tests/stickers.test.ts */
class StickerTest {
    @Test fun pictureWithoutBars() {
        assertEquals(Picture.Box(0.0, 100.0, 1600.0, 800.0), Picture.box(1600.0, 1000.0, 2.0, filled = false))
        assertEquals(Picture.Box(-200.0, 0.0, 2000.0, 1000.0), Picture.box(1600.0, 1000.0, 2.0, filled = true))
        assertEquals(Picture.Box(250.0, 0.0, 500.0, 500.0), Picture.box(1000.0, 500.0, 1.0, filled = false))
        assertEquals(160.0, Picture.box(160.0, 90.0, Double.NaN, filled = false).width, 0.0)
    }
    @Test fun samePlaceOnAnyScreen() {
        val box = Picture.box(1600.0, 1000.0, 2.0, filled = false)
        assertEquals(Picture.Point(0.5, 0.5), Picture.point(800.0, 500.0, box))
        assertNull(Picture.point(800.0, 50.0, box))
        assertNull(Picture.point(0.0, 0.0, Picture.Box(0.0, 0.0, 0.0, 0.0)))
    }
    @Test fun drawingsSitStraight() {
        val s = StickerThrow("ff", "a", "Лев", Sticker.drawings[0], 0.0, 0.0, 0.2)
        assertTrue(s.tilt == 0.0 && s.sticker.drawing == "glasses" && !s.sticker.foreign)
        assertEquals((255 % 21 - 10).toDouble(), s.copy(sticker = Sticker.emoji[0]).tilt, 0.0)
        assertNull(Sticker("1", "Мем", "/api/stickers/1/image").drawing)
    }
    @Test fun soundsAndClips() {
        val s = read<Sticker>("""{"id":"1","name":"Бам","imageUrl":"/stickers/crown.png","soundUrl":"/s","soundIcon":"💥","soundColor":"red","width":1,"height":1,"mine":true}""")
        assertTrue(s.loud && s.voiceable && s.soundIcon == "💥" && Sticker.drawings[0].voiceable && !Sticker.emoji[0].voiceable)
        val t = StickerThrow("ff", "a", "Лев", s, 0.0, 0.0, 0.2, 180.0)
        assertTrue(t.tilt == 180.0 && "\"angle\":-90" in RoomSay.Sticker("1", RoomSay.Spot(0.5, 0.5, 0.3, -90.0)).text && "angle" !in RoomSay.Sticker("1", RoomSay.Spot(0.5, 0.5, 0.3)).text)
        val p = read<KlipyPage>("""{"result":true,"data":{"data":[{"slug":"boat","title":"Лодка","file":{"mp4":"https://static.klipy.com/a.mp4","webp":"https://static.klipy.com/a.webp"},"file_meta":{"mp4":{"width":1280,"height":592}}},{"slug":"mute","file":{"gif":"https://static.klipy.com/b.gif"}}],"has_next":false}}""")
        val g = p.gifs(GifKind.clips, "лодка").single()
        assertTrue(g.clipUrl == "https://static.klipy.com/a.mp4" && g.id == "https://static.klipy.com/a.webp" && g.width == 1280.0)
        assertTrue(!g.voiceable)
        assertTrue("a.mp4" in RoomSay.Gif(g, RoomSay.Spot(0.5, 0.5, 0.3)).text)
    }
    @Test fun notTooOften() {
        val t = Throttle()
        assertEquals(List(6) { true } + false, List(7) { t.allows(it * 100.0) })
        assertTrue(t.allows(6500.0))
    }
    @Test fun klipyPage() {
        fun file(n: Int) = """{"url":"https://static.klipy.com/$n.webp","width":200,"height":100,"size":$n}"""
        val p = read<KlipyPage>("""{"result":true,"data":{"data":[{"id":7,"slug":"cat-7","title":"Кот","file":{"hd":{"webp":${file(9_000_000)}},"md":{"webp":${file(500)}},"xs":{"webp":${file(10)}}}},{"id":8,"slug":"empty","file":{}}],"has_next":true}}""")
        val g = p.gifs(GifKind.gifs, "кот").single()
        assertTrue(g.imageUrl == "https://static.klipy.com/500.webp" && g.gif?.thumb == "https://static.klipy.com/10.webp" && g.aspect == 2.0 && g.foreign && p.data?.hasNext == true)
        assertEquals("https://api.klipy.com/api/v1/k/stickers/trending?page=2&per_page=24&customer_id=me&content_filter=high&locale=ru&format_filter=webp%2Cgif",
            KlipyPage.url(GifAccess("https://api.klipy.com/api/v1/k", "me", "high"), GifKind.stickers, "", 2, "ru"))
    }
}

class HealthTest {
    private fun Health.take(now: Double, c: Health.Counted = Health.Counted(), drift: Double? = null) = take(now, c, aheadMs = 9000, rate = 1f, driftMs = drift, hidden = false)
    private fun JsonObject.int(k: String) = getValue(k).jsonPrimitive.int

    @Test fun countsPlayAndStalls() {
        val h = Health(0.0)
        // Первая загрузка — не ожидание
        h.state(playing = false, waiting = true, 0.0)
        h.state(playing = true, waiting = false, 2000.0)
        h.state(playing = false, waiting = true, 6000.0)
        h.state(playing = true, waiting = false, 7500.0)
        val o = h.take(10_000.0, Health.Counted(7, 5e6), drift = 12.6)
        assertEquals(listOf(6500, 1, 1500, 10_000, 7, 13, 5_000_000), listOf("playedMs", "stalls", "stallMs", "ms", "dropped", "driftMs", "netBps").map { o.int(it) })
        // Дальше — только новое
        val next = h.take(20_000.0, Health.Counted(9))
        assertEquals(listOf(10_000, 0, 2), listOf("playedMs", "stalls", "dropped").map { next.int(it) })
        assertTrue("netBps" !in next && "driftMs" !in next && "error" !in next)
    }
    @Test fun seekIsNotAStall() {
        val h = Health(0.0)
        h.state(playing = true, waiting = false, 0.0)
        h.seek(1000.0)
        h.state(playing = false, waiting = true, 1000.0)
        h.state(playing = true, waiting = false, 3000.0)
        val o = h.take(4000.0)
        assertEquals(listOf(1, 0, 0, 2000), listOf("seeks", "stalls", "stallMs", "playedMs").map { o.int(it) })
    }
}
