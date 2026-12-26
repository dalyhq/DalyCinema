package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Offline
import rest.daly.cinema.core.PlaybackRequest
import rest.daly.cinema.core.SavedVideo
import rest.daly.cinema.core.SavedVideo.State

/** Скачанное на устройство. `alone` — сервера нет, и кроме этого экрана показать нечего */
@Composable
fun DownloadsScreen(alone: Boolean = false) {
    val app = LocalApp.current
    val store = app.downloads
    var clearing by remember { mutableStateOf(false) }
    Screen(L("Загрузки"), column = Metrics.column) {
        if (alone) item("lost") { Lost() }
        if (store.items.isEmpty()) {
            item("empty") { MessageView(Ic.download, L("Здесь будет скачанное"), L("Кнопка «Скачать»\u00A0— на\u00A0странице фильма и\u00A0у\u00A0каждой серии. Смотреть можно и\u00A0без сети.")) }
            return@Screen
        }
        val groups = Offline.groups(store.items)
        for ((i, g) in groups.withIndex()) {
            // Единственный сезон называем один раз, а не у каждой серии
            val season = g.items.mapNotNull { it.episode?.season }.toSet().singleOrNull()
            if (g.items.first().episode != null) item("head/${g.id}", "head") { GroupHead(g, season) }
            for (d in g.items) item(d.id, "row") {
                // Фильм после серий — уже не их список
                val apart = d.episode == null && i > 0 && groups[i - 1].items.first().episode != null
                DownloadRow(d, named = season == null, if (apart) Modifier.padding(top = 20.dp) else Modifier)
            }
        }
        item("rules") {
            Column(Modifier.padding(top = 20.dp)) {
                Toggle(L("Качать только по\u00A0Wi-Fi"), store.wifiOnly) { store.wifiOnly = it }
                Toggle(L("Удалять просмотренное"), store.dropWatched) { store.dropWatched = it }
                Row(Modifier.fillMaxWidth().heightIn(min = 54.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                    Txt(listOfNotNull(L("Занято %@", Format.size(store.usedBytes)), store.freeBytes?.let { L("свободно %@", Format.size(it)) }).joinToString(" · "), 13, modifier = Modifier.weight(1f), color = Color.text3)
                    TextButton(L("Удалить всё"), { clearing = true }, quiet = true)
                }
            }
        }
    }
    if (clearing) Ask(L("Удалить всё скачанное?"), { clearing = false }, answers = listOf(Item(L("Удалить"), danger = true) { store.remove(store.items.map { it.id }) }))
}

@Composable
private fun Lost() {
    val app = LocalApp.current
    var busy by remember { mutableStateOf(false) }
    // Сервер вернётся — приложение откроется само и на том же месте; во время просмотра не дёргаем
    LaunchedEffect(Unit) { while (true) { delay(15_000); if (!app.playerVisible) app.go { app.launch(); if (app.me != null) app.jump = Route.Downloads } } }
    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Sign(Ic.offline, 18.dp, color = Color.text2)
        Txt(L("Нет связи с\u00A0сервером"), 14, modifier = Modifier.weight(1f), color = Color.text2)
        TextButton(L("Повторить"), { busy = true; app.go { app.launch(); busy = false } }, enabled = !busy)
    }
}

@Composable
private fun GroupHead(g: Offline.Group, season: Int?) {
    val store = LocalApp.current.downloads
    var menu by remember { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(top = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            Txt(g.card.title, 18, Semi, Modifier.semantics { heading() }, lines = 2)
            Txt(listOfNotNull(season?.let { L("%@ сезон", it) }, Format.episodes(g.items.size)).joinToString(" · "), 13, color = Color.text3)
        }
        Box {
            SignButton(Ic.more, L("Удалить все серии"), { menu = true }, side = 48.dp, color = Color.text2)
            Menu(menu, { menu = false }, listOf(Item(L("Удалить все серии"), Ic.trash, danger = true) { store.remove(g.items.map { it.id }) }), g.card.title)
        }
    }
}

@Composable
private fun DownloadRow(d: SavedVideo, named: Boolean, m: Modifier = Modifier) {
    val app = LocalApp.current
    val store = app.downloads
    var menu by remember { mutableStateOf(false) }
    val e = d.episode
    // Начатое здесь человек уже видел, даже если сервер о том не знает
    val hide = app.settings?.noSpoilers == true && e?.unseen == true && !d.watched && d.positionMs == 0
    val name = if (e == null) d.card.title else (if (named) "S${e.season} · " else "") + Format.heading(e.shown(hide))
    Row(m, verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) {
            Press({ if (d.state == State.done) app.play(PlaybackRequest(titleId = d.card.id, episodeId = e?.id)) else menu = true }, Modifier.fillMaxWidth(), onLong = { menu = true }) {
                Row(Modifier.fillMaxWidth().padding(vertical = 6.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                    Still(d, hide)
                    Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
                        Txt(name, 15, Semi, alpha = if (d.watched && d.positionMs == 0) 0.72f else 1f, lines = 2)
                        Txt(Offline.status(d, store.held), 12, alpha = 0.56f, digits = true, lines = 3)
                    }
                }
            }
            Menu(menu, { menu = false }, downloadMenu(d), name)
        }
        DownloadMark(d)
    }
}

@Composable
private fun Still(d: SavedVideo, hide: Boolean) {
    val store = LocalApp.current.downloads
    val film = d.episode == null
    val w = if (film) 64.dp else 128.dp
    val path = remember(d.id, d.state) { store.picture(d) }
    Box(Modifier.size(w, if (film) 96.dp else 72.dp).clip(RoundedCornerShape(Metrics.radius))) {
        Picture(path, w, Modifier.fillMaxSize(), veiled = hide)
        if (d.state == State.done) Box(Modifier.align(Alignment.Center).size(32.dp).background(Color.Black.copy(alpha = 0.5f), CircleShape), Alignment.Center) { Sign(Ic.play, 16.dp, color = Color.White) }
        if (d.progress > 0) ProgressLine(d.progress, Modifier.align(Alignment.BottomCenter).padding(6.dp))
    }
}
