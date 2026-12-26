package rest.daly.cinema.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.Episode
import rest.daly.cinema.core.L
import rest.daly.cinema.core.PlayTarget

// «Без спойлеров»: что прячем, решают модели, здесь — настройка человека и то, что он уже открыл. Размытый кадр — Picture(veiled = true)

private val AppModel.strict get() = me?.settings?.noSpoilers == true
fun AppModel.hides(e: Episode): Boolean = strict && e.unseen && e.id !in revealed && e.id != player?.session?.episode?.id
fun AppModel.hides(t: PlayTarget): Boolean = strict && t.unseen && t.episodeId !in revealed
/** Серия, какой её можно показать */
fun AppModel.safe(e: Episode): Episode = if (hides(e)) e.bare else e
fun AppModel.reveal(e: Episode) { if (e.id !in revealed) revealed += e.id }

/** Пункт меню серии; серия и так открыта — его нет */
fun AppModel.revealItem(e: Episode): Item? = if (hides(e)) Item(L("Показать серию"), Ic.eye) { reveal(e) } else null

/** Глазок поверх размытого кадра. На телевизоре его роль у пункта меню */
@Composable
fun RevealEye(e: Episode, modifier: Modifier = Modifier) {
    val app = LocalApp.current
    if (!Metrics.tv) SignButton(Ic.eye, L("Показать серию %@", e.number), { app.reveal(e) }, modifier, size = 20.dp, side = 48.dp, color = Color.White, fill = Color.Black.copy(alpha = 0.45f))
}
