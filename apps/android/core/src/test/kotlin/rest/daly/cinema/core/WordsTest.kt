package rest.daly.cinema.core

import java.io.File
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Test

class WordsTest {
    private val home = File("../../../locales")
    private val source = object : Lang.Source {
        override val all = home.listFiles { f -> File(f, "apps.json").exists() }!!.map { it.name } 
        override fun read(code: String) = File(home, "$code/apps.json").readText()
    }
    @After fun back() = Lang.use("ru", source)

    @Test fun phrasesAreFilledAndTranslated() {
        assertEquals("Аккаунт: Мира", L("Аккаунт: %@", "Мира"))
        Lang.use("en", source)
        assertEquals("Settings", L("Настройки"))
        assertEquals("нет такой 5 %", L("нет такой %@ %%", 5))
        assertEquals("б а", fill("%2$@ %1$@", arrayOf("а", "б")))
    }
    @Test fun numbersChooseTheirForm() {
        assertEquals(listOf("1\u00A0серия", "3\u00A0серии", "12\u00A0серий", "21\u00A0серия"), listOf(1, 3, 12, 21).map { count(it, "серия", "серии", "серий") })
        Lang.use("en", source)
        assertEquals("1\u00A0episode, 3\u00A0episodes", "${count(1, "серия", "серии", "серий")}, ${count(3, "серия", "серии", "серий")}")
    }
    @Test fun languageFollowsTheLibraryThePersonKnows() {
        val all = listOf("ru", "en", "uk")
        assertEquals("ru", Lang.pick(all, null, "ru", listOf("en-US", "ru-RU")))
        assertEquals("en", Lang.pick(all, null, "ru", listOf("en-US", "de")))
        assertEquals("uk", Lang.pick(all, "uk", "ru", listOf("en")))
        assertEquals("en", Lang.pick(all, null, null, listOf("ja")))
    }
}
