package rest.daly.cinema.player

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.background
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import java.lang.ref.WeakReference
import rest.daly.cinema.R
import rest.daly.cinema.core.L
import rest.daly.cinema.hall.CinemaActivity
import rest.daly.cinema.hall.hallSettings
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.ui.Medium
import rest.daly.cinema.ui.Press
import rest.daly.cinema.ui.Sign
import rest.daly.cinema.ui.Txt
import rest.daly.cinema.ui.fill2

/** Кого уже проводили в зал сами: вернулся в окно — значит, хочет смотреть в окне */
private var led = WeakReference<PlayerModel>(null)
/** «Сразу в кинозал»: как только кадр пошёл */
@Composable
internal fun HallEntry(model: PlayerModel) {
    val app = LocalApp.current
    val context = LocalContext.current
    LaunchedEffect(model.isPlaying) {
        if (!model.isPlaying || led.get() === model) return@LaunchedEffect
        led = WeakReference(model)
        if (app.prefs.hallSettings().auto) CinemaActivity.open(app, context)
    }
}

/** Тот же фильм с того же места — на большом экране вокруг */
@Composable
internal fun HallButton() {
    val app = LocalApp.current
    val context = LocalContext.current
    Press({ CinemaActivity.open(app, context) }, Modifier.padding(start = 4.dp), shape = CircleShape) {
        Row(Modifier.background(Color.fill2, CircleShape).heightIn(min = 48.dp).padding(horizontal = 18.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Sign(R.drawable.ic_hall, 22.dp)
            Txt(L("В кинозал"), 15, Medium, fixed = true, lines = 1)
        }
    }
}
