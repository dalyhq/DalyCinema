package rest.daly.cinema.ui

import androidx.annotation.OptIn
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.*
import rest.daly.cinema.core.DubMark
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.TitleCard

/** Карточка в фокусе отдаёт кадр для фона: главная на телевизоре */
typealias BackdropFocus = (String?) -> Unit

@Composable
fun ProgressLine(value: Double, modifier: Modifier = Modifier) = Box(modifier.fillMaxWidth().height(3.dp).clip(CircleShape).background(Color.White.copy(alpha = 0.24f))) {
    Box(Modifier.fillMaxWidth(value.toFloat().coerceIn(0.02f, 1f)).height(3.dp).background(Color.amber, CircleShape))
}

/** Затемнение кадра под текст: только к чёрному */
@Composable
fun Scrim(side: Boolean = true, modifier: Modifier = Modifier) {
    Box(modifier.fillMaxSize().background(Brush.verticalGradient(0.22f to Color.Transparent, 0.5f to Color.Black.copy(alpha = 0.4f), 0.76f to Color.Black.copy(alpha = 0.84f), 1f to Color.Black)))
    if (side) Box(modifier.fillMaxSize().background(Brush.horizontalGradient(0f to Color.Black.copy(alpha = 0.8f), 0.38f to Color.Black.copy(alpha = 0.4f), 0.66f to Color.Transparent)))
}

/** Подпись под карточкой: одна строка названия и одна — подробностей */
@Composable
fun CardText(title: String, sub: String?, dub: DubMark? = null, modifier: Modifier = Modifier) = Column(modifier, Arrangement.spacedBy(2.dp)) {
    Txt(title, 14, Medium, color = Color.text1, lines = 1)
    if (dub != null) Row(verticalAlignment = Alignment.CenterVertically) {
        if (sub != null) Txt("$sub · ", 12, color = Color.text3, lines = 1)
        Sign(if (dub.here) Ic.micFill else Ic.mic, 12.dp, Modifier.padding(end = 3.dp), color = Color.text3)
        Txt(dub.studio, 12, color = Color.text3, lines = 1)
    } else if (!sub.isNullOrEmpty()) Txt(sub, 12, color = Color.text3, lines = 1)
}

/** Карточка: картинка, подпись, фокус пульта. `item` — что показать по долгому нажатию */
@Composable
fun MediaCard(
    image: String?, width: Dp, aspect: Float, title: String, sub: String?, onClick: () -> Unit, modifier: Modifier = Modifier, label: String? = null, dub: DubMark? = null, veiled: Boolean = false,
    onLong: (() -> Unit)? = null, onFocus: (() -> Unit)? = null, overlay: @Composable BoxScope.() -> Unit = {},
) = Column(modifier.width(width), Arrangement.spacedBy(if (Metrics.tv) 12.dp else 9.dp)) {
    Press(onClick, onLong = onLong, label = label ?: listOfNotNull(title, sub).joinToString(", "), lit = Lit.Card, shape = RoundedCornerShape(Metrics.radius), onFocus = onFocus) {
        Box(Modifier.size(width, width / aspect)) { Picture(image, width, Modifier.fillMaxSize(), veiled = veiled); overlay() }
    }
    // Пальцем нажимают и на подпись; для чтения с экрана карточка одна
    if (Metrics.tv) CardText(title, sub, dub) else Box(Modifier.fillMaxWidth().clearAndSetSemantics {}.combinedClickable(null, null, onLongClick = onLong, onClick = onClick)) { CardText(title, sub, dub) }
}

/** Отметка в углу карточки: просмотрено, есть на сервере */
@Composable
fun BoxScope.CornerMark(icon: Int) = Box(Modifier.align(Alignment.TopEnd).padding(7.dp).size(20.dp).background(Color.Black.copy(alpha = 0.6f), CircleShape), Alignment.Center) { Sign(icon, 20.dp, color = Color.White) }

@Composable
fun PosterCard(card: TitleCard, width: Dp = Metrics.poster, still: Boolean = false, modifier: Modifier = Modifier, onFocus: BackdropFocus? = null, onRemove: (() -> Unit)? = null) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val dub = card.dub?.shown(app.me?.features)
    MediaCard(
        if (still) card.backdrop ?: card.poster else card.poster ?: card.backdrop, width, if (still) 16f / 9 else 2f / 3, card.title, if (dub == null) Format.short(card) else card.year?.toString(),
        { open(Route.Title(card.id, card)) }, modifier, label = dub?.let { "${card.title}, ${Format.short(card)}, ${it.label}" }, dub = dub,
        onLong = { app.glancing = GlanceAsk(GlanceItem(card), open, onRemove) }, onFocus = onFocus?.let { { it(card.backdrop) } },
    ) { if (card.watched) CornerMark(Ic.checkCircleFill) }
}

// Полки

@Composable
fun ShelfHeader(title: String, reason: String? = null, all: (() -> Unit)? = null, extra: (@Composable () -> Unit)? = null) = Row(Modifier.fillMaxWidth().padding(start = Metrics.pad, end = if (Metrics.tv) Metrics.pad else Metrics.edge + 2.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
    Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
        Txt(title, 20, Semi, Modifier.semantics { heading() }, color = Color.text1)
        if (reason != null) Txt(reason, 13, color = Color.text3)
    }
    extra?.invoke()
    // Заголовок пультом не нажать: на телевизоре полку открывает её последняя карточка — AllCard
    if (all != null && !Metrics.tv) Press(all, label = L("%@: показать все", title)) {
        Row(Modifier.heightIn(min = 44.dp).padding(horizontal = 8.dp), Arrangement.spacedBy(3.dp), Alignment.CenterVertically) { Txt(L("Все"), 14, Medium, alpha = 0.72f); Sign(Ic.right, 12.dp, alpha = 0.72f) }
    }
}

/** Ряд карточек. Пульт возвращается на ту, с которой ушёл */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ShelfRow(modifier: Modifier = Modifier, state: LazyListState = rememberLazyListState(), gap: Dp = Metrics.gap, pad: Dp = Metrics.pad, content: LazyListScope.() -> Unit) = LazyRow(
    modifier.fillMaxWidth().focusRestorer().focusGroup(), state, PaddingValues(horizontal = pad, vertical = if (Metrics.tv) 10.dp else 0.dp), horizontalArrangement = Arrangement.spacedBy(gap),
    flingBehavior = rememberSnapFlingBehavior(state, SnapPosition.Start), content = content,
)

/** Полка целиком: заголовок и ряд */
@Composable
fun Shelf(title: String, reason: String? = null, all: (() -> Unit)? = null, still: Boolean = false, extra: (@Composable () -> Unit)? = null, content: LazyListScope.() -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(if (Metrics.tv) 4.dp else 12.dp)) {
    ShelfHeader(title, reason, all, extra)
    ShelfRow { content(); if (Metrics.tv && all != null) item("all") { AllCard(title, still, all) } }
}

/** «Показать все» в конце ряда, размером с карточку: только телевизор */
@Composable
fun AllCard(title: String, still: Boolean = false, onClick: () -> Unit) = Press(onClick, label = L("%@: показать все", title), lit = Lit.Card, shape = RoundedCornerShape(Metrics.radius)) {
    val w = if (still) Metrics.still else Metrics.poster
    Box(Modifier.size(w, if (still) w * 9 / 16 else w * 1.5f).background(Color.ink3), Alignment.Center) { Txt(L("Показать все"), 15, Semi, color = Color.text1) }
}

/** Сколько постеров в ряду сетки и какой они ширины: на телефоне и планшете постер растягивается по колонке */
data class Columns(val count: Int, val width: Dp)
@Composable
fun posterColumns(inside: Dp = LocalSpace.current.width - Metrics.pad * 2): Columns = gridColumns(if (Metrics.tv) Metrics.poster else if (LocalSpace.current.compact) 104.dp else 140.dp, inside, 2)
/** Столько колонок не уже `least`, сколько поместится */
@Composable
fun gridColumns(least: Dp, inside: Dp = LocalSpace.current.width - Metrics.pad * 2, min: Int = 1): Columns {
    val n = maxOf(min, ((inside + Metrics.gap) / (least + Metrics.gap)).toInt())
    return Columns(n, (inside - Metrics.gap * (n - 1)) / n)
}
/** Сетка постеров внутри общей прокрутки экрана: ряды по `columns.count` */
fun <T> LazyListScope.posters(items: List<T>, columns: Columns, key: (T) -> Any, under: Dp = 24.dp, cell: @Composable (T, Dp) -> Unit) {
    val rows = (items.size + columns.count - 1) / columns.count
    items(rows, key = { "row/${key(items[it * columns.count])}" }, contentType = { "posters" }) { r ->
        Row(Modifier.fillMaxWidth().padding(horizontal = Metrics.pad).padding(bottom = under).focusGroup(), Arrangement.spacedBy(Metrics.gap)) {
            for (x in items.subList(r * columns.count, minOf(items.size, (r + 1) * columns.count))) cell(x, columns.width)
        }
    }
}

// Сведения строкой

@Composable
fun Rating(value: Double, size: Int = 14, color: Color = Color.text2) = Row(
    Modifier.clearAndSetSemantics { contentDescription = L("Оценка %@", Format.rating(value)) }, Arrangement.spacedBy(4.dp), Alignment.CenterVertically,
) { Sign(Ic.starFill, (size - 2).dp, color = color); Txt(Format.rating(value), size, color = color) }

/** «★ 8,1 · 2025 · 2 сезона · Драма» */
@Composable
fun MetaLine(card: TitleCard, genres: Int = 2, size: Int = 14, modifier: Modifier = Modifier) = Row(modifier, Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
    card.rating?.takeIf { it > 0 }?.let { Rating(it, size) }
    Txt(Format.meta(card, genres), size, color = Color.text2, lines = 2)
}

/** Поверх кадра: нажатие сразу включает видео */
@Composable
fun BoxScope.PlayMark(target: PlayTarget?) {
    Sign(Ic.play, 28.dp, Modifier.align(Alignment.Center), color = Color.White, alpha = 0.92f)
    if (target != null && target.positionMs > 0) ProgressLine(target.progress, Modifier.align(Alignment.BottomCenter).padding(10.dp))
}

@Composable
fun ContinueCard(item: ContinueItem, width: Dp = Metrics.still, onFocus: BackdropFocus? = null) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val t = item.target
    val sub = listOfNotNull(Format.place(t), if (t.state == PlayState.next) L("следующая серия") else Format.left(t.leftMs)).joinToString(" · ")
    // Кадр следующей серии — уже спойлер: вместо него общий кадр тайтла
    val hidden = app.hides(t)
    MediaCard(
        if (hidden) item.title.backdrop ?: item.still else item.still ?: item.title.backdrop, width, 16f / 9, item.title.title, sub, { app.play(t) }, label = L("Продолжить: %@, %@", item.title.title, sub),
        veiled = hidden && item.title.backdrop == null, onLong = { app.glancing = GlanceAsk(GlanceItem(item.title, target = t), open, items = { _ -> continueItems(app, open, item) }) }, onFocus = onFocus?.let { { it(item.title.backdrop) } },
    ) { PlayMark(t) }
}

@Composable
fun PersonView(person: Person) {
    val open = LocalOpen.current
    Press({ open(Route.Person(person.id, person.name)) }, label = listOfNotNull(person.name, person.role ?: person.job).joinToString(", "), lit = Lit.Row, align = Alignment.TopCenter) { focused ->
        Column(Modifier.width(104.dp).padding(vertical = if (Metrics.tv) 8.dp else 0.dp, horizontal = 4.dp), Arrangement.spacedBy(3.dp), Alignment.CenterHorizontally) {
            Box(Modifier.padding(bottom = 6.dp).size(88.dp).clip(CircleShape).background(Color.ink3), Alignment.Center) {
                if (person.photo != null) Picture(person.photo, 88.dp, Modifier.fillMaxSize(), symbol = false)
                else Txt(person.name.split(' ').take(2).mapNotNull { it.firstOrNull() }.joinToString(""), 24, Semi, color = Color.text3, fixed = true)
            }
            Txt(person.name, 13, Medium, color = LocalInk.current, lines = 2, align = TextAlign.Center)
            (person.role ?: person.job)?.let { Txt(it, 12, color = if (focused) LocalInk.current else Color.text3, lines = 2, align = TextAlign.Center) }
        }
    }
}

/** Карточки ряда. Одинаковых в ответе быть не должно, но из-за них не должна падать и страница */
fun <T> LazyListScope.cards(all: List<T>, key: (T) -> Any, card: @Composable (T) -> Unit) = all.distinctBy(key).let { list -> items(list.size, { key(list[it]) }, { "card" }) { card(list[it]) } }
