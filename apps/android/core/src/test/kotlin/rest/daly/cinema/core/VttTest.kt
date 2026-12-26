package rest.daly.cinema.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class VttTest {
    @Test fun parsesCuesSettingsAndMarkup() {
        val cues = VTT.parse(listOf("\uFEFFWEBVTT", "", "STYLE", "::cue { color: red }", "", "NOTE просто заметка", "", "1", "00:01.500 --> 00:03.000",
            "Мио <i>помнит</i> всех &amp; <b.loud>всё</b>", "", "01:00:00.000 --> 01:00:02.250 line:5% align:center", "Песня", "в две строки", "", "мусор --> 00:10.000", "нет времени").joinToString("\r\n"))
        assertEquals(2, cues.size)
        assertEquals(listOf(1500, 3000, false), cues[0].run { listOf(startMs, endMs, top) })
        assertEquals("Мио помнит всех & всё", cues[0].text)
        assertEquals("помнит", cues[0].runs.first { it.italic }.text)
        assertEquals("всё", cues[0].runs.first { it.bold }.text)
        assertEquals(Cue(3_600_000, 3_602_250, listOf(Cue.Run("Песня\nв две строки")), top = true), cues[1])
    }
    @Test fun activeCuesOverlap() {
        val c = listOf(Cue(0, 5000, emptyList()), Cue(1000, 2000, emptyList()), Cue(6000, 7000, emptyList()))
        assertEquals(listOf(2, 1, 0), listOf(1500, 2000, 5500).map { VTT.active(c, it).size })
        assertTrue(VTT.active(emptyList(), 0).isEmpty())
    }
    @Test fun partsOverlapWithoutRepeats() {
        fun cue(from: Int, text: String) = Cue(from, from + 1000, listOf(Cue.Run(text)))
        val a = listOf(cue(0, "раз"), cue(9000, "два"))
        val b = listOf(cue(9000, "два"), cue(9000, "вывеска"), cue(12_000, "три"))
        assertEquals(listOf("раз", "два", "вывеска", "три"), VTT.merge(b, a).map { it.text })
        assertEquals(4, VTT.merge(a, b).size)
    }
    @Test fun skipsEmptyAndBackwards() {
        assertTrue(VTT.parse("WEBVTT\n\n00:05.000 --> 00:04.000\nназад\n\n00:06.000 --> 00:07.000\n<i></i>\n").isEmpty())
    }
    @Test fun timeAndPlace() {
        assertEquals(listOf(62_345, 3_723_000, null, null, null), listOf("01:02,345", " 1:02:03 ", "5", "а:01", "0:NaN").map(VTT::time))
        fun top(line: String) = VTT.parse("0:01.000 --> 0:02.000 line:$line\nа")[0].top
        assertEquals(listOf(true, false, true, false, false), listOf("10%,start", "90%", "0", "-1", "").map(::top))
    }
}
