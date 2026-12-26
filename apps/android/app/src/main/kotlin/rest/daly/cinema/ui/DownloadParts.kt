package rest.daly.cinema.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import kotlinx.serialization.json.encodeToJsonElement
import rest.daly.cinema.app.DownloadAsk
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.TitleModel
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.Episode
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.Kind
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Offline
import rest.daly.cinema.core.OfflineOptions
import rest.daly.cinema.core.OfflineOrder
import rest.daly.cinema.core.Quality
import rest.daly.cinema.core.SavedVideo
import rest.daly.cinema.core.SavedVideo.State
import rest.daly.cinema.core.TitleCard
import rest.daly.cinema.core.Wire
import rest.daly.cinema.core.sentence
import rest.daly.cinema.player.capsNow

/** «Скачать» среди главных действий страницы; на телевизоре и когда сервер не умеет — ничего */
@Composable
fun RowScope.DownloadAction(model: TitleModel, card: TitleCard, compact: Boolean) {
    val app = LocalApp.current
    if (Metrics.tv || app.me?.offline != true || model.value?.available != true) return
    val open = LocalOpen.current
    val store = app.downloads
    val film = if (card.kind == Kind.movie) store.item(card.id, null) else null
    val season = model.season?.let { model.episodes[it] }.orEmpty()
    // Серия, на которой остановились, а если она уже здесь — следующая за ней
    val list = season.filter { it.available }
    val at = list.indexOfFirst { it.id == model.value?.rest?.target?.episodeId }.coerceAtLeast(0)
    val episode = (list.drop(at) + list.take(at)).firstOrNull { store.item(card.id, it.id) == null }
    // Сезон скачан целиком: дальше — к скачанному
    val full = card.kind != Kind.movie && season.isNotEmpty() && episode == null
    var menu by remember { mutableStateOf(false) }
    val text = when (film?.state) { null -> if (full) L("Загрузки") else L("Скачать"); State.done -> L("Скачано"); State.failed -> L("Не\u00A0вышло"); State.paused -> L("Пауза"); else -> L("Качается") }
    val press = { if (film != null) menu = true else if (full) open(Route.Downloads) else store.asking = DownloadAsk(card, episode, season) }
    Box(if (compact) Modifier.weight(actionShare(text)) else Modifier) {
        if (film == null) Row { RowAction(Ic.download, text, compact = compact, onClick = press) }
        else if (compact) Press(press, Modifier.fillMaxWidth(), label = text, align = Alignment.Center) {
            Column(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(vertical = 4.dp), Arrangement.spacedBy(5.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                Box(Modifier.size(24.dp), Alignment.Center) { DownloadRing(film) }
                Txt(text, 12, Medium, alpha = 0.72f, lines = 1)
            }
        } else Press(press, label = text, shape = CircleShape, align = Alignment.Center) { Box(Modifier.size(50.dp).background(Color.fill2, CircleShape), Alignment.Center) { DownloadRing(film) } }
        if (film != null) Menu(menu, { menu = false }, downloadMenu(film), card.title)
    }
}

/** Отметка у серии: скачана или качается. Нажали — что с ней сделать; не скачивали — места не занимает */
@Composable
fun DownloadMark(titleId: String, episode: Episode) { LocalApp.current.downloads.item(titleId, episode.id)?.let { DownloadMark(it) } }

@Composable
fun DownloadMark(d: SavedVideo) {
    var menu by remember { mutableStateOf(false) }
    Box {
        Press({ menu = true }, label = Offline.status(d, LocalApp.current.downloads.held), shape = CircleShape, align = Alignment.Center) { Box(Modifier.size(48.dp), Alignment.Center) { DownloadRing(d) } }
        Menu(menu, { menu = false }, downloadMenu(d), d.episode?.let(Format::heading) ?: d.card.title)
    }
}

/** Пункт меню серии */
@Composable
fun downloadItem(model: TitleModel, card: TitleCard, e: Episode): Item? {
    val app = LocalApp.current
    if (Metrics.tv || app.me?.offline != true) return null
    val d = app.downloads.item(card.id, e.id)
    return if (d != null) downloadMenu(d).first() else if (!e.available) null else Item(L("Скачать"), Ic.download) { app.downloads.asking = DownloadAsk(card, e) }
}

/** Что сделать с начатым и скачанным; первым — самое частое */
@Composable
internal fun downloadMenu(d: SavedVideo): List<Item> {
    val store = LocalApp.current.downloads
    val drop = { store.remove(listOf(d.id)) }
    return when (d.state) {
        State.done -> listOf(Item(L("Удалить с\u00A0устройства"), Ic.trash, danger = true, run = drop))
        State.paused, State.failed -> listOf(Item(if (d.state == State.paused) L("Продолжить") else L("Попробовать снова"), Ic.refresh) { store.resume(d.id) }, Item(L("Отменить"), Ic.close, danger = true, run = drop))
        else -> listOf(Item(L("Пауза"), Ic.pause) { store.pause(d.id) }, Item(L("Отменить"), Ic.close, danger = true, run = drop))
    }
}

/** Кольцо хода; у готового — отметка */
@Composable
internal fun DownloadRing(d: SavedVideo) {
    val ink = LocalInk.current
    when (d.state) {
        State.done -> Sign(Ic.checkCircleFill, 22.dp, alpha = 0.72f)
        State.failed -> Sign(Ic.alert, 22.dp)
        else -> Box(Modifier.size(24.dp), Alignment.Center) {
            val part by animateFloatAsState(d.fraction.toFloat(), label = "")
            Canvas(Modifier.size(22.dp)) {
                val w = 2.5.dp.toPx()
                val at = Offset(w / 2, w / 2); val side = Size(size.width - w, size.height - w)
                drawArc(ink.copy(alpha = 0.18f), 0f, 360f, false, at, side, style = Stroke(w))
                if (part > 0) drawArc(Color.amber, -90f, 360 * part, false, at, side, style = Stroke(w, cap = StrokeCap.Round))
            }
            Sign(if (d.state == State.paused) Ic.pause else Ic.down, 10.dp)
        }
    }
}

/** Качество и озвучка перед скачиванием: уже отмечены обычные */
@Composable
fun DownloadSheet(ask: DownloadAsk, onClose: () -> Unit) {
    val app = LocalApp.current
    val store = app.downloads
    val options = remember(ask) { Loader<OfflineOptions>() }
    var whole by remember(ask) { mutableStateOf(false) }
    var quality by remember(ask) { mutableStateOf<Quality?>(null) }
    var audio by remember(ask) { mutableStateOf<String?>(null) }
    val e = ask.episode
    val left = ask.season.filter { it.available && store.item(ask.card.id, it.id) == null }
    val many = whole && left.isNotEmpty()
    LaunchedEffect(ask) {
        options.load(app) { it.send("POST", "/api/offline/options", Wire.json.encodeToJsonElement(OfflineOrder(ask.card.id, e?.id, caps = capsNow(app))), timeout = Api.PATIENT) }
        val o = options.value ?: return@LaunchedEffect
        audio = o.audioTrackId
        val usual = Quality.entries.firstOrNull { it.rawValue == app.prefs.getString(USUAL, null) } ?: app.me?.settings?.quality
        quality = (o.qualities.firstOrNull { it.quality == usual } ?: o.qualities.firstOrNull())?.quality
    }
    Panel(e?.takeIf { left.size <= 1 }?.let { L("Серия %@", it.number) } ?: ask.card.title, onClose, full = true, scroll = false) {
        val o = options.value; val error = options.error
        if (error != null) MessageView(Ic.download, L("Скачать пока нельзя"), error.sentence)
        else if (o == null) LoadingView()
        else {
            Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
                if (e != null && left.size > 1) Part(L("Что")) {
                    Choice(Format.heading(e.shown(app.settings?.noSpoilers == true)), on = !whole) { whole = false }
                    Choice(L("Весь сезон"), Format.episodes(left.size), on = whole) { whole = true }
                }
                Part(L("Качество")) {
                    for (q in o.qualities) Choice(if (q.quality == Quality.original) L("Исходное, %@p", q.height) else Format.quality(q.quality), "≈${Format.nb}${Format.size(q.sizeBytes)}", q.quality == quality) { quality = q.quality }
                }
                if (o.audio.size > 1) Part(L("Озвучка")) { for (a in o.audio) Choice(Format.audioName(a), Format.audioMeta(a), a.id == audio, under = true) { audio = a.id } }
            }
            val bytes = (o.qualities.firstOrNull { it.quality == quality }?.sizeBytes ?: 0) * if (many) left.size else 1
            PlayButton(if (many) L("Скачать %@", Format.episodes(left.size)) else L("Скачать"), {
                quality?.let { q ->
                    app.prefs.edit { putString(USUAL, q.rawValue) }
                    store.add(ask.card, if (many) left else listOf(e), q, audio)
                    onClose()
                }
            }, Modifier.padding(top = 16.dp), note = "≈${Format.nb}${Format.size(bytes)}", wide = true, enabled = quality != null)
        }
    }
}
private const val USUAL = "offlineQuality"
/** «Без спойлеров»: невиденное — без названия */
internal fun Episode.shown(quiet: Boolean): Episode = if (quiet && unseen) bare else this

@Composable
private fun Part(title: String, rows: @Composable () -> Unit) = Column(Modifier.padding(bottom = 20.dp)) {
    Txt(title, 15, Semi, Modifier.padding(bottom = 4.dp).semantics { heading() })
    rows()
}
/** Строка выбора: `under` — подробности длинные и идут второй строкой */
@Composable
private fun Choice(name: String, meta: String = "", on: Boolean, under: Boolean = false, pick: () -> Unit) = Press(pick, Modifier.fillMaxWidth(), selected = on) { focused ->
    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(vertical = 6.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Txt(name, 16, lines = 2)
            if (under && meta.isNotEmpty()) Txt(meta, 13, alpha = 0.6f, lines = 2)
        }
        if (!under && meta.isNotEmpty()) Txt(meta, 14, alpha = 0.6f, digits = true, lines = 1)
        Box(Modifier.size(20.dp)) { if (on) Sign(Ic.check, 20.dp, color = if (focused) Color.Black else Color.amber) }
    }
}
