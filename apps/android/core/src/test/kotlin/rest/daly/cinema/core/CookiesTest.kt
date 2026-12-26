package rest.daly.cinema.core

import java.time.Instant
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Те же случаи, что в apps/web/tests/cookies.test.ts: сайт и приложение обязаны понимать выгрузку одинаково */
class CookiesTest {
    private val now = Instant.parse("2026-12-23T00:00:00Z")
    private val later = Instant.parse("2027-06-01T00:00:00Z")
    private val soon = later.epochSecond
    private fun take(text: String, vararg hosts: String = arrayOf("films.example")) = Cookies.take(Cookies.read(text), hosts.toList(), now)
    private fun line(text: String, vararg hosts: String = arrayOf("films.example")): String = try { take(text, *hosts).line } catch (e: CookieError) { e.problem.name }
    private fun at(domain: String, name: String = "sid", value: String = "1", expires: Long = soon) = "$domain\tTRUE\t/\tTRUE\t$expires\t$name\t$value"

    private val file = listOf(
        "# Netscape HTTP Cookie File", "# http://curl.haxx.se/rfc/cookie_spec.html", "",
        ".films.example\tTRUE\t/\tTRUE\t$soon\tsid\tabc=1",
        "#HttpOnly_.films.example\tTRUE\t/forum/\tTRUE\t$soon\tsession\t0-42-x",
        ".films.example\tTRUE\t/\tFALSE\t0\tlang\tru",
        ".bank.example\tTRUE\t/\tTRUE\t$soon\tmoney\tsecret",
    ).joinToString("\n")

    @Test fun cookiesTxt() {
        assertEquals(CookieTaken("sid=abc=1; session=0-42-x; lang=ru", listOf("sid", "session", "lang"), "films.example", later, 0), take(file))
        assertEquals("sid=abc=1; session=0-42-x; lang=ru", line("\uFEFF" + file.replace("\n", "\r\n")))
        assertEquals("sid=abc=1; session=0-42-x; lang=ru", line(file.replace("\t", "   ")))
    }
    @Test fun json() {
        assertEquals("sid=a", line("""[{"domain":".films.example","name":"sid","value":"a","path":"/","expirationDate":$soon.5,"httpOnly":true},{"domain":"bank.example","name":"x","value":"y"}]"""))
        assertEquals("sid=b", line("""[{"Host raw":"https://.films.example/","Name raw":"sid","Path raw":"/","Content raw":"b","Expires raw":"$soon"}]"""))
        assertEquals("sid=c", line("""{"cookies":[{"name":"sid","value":"c","domain":"www.films.example","path":"/","expires":-1}],"origins":[]}"""))
        assertEquals("sid=d; lang=ru", line("""{"sid":"d","lang":"ru"}"""))
    }
    @Test fun tables() {
        assertEquals("sid=a; lang=ru", line("sid\ta\t.films.example\t/\t2027-06-01T00:00:00.000Z\t4\t✓\nlang\tru\tfilms.example\t/\tSession\t6"))
        assertEquals("sid=a,b", line("Domain,Name,Value,Expires\nfilms.example,sid,\"a,b\",2027-06-01"))
        assertEquals("sid=a\"b", line("name;value;domain\nsid;\"a\"\"b\";films.example"))
        assertEquals("alien", line("Name\tValue\tDomain\nsid\ta\tother.example"))
    }
    @Test fun headers() {
        assertEquals("sid=a; lang=ru", line("Cookie: sid=a; lang=ru"))
        assertEquals("sid=a=b; lang=ru", line("sid=a=b;lang=ru;"))
        assertEquals("sid=a", line("Set-Cookie: sid=a; Domain=.films.example; Path=/; HttpOnly\nset-cookie: old=1; Domain=films.example; Expires=Thu, 01 Jan 2026 00:00:00 GMT"))
        assertEquals("stale", line("Set-Cookie: old=1; Domain=films.example; Expires=Thu, 01-Jan-2026 00:00:00 GMT"))
    }
    @Test fun onlyThisSite() {
        for (d in listOf("evilfilms.example", "films.example.evil.example", "example", "a.films.example")) assertEquals("alien", line(at(d)))
        assertEquals("sid=1", line(at(".films.example"), "www.films.example"))
        assertEquals("sid=1", line(at("a.films.example"), "*.films.example"))
        assertEquals("sid=1", line(at("localhost"), "localhost:8080"))
        val both = listOf(at("films.example", "sid", "a"), at("films.example", "b"), at("mirror.example", "sid", "z")).joinToString("\n")
        assertEquals("sid=a; b=1", line(both, "mirror.example", "films.example"))
    }
    @Test fun terms() {
        assertEquals("stale", line(at("films.example", expires = 1000)))
        val t = take(at("films.example", "old", expires = 1000) + "\n" + at("films.example"))
        assertTrue(t.names == listOf("sid") && t.expired == 1)
        assertEquals("sid=near", line(at("www.films.example", "sid", "near") + "\n" + at(".films.example", "sid", "far")))
    }
    @Test fun notCookies() {
        for (x in listOf("", "просто текст", "[]", """{"a":1}""", "<html></html>")) assertEquals("none", line(x))
        assertEquals("none", line("""[{"name":"a\r\nX: 1","value":"1"},{"name":"b","value":"1\r\nX: 1"}]"""))
    }
}

class PluginTest {
    /** Блок из будущего и блок с ошибкой пропускаются, остальная страница видна */
    @Test fun unknownBlocksAreSkipped() {
        val p = read<PluginPage>("""{"title":"Т","blocks":[{"kind":"heading","text":"А"},{"kind":"hologram","x":1},{"kind":"image"},{"kind":"pager","path":"","page":2,"pages":3,"q":""},{"kind":"table","columns":["а"],"rows":[["1"],["2"]]}],"refreshMs":5000}""")
        assertEquals(listOf(PluginBlock.Heading("А"), PluginBlock.Unknown, PluginBlock.Unknown, PluginBlock.Pager("", 2, 3, ""), PluginBlock.Table(listOf("а"), listOf(listOf("1"), listOf("2")))), p.blocks)
        assertEquals(5000, p.refreshMs)
    }
    @Test fun formsSendOnlyWhatChanged() {
        val f = read<List<PluginSetting>>("""[{"key":"n","label":"","kind":"number","min":1,"max":5},{"key":"pin","label":"","kind":"secret","required":true},{"key":"on","label":"","kind":"switch","default":true},{"key":"x","label":"","kind":"text","when":{"key":"on","is":false}}]""")
        var form = PluginForm(f, mapOf("n" to PluginValue.Number(2.0)))
        assertTrue(form.changes.isEmpty() && form.shown.map { it.key } == listOf("n", "pin", "on"))
        assertTrue(form.issue(f[1]) != null && form.issue(f[1], kept = listOf("pin")) == null)
        form = form.put("n", PluginValue.Text("2,5")).put("on", PluginValue.Flag(false))
        assertEquals("""{"n":2.5,"on":false}""", form.changes.toString())
        assertTrue(form.shown.size == 4 && form.issue(f[0]) == null && form.all.size == 4)
        assertEquals("Не больше 5", form.put("n", PluginValue.Text("7")).issue(f[0]))
    }
    @Test fun values() {
        val v = read<Map<String, PluginValue>>("""{"a":"12","b":12,"c":true,"d":["x","y"]}""")
        assertEquals(listOf(PluginValue.Text("12"), PluginValue.Number(12.0), PluginValue.Flag(true), PluginValue.Many(listOf("x", "y"))), v.values.toList())
        assertEquals("""{"a":"12","b":12,"c":true,"d":["x","y"]}""", Wire.json.encodeToString(v))
    }

    private fun mine(extra: String = "", state: String = "none", ends: String = "null", shared: Boolean = false, settings: String = "[]"): MyPlugin =
        read("""{"id":"1","name":"","hosts":[],"settings":$settings,"values":{},"hasSecrets":[],"account":{"state":"$state","endsAt":$ends},"shared":$shared,"watching":null,"ownAgent":false,"hasAgent":false$extra}""")
    @Test fun moods() {
        fun mood(state: String, ends: String = "null", shared: Boolean = false) = mine(state = state, ends = ends, shared = shared).mood(Instant.parse("2026-12-23T00:00:00Z"))
        assertEquals(listOf(MyPlugin.Mood.none, MyPlugin.Mood.shared, MyPlugin.Mood.login), listOf(mood("none"), mood("none", shared = true), mood("login")))
        assertEquals(listOf(MyPlugin.Mood.connected, MyPlugin.Mood.soon), listOf(mood("connected"), mood("connected", "\"2026-12-25T00:00:00Z\"")))
    }
    /** Сервер постарше о своих плагинах не знает: такой плагин общий и включён */
    @Test fun ownPlugins() {
        val old = mine()
        assertTrue(old.update == null && mine(""","own":true,"version":"1.0.0","update":"1.1.0"""").update == "1.1.0")
        assertTrue(old.own != true && old.enabled != false && old.mood() == MyPlugin.Mood.none && !old.asks)
        val field = """[{"key":"password","label":"Пароль","kind":"secret"}]"""
        assertEquals(MyPlugin.Mood.free, mine(""","own":true,"enabled":true""").mood())
        assertEquals(MyPlugin.Mood.none, mine(""","own":true,"enabled":true,"needsAccount":true""", settings = field).mood())
        assertEquals(MyPlugin.Mood.off, mine(""","own":true,"enabled":false""", state = "connected").mood())
        assertEquals(MyPlugin.Mood.shared, mine(""","own":false,"enabled":true,"needsAccount":true""", shared = true, settings = field).mood())
        assertTrue(mine(state = "connected", settings = field).mood() == MyPlugin.Mood.connected && mine(settings = field).asks)
    }
    @Test fun catalog() {
        val c = read<MyCatalog>("""{"allowed":true,"plugins":[{"key":"a","name":"А","description":"","author":"","version":"1.1.0","url":"","sha256":"","catalog":"","installed":"1.0.0","provides":["indexer","hologram"],"common":false},{"key":"b","name":"Б","description":"","version":"1.0.0"}]}""")
        assertTrue(c.allowed && c.plugins[0].newer && c.plugins[0].can == "раздачи")
        assertTrue(c.plugins[1].let { !it.newer && it.installed == null && it.common != true && it.can.isEmpty() })
    }
    /** Перед установкой спрашиваем всегда, при обновлении — только о новых правах */
    @Test fun offers() {
        val new = read<PluginOffer>("""{"token":"t","name":"А","hosts":["*.a.org","a.org"],"access":["titles"],"newHosts":[]}""")
        assertTrue(new.asks)
        assertEquals("Ходит на\u00A0a.org.\nВидит названия из\u00A0каталога сервера.\nРаботать будет только у\u00A0вас.", new.rights)
        val same = read<PluginOffer>("""{"token":"t","name":"А","hosts":["a.org"],"replaces":"1.0.0","newHosts":[]}""")
        val wide = read<PluginOffer>("""{"token":"t","name":"А","hosts":["a.org","b.org"],"replaces":"1.0.0","newHosts":["b.org"]}""")
        assertTrue(!same.asks && wide.asks && wide.rights == "Теперь будет ходить и\u00A0на\u00A0b.org.")
    }
    @Test fun silentSources() {
        val f = read<List<ReleaseList.Failure>>("""[{"indexer":"А","error":""},{"indexer":"Б","error":"","code":"plugin_account"},{"indexer":"В","error":"","code":"agent_offline"}]""")
        assertEquals(listOf(false, true, false), f.map { it.mine })
        assertNull(f[0].code)
    }
}
