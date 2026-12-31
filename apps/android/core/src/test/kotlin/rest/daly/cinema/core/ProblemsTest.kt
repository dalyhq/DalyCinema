package rest.daly.cinema.core

import org.junit.Test
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue

class ProblemsTest {
    @Test fun `в шагах нет слов поиска, а повтор не копится`() {
        Steps.screen("home")
        repeat(3) { Steps.api("GET", "/api/search?q=вымысел", 500) }
        Steps.screen("problem")
        val last = Steps.all.takeLast(3).map { it.what }
        assertEquals(listOf("home", "GET /api/search 500", "problem"), last)
        assertEquals("home", Steps.place)
        repeat(50) { Steps.screen("s$it") }
        assertEquals(30, Steps.all.size)
    }
    @Test fun `экран называется как у сайта`() = assertEquals("plugin-catalog", Steps.word("PluginCatalog"))
    @Test fun `у сбоя место — его причина`() {
        val c = Crash.of(RuntimeException("обёртка", IllegalStateException("причина")), "1.0.0", "Android 16")
        assertEquals("java.lang.IllegalStateException", c.kind)
        assertEquals("причина", c.message)
        assertTrue(c.frames.first().module.contains("ProblemsTest"))
    }
}
