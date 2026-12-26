package rest.daly.cinema.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdatesTest {
    private fun file(version: String, build: String = "202612260900", platform: String = "android", minOs: String? = "8.0", name: String = "DalyCinema-$version-$build.apk") = AppFile(platform, version, build, 10, name, minOs)

    @Test fun versionsAreNumbers() {
        assertEquals(1, Updates.compare("1.10", "1.9"))
        assertEquals(0, Updates.compare("1.1", "1.1.0"))
        assertEquals(-1, Updates.compare("1.1", "1.1.1"))
        assertEquals(1, Updates.compare("2", "1.99.99"))
        assertNull(Updates.compare("1.x", "1.0"))
        assertNull(Updates.compare("", "1.0"))
    }

    @Test fun picksNewest() {
        fun pick(vararg all: AppFile, version: String = "1.1", build: String = "202612010000", system: String? = "14") = Updates.pick(all.toList(), "android", version, build, system)?.let { "${it.version}-${it.build}" }
        assertEquals("1.10-1", pick(file("1.9", "9"), file("1.10", "1"), file("1.2", "5")))
        // Версия та же — решает сборка, и как число, а не как строка
        assertEquals("1.1-202612260900", pick(file("1.1")))
        assertEquals("1.1.0-10", pick(file("1.1.0", "10"), file("1.1", "9"), build = "8"))
        assertNull(pick(file("1.1"), build = "202612260900"))
        assertNull(pick(file("1.0", "999999999999")))
        // Чужая платформа, слишком новая система, кривые поля
        assertNull(pick(file("2.0", platform = "quest"), file("2.0", platform = "windows")))
        assertNull(pick(file("2.0", minOs = "15")))
        assertEquals("2.0-1", pick(file("2.0", "1", minOs = "69"), system = null))
        assertNull(pick(file("2.0", name = "../x.apk"), file("2.0", name = "a/b.apk"), file("2.0", "сборка"), file("1.1", "новая")))
    }

    @Test fun asksEverySixHours() {
        val hour = 3_600_000L
        val now = 1_000 * hour
        assertTrue(Updates.due(0, now))
        assertFalse(Updates.due(now - 5 * hour, now))
        assertTrue(Updates.due(now - 6 * hour, now))
        assertTrue(Updates.due(now + hour, now))
    }

    @Test fun storeUpdatesItself() {
        assertTrue(Updates.fromStore("com.android.vending"))
        assertTrue(Updates.fromStore("com.oculus.ocms"))
        assertFalse(Updates.fromStore("com.google.android.packageinstaller"))
        assertFalse(Updates.fromStore(null))
    }

    @Test fun checksFile() {
        val a = file("1.2").copy(sha256 = "AB12")
        val mine = AppBuild("app", 5, setOf("k1"))
        fun fault(a: AppFile = file("1.2"), size: Long = 10, sha: String = "ab12", got: AppBuild? = AppBuild("app", 6, setOf("k1")), mine_: AppBuild = mine) = Updates.fault(a, size, sha, got, mine_)
        assertNull(fault(a))
        // Старый сервер суммы не присылает
        assertNull(fault(sha = "другая"))
        // Ключ сменили по правилам: прежний в истории подписи
        assertNull(fault(got = AppBuild("app", 6, setOf("k1", "k2"))))
        assertEquals(Updates.Fault.size, fault(size = 9))
        assertEquals(Updates.Fault.sum, fault(a, sha = "cd"))
        assertEquals(Updates.Fault.notApp, fault(got = null))
        assertEquals(Updates.Fault.otherApp, fault(got = AppBuild("other", 6, setOf("k1"))))
        assertEquals(Updates.Fault.notNewer, fault(got = AppBuild("app", 5, setOf("k1"))))
        assertEquals(Updates.Fault.otherKey, fault(got = AppBuild("app", 6, setOf("k2"))))
        assertEquals(Updates.Fault.otherKey, fault(mine_ = mine.copy(signers = emptySet())))
    }

    /** Новое поле и сломанная запись не мешают остальным, старый сервер новых полей не шлёт */
    @Test fun readsAnswer() {
        val l = Wire.json.decodeFromString<AppList>("""{"apps":[{"platform":"ios"},{"platform":"android","version":"1.10","build":"202612260900","sizeBytes":5,"file":"a.apk","publishedAt":"2026-12-26T09:00:00Z","minOs":"8.0","new":1}],"appStore":null}""")
        assertEquals(listOf("a.apk"), l.apps.map { it.file })
        assertNull(l.apps[0].sha256)
    }
}
