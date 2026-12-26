package rest.daly.cinema.core

import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HallTest {
    private fun near(a: Double, b: Double, by: Double = 0.01) = assertTrue("$a ≠ $b", abs(a - b) <= by)
    private val sitting = HallSeat(HallPoint(0.0, 1.2, 0.0), 0.0)
    private val wide = 16.0 / 9

    @Test fun `форма кадра — по словам сервера и размеру`() {
        fun f(s: String?, h: Boolean?, p: Int?, w: Int, y: Int) = HallForm.of(s, h, p, w, y)
        assertEquals(HallForm(), f(null, null, null, 1920, 804))
        assertEquals(HallForm(eyes = HallEyes.beside, half = true), f("sbs", true, null, 1920, 1080))
        assertEquals("имя не сказало, но два полных кадра шире", HallForm(eyes = HallEyes.beside), f("sbs", null, null, 3840, 1080))
        assertEquals(HallForm(eyes = HallEyes.beside, half = true), f("sbs", null, null, 1920, 1080))
        assertEquals(HallForm(eyes = HallEyes.above), f("ou", null, null, 1920, 2160))
        assertEquals("сервер молчит, размер выдаёт", HallForm(eyes = HallEyes.beside), f(null, null, null, 3840, 1080))
        assertEquals(HallForm(eyes = HallEyes.above), f(null, null, null, 1920, 2160))
        assertEquals("широкое кино — не 3D", HallForm(), f(null, null, null, 3840, 1392))
        assertEquals("кадр 2:1 бывает и у фильма", HallForm(), f(null, null, null, 3840, 1920))
        assertEquals(HallForm(HallShape.dome, HallEyes.beside), f(null, null, 180, 5760, 2880))
        assertEquals(HallForm(HallShape.dome), f(null, null, 180, 2880, 2880))
        assertEquals(HallForm(HallShape.sphere), f(null, null, 360, 3840, 1920))
        assertEquals(HallForm(HallShape.sphere, HallEyes.above), f(null, null, 360, 3840, 3840))
        assertEquals("размер неизвестен", HallForm(), f(null, null, null, 0, 0))
    }

    @Test fun `стороны кадра — те, что видит глаз`() {
        near(HallForm(eyes = HallEyes.beside).aspect(3840, 1080), wide)
        near(HallForm(eyes = HallEyes.beside, half = true).aspect(1920, 1080), wide)
        near(HallForm(eyes = HallEyes.above).aspect(1920, 2160), wide)
        near(HallForm(eyes = HallEyes.above, half = true).aspect(1920, 800), 2.4)
        near(HallForm().aspect(0, 0), wide)
    }

    @Test fun `частота экрана кратна кадрам`() {
        for ((fps, hz) in listOf(23.976 to 72, 24.0 to 72, 25.0 to 100, 29.97 to 90, 50.0 to 100, 59.94 to 120, 0.0 to 72)) assertEquals("$fps", hz, HallRate.order(fps).first())
        assertEquals("вторая ровная — раньше неровных", listOf(72, 120), HallRate.order(24.0).take(2))
        assertEquals("ровной нет — самая высокая", 120, HallRate.order(25.0)[1])
        assertEquals(5, HallRate.order(24.0).toSet().size)
    }

    @Test fun `всё стоит вокруг головы`() {
        val ahead = sitting.spot(HallAim(0.0, 0.0, 3.0))
        near(ahead.at.z, 3.0); near(ahead.at.x, 0.0); near(ahead.at.y, 1.2)
        val right = sitting.spot(HallAim(90.0, 0.0, 2.0))
        near(right.at.x, 2.0); near(right.at.z, 0.0); near(right.turn, 90.0)
        val over = sitting.spot(HallAim(0.0, 90.0, 2.0))
        near(over.at.y, 3.2); near(over.at.z, 0.0); near(over.tilt, 90.0)
        near(HallSeat(HallPoint(1.0, 1.0, 1.0), 180.0).spot(HallAim(0.0, 0.0, 1.0)).at.z, 0.0)
    }

    @Test fun `вперёд для лежащего — туда, где ноги`() {
        val eye = HallPoint(0.0, 0.5, 0.0)
        near(HallSeat.of(eye, HallPoint(1.0, 0.0, 0.0), HallPoint(0.0, 1.0, 0.0)).turn, 90.0)
        // Лежит ногами к +Z: лицо вверх, макушка к −Z
        near(HallSeat.of(eye, HallPoint(0.0, 1.0, 0.02), HallPoint(0.0, 0.02, -1.0)).turn, 0.0)
        near(abs(HallSeat.of(eye, HallPoint(0.0, 1.0, 0.0), HallPoint(0.0, 0.0, 1.0)).turn), 180.0)
        val s = HallScreen(side = 40.0)
        near(s.ahead(3.0).up, s.up); near(s.ahead(3.0).side, 0.0)
        near(s.ahead(78.0).up, 78.0)
        near(s.copy(up = 80.0).ahead(0.0).up, 2.0)
        assertTrue(s.lying().overhead); assertFalse(s.lying().lying().overhead)
    }

    @Test fun `пульт не лезет в кадр`() {
        for (w in listOf(0.6, 1.5, 3.4, 6.0, 8.6)) for (up in listOf(-20.0, 2.0, 80.0)) {
            val s = HallScreen(width = w, up = up).sane(); val p = s.panel(wide)
            assertTrue("ширина $w", p.up < s.up - s.halfHeight(wide) - 10)
            assertTrue(p.far < s.far)
        }
        assertTrue(HallScreen(width = 1.0).beside().side in 32.0..58.0)
    }

    @Test fun `реплики читаются и на маленьком экране`() {
        near(HallScreen().words(wide, 1.0), 1.0); near(HallScreen().words(wide, 1.5), 1.5)
        assertTrue(HallScreen(width = 1.0, far = 4.0).words(wide, 1.0) > 1.5)
        near(HallScreen(width = 0.6, far = 12.0).words(wide, 1.0), 2.6)
    }

    @Test fun `экран ведут рукой`() {
        val s = HallScreen(); val from = HallHold(0.0, 0.0, 0.5, HallPoint(0.0, 1.0, 0.5))
        val moved = HallGrab.move(s, from, from.copy(turn = 20.0, tilt = 10.0))
        near(moved.side, 20.0); near(moved.up, 12.0); near(moved.far, s.far)
        assertTrue(HallGrab.move(s, from, from.copy(reach = 0.6)).far > s.far)
        assertTrue(HallGrab.move(s, from, from.copy(reach = 0.4)).far < s.far)
        near(HallGrab.move(s, from.copy(turn = 179.0), from.copy(turn = -179.0)).side, 2.0)
        val pair = from to from.copy(at = HallPoint(0.4, 1.0, 0.5))
        near(HallGrab.stretch(s, pair, from to from.copy(at = HallPoint(0.8, 1.0, 0.5))).width, s.width * 2)
        assertEquals("руки вместе — не делим на ноль", s, HallGrab.stretch(s, from to from, pair))
        near(HallGrab.move(s, from, from.copy(reach = 9.0)).far, 12.0)
        val ray = HallGrab.hold(HallPoint(0.0, 1.2, 0.0), HallPoint(0.3, 1.2, 0.4), HallPoint(1.0, 0.0, 0.0))
        near(ray.turn, 90.0); near(ray.reach, 0.5)
    }

    @Test fun `кнопки и жесты`() {
        for (k in listOf(HallKey.A, HallKey.Trigger, HallKey.Pinch, HallKey.ThumbTap)) assertEquals(HallAct.Toggle, HallKeys.act(k, false))
        assertEquals(HallAct.Back10, HallKeys.act(HallKey.Left, false))
        assertEquals(HallAct.Forward10, HallKeys.act(HallKey.SwipeRight, false))
        assertEquals(HallAct.Louder, HallKeys.act(HallKey.Up, false))
        assertEquals("держат экран — стик меняет размер", HallAct.Bigger, HallKeys.act(HallKey.Up, true))
        assertNull(HallKeys.act(HallKey.A, true)); assertNull(HallKeys.act(HallKey.Left, true))
        assertEquals(HallAct.Return, HallKeys.act(HallKey.B, false))
        assertNull("пауза не дребезжит", HallKeys.again(HallAct.Toggle))
    }

    @Test fun `щипок — нажатие, если короткий и на месте`() {
        val p = HallPinch(); val a = HallPoint(0.0, 1.0, 0.4)
        p.down(0, a); assertFalse(p.move(100, a)); assertTrue(p.up())
        p.down(0, a); assertTrue(p.move(400, a)); assertFalse(p.up())
        p.down(0, a); assertTrue(p.move(50, HallPoint(0.1, 1.0, 0.4))); assertFalse(p.up())
        assertFalse("отпустили, не нажимая", p.up())
        p.down(0, a); p.cancel(); assertFalse(p.up())
    }
}
