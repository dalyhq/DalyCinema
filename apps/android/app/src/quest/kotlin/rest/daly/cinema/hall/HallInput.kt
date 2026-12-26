package rest.daly.cinema.hall

import android.os.SystemClock
import com.meta.spatial.core.Entity
import com.meta.spatial.core.Query
import com.meta.spatial.core.SystemBase
import com.meta.spatial.core.Vector3
import com.meta.spatial.runtime.ButtonBits
import com.meta.spatial.toolkit.AvatarBody
import com.meta.spatial.toolkit.Controller
import com.meta.spatial.toolkit.ControllerType
import com.meta.spatial.toolkit.Transform
import rest.daly.cinema.core.HallAct
import rest.daly.cinema.core.HallGrab
import rest.daly.cinema.core.HallHold
import rest.daly.cinema.core.HallKey
import rest.daly.cinema.core.HallKeys
import rest.daly.cinema.core.HallPinch
import rest.daly.cinema.core.HallPoint
import rest.daly.cinema.core.HallScreen

internal fun Vector3.point() = HallPoint(x.toDouble(), y.toDouble(), z.toDouble())

/** Контроллеры и руки, каждый кадр. Что из этого значит какое действие, решает `HallKeys`; целятся в панель — нажатия забирает она */
internal class HallInput(private val hall: Hall, private val eye: () -> HallPoint, private val aimed: () -> Boolean, private val act: (HallAct) -> Unit) : SystemBase() {
    private class Buttons(val tap: Int, val trigger: Int, val squeeze: Int, val back: Int, val left: Int, val right: Int, val up: Int, val down: Int, val click: Int)
    private inner class Hand(val b: Buttons) {
        var was = 0
        val pinch = HallPinch()
        var hold: HallHold? = null
        /** Стик, который держат, и когда повторить */
        var stick: HallKey? = null
        var again = 0L
    }
    private val b = ButtonBits
    private val left = Hand(Buttons(b.ButtonX, b.ButtonTriggerL, b.ButtonSqueezeL, b.ButtonY, b.ButtonThumbLL, b.ButtonThumbLR, b.ButtonThumbLU, b.ButtonThumbLD, b.ButtonThumbLClick))
    private val right = Hand(Buttons(b.ButtonA, b.ButtonTriggerR, b.ButtonSqueezeR, b.ButtonB, b.ButtonThumbRL, b.ButtonThumbRR, b.ButtonThumbRU, b.ButtonThumbRD, b.ButtonThumbRClick))
    /** Откуда экран повели: одной рукой или двумя */
    private var from: Pair<HallScreen, List<HallHold>>? = null

    override fun execute() {
        val body = Query.where { has(AvatarBody.id) }.eval().firstOrNull { it.isLocal() && it.getComponent<AvatarBody>().isPlayerControlled }?.getComponent<AvatarBody>() ?: return
        read(left, body.leftHand); read(right, body.rightHand)
        grab()
    }

    private fun read(h: Hand, e: Entity) {
        val c = e.tryGetComponent<Controller>()
        if (c == null || !c.isActive) { h.was = 0; h.hold = null; h.pinch.cancel(); h.stick = null; return }
        val pose = e.tryGetComponent<Transform>()?.transform ?: return
        val now = SystemClock.uptimeMillis()
        val at = pose.t.point()
        val state = c.buttonState
        val down = { bit: Int -> state and bit != 0 && h.was and bit == 0 }
        val up = { bit: Int -> state and bit == 0 && h.was and bit != 0 }
        val ray = { HallGrab.hold(eye(), at, pose.forward().point()) }
        val press = { k: HallKey -> HallKeys.act(k, hall.held)?.let(act) }
        if (c.type == ControllerType.HAND) {
            val both = h.b.tap or h.b.trigger
            val on = state and both != 0; val before = h.was and both != 0
            if (on && !before && !aimed()) h.pinch.down(now, at)
            if (on && h.pinch.move(now, at)) h.hold = ray()
            if (!on && before) { h.hold = null; if (h.pinch.up()) press(HallKey.Pinch) }
        } else {
            h.hold = if (state and h.b.squeeze != 0) ray() else null
            if (!aimed()) { if (down(h.b.tap)) press(HallKey.A); if (down(h.b.trigger)) press(HallKey.Trigger) }
            if (down(h.b.back)) press(HallKey.B)
            if (up(h.b.click)) press(HallKey.StickClick)
            if (down(b.ButtonMenu)) press(HallKey.Menu)
            // Над панелью стик прокручивает её
            val dir = if (aimed() && !hall.held) null else when { state and h.b.left != 0 -> HallKey.Left; state and h.b.right != 0 -> HallKey.Right; state and h.b.up != 0 -> HallKey.Up; state and h.b.down != 0 -> HallKey.Down; else -> null }
            if (dir != h.stick || dir != null && now >= h.again) {
                val a = dir?.let { HallKeys.act(it, hall.held) }
                val first = dir != h.stick
                h.stick = dir
                val every = a?.let(HallKeys::again)
                h.again = if (every == null) Long.MAX_VALUE else now + if (first) maxOf(every, 350) else every
                if (a != null) act(a)
            }
        }
        h.was = state
    }

    private fun grab() {
        val holds = listOfNotNull(left.hold, right.hold)
        if (holds.isEmpty()) { if (from != null) { from = null; hall.held = false; hall.save() }; return }
        val f = from
        // Взяли, добавили или отпустили вторую руку — отсчёт заново: экран не прыгает
        if (f == null || f.second.size != holds.size) { from = hall.settings.screen to holds; hall.held = true; return }
        hall.screen { now ->
            if (holds.size == 2) HallGrab.stretch(f.first, f.second[0] to f.second[1], holds[0] to holds[1]).copy(curved = now.curved)
            else HallGrab.move(f.first, f.second[0], holds[0]).copy(width = now.width, curved = now.curved)
        }
    }
}
