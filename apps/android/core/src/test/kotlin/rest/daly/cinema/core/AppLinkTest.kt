package rest.daly.cinema.core

import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AppLinkTest {
    @Test fun places() {
        assertEquals(AppLink.Title("a-1"), AppLink.parse("dalycinema://title/a-1"))
        assertEquals(AppLink.Play("a"), AppLink.parse("dalycinema://play/a"))
        assertEquals(AppLink.Play("a", "e_2", 754_000), AppLink.parse("DalyCinema://play/a?episode=e_2&t=754&server=https%3A%2F%2Fcinema.example"))
        assertEquals(AppLink.Play("a", at = 0), AppLink.parse("dalycinema://play/a?t=0"))
        for (s in listOf("dalycinema://title/a/b", "dalycinema://title/..%2Fme", "dalycinema://title", "dalycinema://play/a?episode=..%2Fx", "https://title/a", "dalycinema://watch/a?room=b")) assertNull(s, AppLink.parse(s))
        for (t in listOf("-5", "1.5", "x", "", "99999999999999999999")) assertEquals(t, AppLink.Play("a"), AppLink.parse("dalycinema://play/a?t=$t"))
    }
    @Test fun server() {
        val base = "https://cinema.example".toHttpUrl()
        for (s in listOf("", "?server=https%3A%2F%2Fcinema.example", "?server=https://CINEMA.example/", "?server=http%3A%2F%2Fcinema.example:80")) assertEquals(s, false, AppLink.elsewhere("dalycinema://title/a$s", base))
        for (s in listOf("?server=https%3A%2F%2Fother.example", "?server=https%3A%2F%2Fcinema.example%3A8500", "?server=", "?server=cinema.example")) assertEquals(s, true, AppLink.elsewhere("dalycinema://title/a$s", base))
    }
}
