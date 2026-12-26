package rest.daly.cinema.hall

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import rest.daly.cinema.App
import rest.daly.cinema.core.HallAct
import rest.daly.cinema.core.HallEyes
import rest.daly.cinema.core.HallForm
import rest.daly.cinema.core.HallRoom
import rest.daly.cinema.core.HallShape
import rest.daly.cinema.core.PlaybackRequest

/** `adb shell am broadcast -n rest.daly.cinema/.hall.HallCheck -e do side:Room` — то же, что сделали бы кнопки */
class HallCheck : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val ask = intent.getStringExtra("do") ?: return
        val at = ask.substringAfter(':')
        val app = (context.applicationContext as App).model
        if (ask == "open") return CinemaActivity.open(app, context)
        if (ask.startsWith("play:")) return app.play(PlaybackRequest(titleId = at))
        val room = CinemaActivity.now ?: return
        val h = room.hall
        when (ask.substringBefore(':')) {
            "act" -> room.act(HallAct.valueOf(at))
            "side" -> { h.side = HallSide.entries.firstOrNull { it.name == at }; h.show() }
            "room" -> h.change { it.copy(room = HallRoom.valueOf(at)) }
            "dim" -> h.change { it.copy(dim = at.toDouble()) }
            "words" -> h.change { it.copy(words = at.toDouble()) }
            "curved" -> h.screen { it.copy(curved = at == "1") }
            "lying" -> h.screen { it.lying() }
            // Ширина, расстояние, вбок, вверх
            "screen" -> at.split(',').map { it.toDouble() }.let { (w, f, s, u) -> h.screen { it.copy(width = w, far = f, side = s, up = u) } }
            "form" -> at.split(',').let { (s, e, half) -> h.show(HallForm(HallShape.valueOf(s), HallEyes.valueOf(e), half == "1")) }
            "seek" -> h.player.seek(at.toInt())
            "sub" -> h.player.choose(h.player.session?.subtitles?.getOrNull(at.toInt()))
            "together" -> app.go { h.player.startRoom() }
            "tell" -> room.tell()
        }
    }
}
