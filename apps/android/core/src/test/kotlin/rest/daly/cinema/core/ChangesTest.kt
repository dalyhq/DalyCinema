package rest.daly.cinema.core

import com.sun.net.httpserver.HttpServer
import java.net.InetSocketAddress
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonObject
import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Одни настройки на всех устройствах */
class ChangesTest {
    private val all = read<UserSettings>("""{"audioLangs":["ru","en"],"audioStudios":["a"],"subtitleLang":"ru","skip":{"recap":"ask","opening":"ask","ending":"never","credits":"ask"},"autoplayNext":true,
        "player":{"skipBackMs":10000,"rememberSpeed":true,"speed":1.25},"upscale":{"mode":"fine","clean":true},"together":{"stickers":false}}""")

    @Test fun reads() {
        assertEquals(UpscaleSettings(Enhance.fine, true), all.upscale)
        assertEquals(TogetherSettings(stickers = false), all.together)
        assertEquals(1.25f, all.startSpeed)
        // Не просили помнить — начинаем с обычной
        assertEquals(1f, all.copy(player = PlayerSettings(false, 1.25)).startSpeed)
        val old = read<UserSettings>("""{"skip":{}}""")
        assertNull(old.upscale); assertNull(old.together); assertEquals(1f, old.startSpeed)
        assertEquals(Enhance.off, read<UserSettings>("""{"upscale":{"mode":"ультра","clean":false}}""").upscale?.mode)
    }
    @Test fun mergesLikeServer() {
        val s = all.with(body("upscale" to mapOf("mode" to "max"), "skip" to mapOf("opening" to "auto"), "audioStudios" to listOf("b"), "subtitleLang" to null))
        assertEquals(UpscaleSettings(Enhance.max, true), s.upscale)
        assertEquals(SkipSettings(opening = SkipMode.auto, ending = SkipMode.never), s.skip)
        assertEquals(listOf("b"), s.audioStudios)
        assertNull(s.subtitleLang)
        assertEquals(all.copy(upscale = s.upscale, skip = s.skip, audioStudios = s.audioStudios, subtitleLang = null), s)
        assertEquals(UpscaleSettings(Enhance.auto), UserSettings().with(body("upscale" to mapOf("mode" to "auto"))).upscale)
    }
    /** Старый сервер о приватной сессии молчит: выключенной она бы только казалась */
    @Test fun privateSession() {
        assertNull(all.privateSession)
        val off = read<UserSettings>("""{"privateSession":false}""")
        val on = off.with(body("privateSession" to true))
        assertTrue(off.privateSession == false && on.privateSession == true)
        val own = OwnSettings(off)
        own.hear(on)
        assertEquals(true, own.now.privateSession)
    }
    /** Дошло до сервера, и он ответил всеми настройками */
    private fun OwnSettings.sent(server: UserSettings): Pair<UserSettings, Boolean> { val s = server.with(next()!!); return s to done(s) }

    @Test fun choiceShowsAtOnceAndRefusalReturnsIt() {
        val own = OwnSettings(all)
        own.change(body("autoplayNext" to false))
        assertFalse(own.now.autoplayNext)
        own.next()
        assertFalse(own.done(null))
        assertTrue(own.now.autoplayNext)
        assertNull(own.next())
    }
    @Test fun ownChoiceIsNewerThanNews() {
        val own = OwnSettings(all)
        own.change(body("upscale" to mapOf("mode" to "max"))); own.next()
        own.change(body("upscale" to mapOf("clean" to false)))
        // Пока в пути наше, чужое не применяем
        own.hear(all.copy(autoplayNext = false))
        assertTrue(own.now.autoplayNext)
        assertEquals(UpscaleSettings(Enhance.max, false), own.now.upscale)
        val (one, early) = own.sent(all)
        assertFalse(early)
        assertEquals(UpscaleSettings(Enhance.max, false), own.now.upscale)
        // Всё дошло, а с другого устройства меняли ещё — пора перечитать
        val (two, missed) = own.sent(one)
        assertTrue(missed)
        own.hear(two.copy(autoplayNext = false))
        assertFalse(own.now.autoplayNext)
    }
    @Test fun ownEchoAsksNothing() {
        val own = OwnSettings(all)
        val b = body("autoplayNext" to false)
        own.change(b); own.next(); own.hear(all.with(b))
        assertFalse(own.done(all.with(b)))
    }
    @Test fun withoutNetworkChoiceWaits() {
        val own = OwnSettings(all)
        own.change(body("upscale" to mapOf("mode" to "max", "clean" to false))); own.next(); own.lost()
        own.change(body("autoplayNext" to false)); own.next(); own.lost()
        own.change(body("upscale" to mapOf("mode" to "light"))); own.next(); own.lost()
        assertEquals(UpscaleSettings(Enhance.light, false), own.now.upscale)
        // Тем временем на другом устройстве поменяли и то же поле, и чужое: чужое видно, наше остаётся
        val there = all.with(body("upscale" to mapOf("mode" to "auto"), "noSpoilers" to true))
        own.hear(there)
        assertEquals(Enhance.light, own.now.upscale?.mode)
        assertEquals(true, own.now.noSpoilers)
        // Связь вернулась: у каждого поля уходит только последнее значение, по порядку
        val sent = mutableListOf<JsonObject>()
        var server = there
        while (true) { val b = own.next() ?: break; sent += b; server = server.with(b); own.done(server) }
        assertEquals(listOf(body("upscale" to mapOf("clean" to false)), body("autoplayNext" to false), body("upscale" to mapOf("mode" to "light"))), sent)
        assertEquals(server, own.now)
        assertEquals(UpscaleSettings(Enhance.light, false), server.upscale)
    }
    @Test fun changeOnTheWayIsNotRewritten() {
        val own = OwnSettings(all)
        val first = body("autoplayNext" to false)
        own.change(first)
        assertEquals(first, own.next())
        // Передумали, пока прежнее в пути, а оно не дошло
        own.change(body("autoplayNext" to true))
        own.lost()
        assertTrue(own.now.autoplayNext)
        assertEquals(first, own.next()); own.done(all.with(first))
        assertEquals(body("autoplayNext" to true), own.next()); own.done(all)
        assertNull(own.next())
    }
    @Test fun refusalAfterWaitingTakesOnlyItsOwn() {
        val own = OwnSettings(all)
        own.change(body("player" to mapOf("speed" to 40))); own.next(); own.lost()
        own.change(body("autoplayNext" to false))
        own.next(); own.done(null)
        assertEquals(1.25, own.now.player?.speed)
        assertFalse(own.now.autoplayNext)
    }
    @Test fun whoDidNotAnswer() {
        assertTrue(ApiError.Offline("").isUnreached)
        assertTrue(ApiError.Server(502, "", "").isUnreached)
        for (e in listOf(ApiError.Server(400, "", ""), ApiError.Server(500, "", ""), ApiError.Unauthorized(), ApiError.BadResponse())) assertFalse(e.isUnreached)
    }
    @Test fun oldServerForgetsNothing() {
        val own = OwnSettings(UserSettings())
        own.change(body("upscale" to mapOf("mode" to "fine"))); own.next()
        // Незнакомое поле старый сервер в ответе не вернёт: до перезапуска помним сами
        own.done(UserSettings(autoplayNext = true))
        assertTrue(own.now.autoplayNext)
        assertEquals(Enhance.fine, own.now.upscale?.mode)
    }
    @Test fun titleRuleOutlivesCommonOne() {
        val was = SkipSettings(); val now = SkipSettings(opening = SkipMode.auto, ending = SkipMode.auto)
        // В этом сериале эндинг просили не предлагать
        val here = SkipSettings(ending = SkipMode.never)
        assertEquals(SkipSettings(opening = SkipMode.auto, ending = SkipMode.never), here.follow(was, now))
    }
    @Test fun limitsBelongToFrameSize() {
        val l = UpscaleLimits.parse(null)
        val hd = 1920 to 1080
        l[hd, 0] = Grade.max
        val kept = UpscaleLimits.parse(l.text)
        assertEquals(Grade.max, kept[hd, 1000])
        assertNull(kept[1280 to 720, 1000])
        // Через три дня пробуем заново
        assertNull(kept[hd, 3 * 86_400_000L])
        kept.clear()
        assertNull(kept[hd, 1000])
        assertNull(UpscaleLimits.parse("мусор")[hd, 0])
    }
    @Test fun news() {
        assertEquals(Change.Settings(all), read<Change>("""{"type":"settings","settings":${Wire.json.encodeToString(all)}}"""))
        assertEquals(Change.Title("t"), read<Change>("""{"type":"title","titleId":"t"}"""))
        assertEquals(Change.Access("blocked", "закрыто"), read<Change>("""{"type":"access","code":"blocked","message":"закрыто"}"""))
        assertEquals(Change.Unknown, read<Change>("""{"type":"weather","sun":true}"""))
    }
    @Test fun pauses() {
        assertEquals(listOf(2000L, 4000L, 8000L), (0..2).map { ChangeLink.delayMs(it, 0.5) })
        assertEquals(ChangeLink.LONGEST, ChangeLink.delayMs(60, 0.5))
    }
    @Test fun oldServerIsAskedOnce() = runBlocking {
        val asked = AtomicInteger()
        val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
        server.createContext("/") { x -> asked.incrementAndGet(); x.sendResponseHeaders(404, -1); x.close() }
        server.start()
        try {
            val link = ChangeLink(Api("http://127.0.0.1:${server.address.port}/".toHttpUrl(), "t"))
            // Приложение открывали трижды: перечитать просим каждый раз, а стучимся один
            repeat(3) { assertEquals(Change.Back, link.news().first()); withTimeoutOrNull(300) { link.news().collect {} } }
            assertEquals(1, asked.get())
        } finally { server.stop(0) }
    }
}
