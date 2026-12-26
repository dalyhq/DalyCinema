package rest.daly.cinema.core

import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import rest.daly.cinema.core.Playback.Offer
import rest.daly.cinema.core.Playback.Tile

class PlaybackTest {
    private fun marker(type: MarkerType, from: Int, to: Int, confidence: Double = 0.95, verified: Boolean = false) = Marker("$type-$from", type, from * 1000, to * 1000, confidence, verified)
    private val saito = listOf(marker(MarkerType.recap, 0, 52), marker(MarkerType.opening, 58, 148), marker(MarkerType.ending, 1310, 1400, 0.7), marker(MarkerType.preview, 1400, 1450))
    private val dur = 1_450_000
    private fun offer(ms: Int, markers: List<Marker> = saito, skip: SkipSettings = SkipSettings(), hasNext: Boolean = true) = Playback.offer(ms, markers, skip, dur, hasNext)

    @Test fun offersSkipThenNext() {
        assertEquals(Offer.Skip(saito[1]), offer(60_000))
        assertEquals(Offer.None, offer(55_000))
        assertEquals(Offer.Next(1_310_000), offer(1_311_000))
        assertEquals(Offer.None, offer(1_420_000, hasNext = false))
    }
    @Test fun autoSkipNeedsConfidence() {
        val auto = SkipSettings(opening = SkipMode.auto)
        assertEquals(Offer.AutoSkip(saito[1]), offer(60_000, skip = auto))
        val weak = marker(MarkerType.opening, 58, 148, 0.6)
        val checked = weak.copy(verified = true)
        assertEquals(Offer.Skip(weak), offer(60_000, listOf(weak), auto))
        assertEquals(Offer.AutoSkip(checked), offer(60_000, listOf(checked), auto))
        assertEquals(Offer.None, offer(60_000, skip = SkipSettings(opening = SkipMode.never)))
    }
    @Test fun sceneAfterCreditsIsNotLost() {
        val ending = marker(MarkerType.ending, 1200, 1290)
        assertNull(Playback.tailStart(listOf(ending), dur))
        assertEquals(Offer.Skip(ending), offer(1_210_000, listOf(ending)))
        assertEquals(1_435_000, Playback.tailStart(emptyList(), dur))
    }
    @Test fun storyboardTiles() {
        val s = Storyboard("/s/{n}.jpg", 320, 180, 10, 10, 10_000, 145)
        assertEquals(listOf(Tile(0, 2, 1), Tile(1, 3, 2), Tile(1, 4, 4)), listOf(125_000, 1_234_000, 99_999_999).map { Playback.tile(s, it) })
        assertNull(Playback.tile(Storyboard("", 0, 0, 0, 0, 0, 0), 5))
    }
    @Test fun audioByNameThenOrder() {
        val t = listOf("a", "b").map { AudioTrack(id = it, langName = "Русский", dubType = DubType.multi, codec = "aac", channels = 2) }
        assertEquals(listOf(0, 1, null), listOf(listOf("b", "a"), listOf("Rus", "Jap"), listOf("Rus")).map { Playback.audioIndex("b", t, it) })
    }
    @Test fun masterRewrite() {
        val m = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"id1\",URI=\"audio/id1.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"a\"\nvideo.m3u8\n"
        val out = MasterPlaylist.rewrite(m, "http://h:1/api/play/k/master.m3u8".toHttpUrl(), mapOf("id1" to "Jaskier \"5.1\""))
        assertTrue("NAME=\"Jaskier '5.1'\",URI=\"http://h:1/api/play/k/audio/id1.m3u8\"" in out)
        assertTrue("\nhttp://h:1/api/play/k/video.m3u8\n" in out)
    }
}
