package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.toggleWait
import rest.daly.cinema.app.waiting
import rest.daly.cinema.core.*

// Сообщить, когда выйдет

/** Колокольчик на карточке. Пульт до угла карточки не дойдёт: на телевизоре это отметка, а действие — в меню и на странице */
@Composable
fun BoxScope.WaitBell(item: DiscoverItem) {
    val p = item.premiere ?: return
    val app = LocalApp.current
    var busy by remember { mutableStateOf(false) }
    val on = app.waiting(app.titleId(item), p)
    // Размером со значок «есть на сервере», а нажимается вся площадка
    val face = @Composable { Box(Modifier.padding(7.dp).size(22.dp).background(Color.Black.copy(alpha = 0.6f), CircleShape), Alignment.Center) { Sign(if (on) Ic.bellFill else Ic.bell, 13.dp, color = if (on) Color.amber else Color.White) } }
    if (Metrics.tv) { if (on) Box(Modifier.align(Alignment.TopEnd)) { face() } }
    else Press({ busy = true; app.go { app.toggleWait(item); busy = false } }, Modifier.align(Alignment.TopEnd).size(48.dp).alpha(if (busy) 0.5f else 1f), enabled = !busy, label = L("Сообщить, когда выйдет «%@»", item.title), selected = on, align = Alignment.TopEnd) { face() }
}

// Саги

@Composable
fun SagaCard(saga: Saga, onFocus: BackdropFocus? = null) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val next = saga.next?.let { if (saga.begun) L("дальше «%@»", it.item.title) else L("начать «%@»", it.item.title) }
    val go = { open(Route.Saga(saga.id, saga.name)) }
    val card = remember(saga) { cover(saga) }
    MediaCard(
        saga.backdropUrl ?: saga.posterUrl, Metrics.still, 16f / 9, saga.name, listOfNotNull(saga.seen, next).joinToString(" · "), go, label = listOfNotNull(saga.name, saga.seen, next).joinToString(". "),
        onLong = {
            app.glancing = GlanceAsk(GlanceItem(card), open, items = { _ ->
                val id = saga.next?.item?.takeIf { it.available }?.titleId
                listOfNotNull(id?.let { Item(L("Смотреть «%@»", saga.next!!.item.title), Ic.play) { app.play(PlaybackRequest(titleId = it)) } }, Item(L("Все части"), Ic.numbers, run = go))
            }, about = saga.seen)
        },
        onFocus = onFocus?.let { { it(saga.backdropUrl) } },
    ) { if (saga.begun) ProgressLine(saga.share, Modifier.align(Alignment.BottomCenter).padding(10.dp)) }
}

private val Saga.share get() = watched.toDouble() / maxOf(1, total)
private fun cover(s: Saga) = TitleCard(id = "", kind = Kind.movie, title = s.name, poster = s.posterUrl, backdrop = s.backdropUrl)

/** Сага целиком: сколько посмотрено, какая часть следующая и все части по порядку */
@Composable
fun SagaScreen(id: String, name: String) {
    val app = LocalApp.current
    val m = keep { Loader<Saga>() }
    val load: suspend () -> Unit = { m.load(app) { it.get("/api/sagas/$id") } }
    Fresh(app.revision) { load() }
    val s = m.value
    val space = LocalSpace.current
    if (s == null) return Screen(name) { item { m.error?.let { FailView(it) { app.go { load() } } } ?: LoadingView() } }
    val parts = s.parts.orEmpty()
    if (Metrics.tv) Box(Modifier.fillMaxSize()) {
        Backdrop(s.backdropUrl)
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 40.dp)) {
            item("head") { Column(Modifier.fillMaxWidth().height(260.dp).padding(horizontal = Metrics.pad).padding(bottom = 18.dp), Arrangement.spacedBy(12.dp, Alignment.Bottom)) { SagaHead(s, 40) } }
            item("parts") { ShelfRow { items(parts.size) { SagaPoster(parts[it], it + 1, it == s.nextIndex, s.name) } } }
        }
    } else Screen(s.name, under = true, refresh = load) {
        item("head") { Box(Modifier.padding(bottom = 12.dp)) { Hero(cover(s), space.height * if (space.compact) 0.5f else 0.6f) { SagaHead(s, if (space.compact) 34 else if (space.low) 38 else 52) } } }
        items(parts.size) { i -> Box(Modifier.fillMaxWidth().padding(horizontal = Metrics.pad), Alignment.TopCenter) { Column(Modifier.widthIn(max = 940.dp)) { if (i > 0) Hair(); SagaRow(parts[i], i + 1, i == s.nextIndex) } } }
    }
}

@Composable
private fun SagaHead(s: Saga, size: Int) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val wide = LocalSpace.current.compact
    Heading(s.name, size)
    Row(Modifier, Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        if (s.watched > 0) ProgressLine(s.share, Modifier.width(120.dp))
        Txt(L("Сага · ") + if (s.next == null) L("вы\u00A0посмотрели всё, что вышло") else s.seen.replaceFirstChar { it.lowercase() }, 14, color = Color.text2)
    }
    val n = s.next; val i = s.nextIndex
    if (n != null && i != null) {
        val id = n.item.titleId
        if (n.item.available && id != null) PlayButton(L("%@ часть %@", if (n.progress > 0) L("Продолжить") else L("Смотреть"), i + 1), { app.play(PlaybackRequest(titleId = id)) }, Modifier.padding(top = 4.dp), Ic.play, wide = wide)
        else GhostButton(L("Открыть часть %@", i + 1), { open(n.item) }, Modifier.padding(top = 4.dp), wide = wide)
    }
}

/** Когда ждать, если ещё не вышла */
private val SagaPart.wait: String? get() = item.premiere?.date() ?: if (out) null else date?.let { L("Выйдет %@", Premiere.day(it)) }
private fun SagaPart.state(next: Boolean): String? = if (watched) L("просмотрено") else if (next) L("следующая") else if (item.available || !out) null else L("нет на\u00A0сервере")
private fun SagaPart.label(number: Int, next: Boolean) = listOfNotNull(L("Часть %@", number), item.title, item.year?.toString(), wait, state(next)).joinToString(", ")

/** Часть саги на телевизоре: афиша с номером */
@Composable
private fun SagaPoster(part: SagaPart, number: Int, next: Boolean, saga: String) {
    val app = LocalApp.current
    val open = LocalOpen.current
    MediaCard(
        // Название саги уже сверху: на узкой карточке из-за него не видно, какая это часть
        part.item.posterUrl ?: part.item.backdropUrl, 138.dp, 2f / 3, part.item.title.removePrefix("$saga: ").replaceFirstChar { it.uppercase() }, listOfNotNull(part.item.year?.toString(), part.wait ?: part.state(next)).joinToString(" · "), { open(part.item) }, label = part.label(number, next),
        onLong = { app.glancing = GlanceAsk(GlanceItem(TitleCard(part.item), part.item), open) },
    ) {
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.5f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.75f))))
        Txt("$number", 34, Bold, Modifier.align(Alignment.BottomStart).padding(start = 10.dp, bottom = if (part.progress > 0) 12.dp else 4.dp), color = if (next) Color.amber else Color.White, fixed = true)
        if (part.watched) CornerMark(Ic.checkCircleFill)
        if (part.progress > 0) ProgressLine(part.progress, Modifier.align(Alignment.BottomCenter).padding(8.dp))
    }
}

@Composable
private fun SagaRow(part: SagaPart, number: Int, next: Boolean) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val compact = LocalSpace.current.compact
    val w = if (compact) 60.dp else 80.dp
    Press({ open(part.item) }, Modifier.fillMaxWidth(), onLong = { app.glancing = GlanceAsk(GlanceItem(TitleCard(part.item), part.item), open) }, label = part.label(number, next)) { focused ->
        Row(Modifier.fillMaxWidth().padding(vertical = 12.dp), Arrangement.spacedBy(if (compact) 12.dp else 20.dp), Alignment.CenterVertically) {
            Txt("$number", if (compact) 17 else 22, Semi, Modifier.widthIn(min = 22.dp), color = if (next && !focused) Color.amber else LocalInk.current, alpha = if (next) 1f else 0.56f, align = TextAlign.End, digits = true)
            Box(Modifier.size(w, w * 1.5f).clip(RoundedCornerShape(Metrics.radius)).alpha(if (part.out) 1f else 0.6f)) {
                Picture(part.item.posterUrl ?: part.item.backdropUrl, w, Modifier.fillMaxSize())
                if (part.progress > 0) ProgressLine(part.progress, Modifier.align(Alignment.BottomCenter).padding(5.dp))
            }
            Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
                Txt(part.item.title, 16, Semi)
                Txt(listOfNotNull(part.item.year?.toString(), part.wait ?: if (part.watched) null else part.state(next)).joinToString(" · "), 13, alpha = 0.6f)
                val about = part.item.overview
                if (!compact && about != null) Txt(about, 14, alpha = 0.72f, lines = 2)
            }
            if (part.watched) Sign(Ic.checkCircleFill, 22.dp, alpha = 0.56f) else if (part.item.available) Sign(Ic.playCircle, 22.dp, alpha = if (next) 1f else 0.56f)
        }
    }
}
