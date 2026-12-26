package rest.daly.cinema.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import rest.daly.cinema.app.Loadable
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.RecallAsk
import rest.daly.cinema.core.Episode
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.PlayState
import rest.daly.cinema.core.PlayTarget
import rest.daly.cinema.core.PlaybackRequest
import rest.daly.cinema.core.Recall
import rest.daly.cinema.core.lastSeen
import rest.daly.cinema.core.longAgo
import rest.daly.cinema.core.stopped

/** Под кнопкой просмотра: какая серия и «Напомнить, что было». После долгого перерыва — ещё и как давно это было */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun NowLine(target: PlayTarget, title: String) {
    val app = LocalApp.current
    val recall = target.recall
    val words = if (recall != null && Format.longAgo(recall)) Format.lastSeen(recall)
        else if (target.state != PlayState.rewatch && !app.hides(target)) target.episodeTitle?.let { L("«%@»", it) } else null
    if (words != null || recall != null) FlowRow(horizontalArrangement = Arrangement.spacedBy(14.dp), itemVerticalAlignment = Alignment.CenterVertically) {
        if (words != null) Txt(words, 14, color = Color.text2, lines = 1)
        if (recall != null) TextButton(L("Напомнить, что было"), { app.recalling = RecallAsk(target.titleId, title) })
    }
}

/** То же в меню карточки */
fun recallItem(app: rest.daly.cinema.app.AppModel, target: PlayTarget?, title: String): Item? =
    if (target?.recall == null) null else Item(L("Напомнить, что было"), Ic.history) { app.recalling = RecallAsk(target.titleId, title) }

@Composable
fun RecallSheet(ask: RecallAsk, onClose: () -> Unit) = Panel(ask.title, onClose, full = true) {
    val app = LocalApp.current
    val scope = rememberCoroutineScope()
    val recall = remember { Loader<Recall>() }
    suspend fun load() = recall.load(app) { it.get("/api/titles/${ask.id}/recall") }
    val play = { episode: String? -> onClose(); app.play(PlaybackRequest(titleId = ask.id, episodeId = episode)) }
    LaunchedEffect(Unit) { load() }
    Loadable(recall, { scope.launch { load() } }) { r ->
        // На телевизоре всё умещается без прокрутки: пульт по тексту не листает
        if (Metrics.tv) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(28.dp)) {
            Column(Modifier.width(270.dp), Arrangement.spacedBy(14.dp)) { Stopped(r.target, play); Last(r, play) }
            Column(Modifier.weight(1f)) { Earlier(r) }
        } else Column(verticalArrangement = Arrangement.spacedBy(20.dp)) { Stopped(r.target, play); Last(r, play); Earlier(r) }
    }
}

/** Где остановились и чем продолжить. О том, что дальше, — только номер серии */
@Composable
private fun Stopped(t: PlayTarget, play: (String?) -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Txt(Format.stopped(t), 17, Semi, color = Color.text1)
        val app = LocalApp.current
        val note = listOfNotNull(t.episodeTitle?.takeIf { !app.hides(t) }?.let { L("«%@»", it) }, t.recall?.let { Format.lastSeen(it) }).joinToString(" · ")
        if (note.isNotEmpty()) Txt(note, 14, color = Color.text2)
    }
    PlayButton(Format.play(t), { play(t.episodeId) }, Modifier.takesFocus(), icon = Ic.play, note = if (t.state == PlayState.resume && !Metrics.tv) Format.left(t.leftMs) else null, wide = true, compact = Metrics.tv)
}

@Composable
private fun Last(r: Recall, play: (String?) -> Unit) {
    val e = r.episodes.firstOrNull() ?: return
    Column(verticalArrangement = Arrangement.spacedBy(if (Metrics.tv) 8.dp else 12.dp)) {
        BoxWithConstraints {
            val w = if (Metrics.tv) 200.dp else maxWidth
            Picture(e.still, w, Modifier.size(w, w * 9 / 16).clip(RoundedCornerShape(Metrics.radius)))
        }
        EpisodeName(e, if (Metrics.tv) 16 else 18)
        e.overview?.let { Overview(it, if (Metrics.tv) 14 else 15, if (Metrics.tv) 3 else 12) }
        if (e.available) TextButton(L("Пересмотреть серию"), { play(e.id) }, icon = Ic.replay, quiet = true)
    }
}

@Composable
private fun Earlier(r: Recall) {
    if (r.episodes.size < 2) return
    Column(verticalArrangement = Arrangement.spacedBy(18.dp)) {
        Txt(L("До этого"), 15, Semi, Modifier.semantics { heading() }, color = Color.text1)
        for (e in r.episodes.drop(1)) Row(horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            val side = if (Metrics.tv) 96.dp else 116.dp
            Picture(e.still, side, Modifier.size(side, side * 9 / 16).clip(RoundedCornerShape(Metrics.radius)))
            Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
                EpisodeName(e, 15)
                e.overview?.let { if (Metrics.tv) Txt(it, 13, color = Color.text2, lines = 3) else Overview(it, 14, 3) }
            }
        }
    }
}

@Composable
private fun EpisodeName(e: Episode, size: Int) = Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
    Txt(L("%@ сезон, %@ серия", e.season, e.number), 13, color = Color.text3)
    e.title?.let { Txt(it, size, Semi, color = Color.text1) }
}
