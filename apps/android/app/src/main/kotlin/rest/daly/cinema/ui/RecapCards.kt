package rest.daly.cinema.ui

import android.graphics.Paint
import android.graphics.Rect
import android.graphics.Typeface
import android.text.StaticLayout
import android.text.TextPaint
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.SubcomposeLayout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.coerceAtMost
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.core.content.res.ResourcesCompat
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import rest.daly.cinema.R
import rest.daly.cinema.core.RecapCard
import rest.daly.cinema.core.RecapCount

/** Сколько места у рассказа и какие в нём размеры */
class RecapStage(width: Dp, height: Dp) {
    val wide = width >= 600.dp
    /** Телефон на боку: в столбик сюда почти ничего не встаёт */
    val low = !Metrics.tv && wide && height < 480.dp
    val pad = if (Metrics.tv) 48.dp else if (wide && !low) 32.dp else 16.dp
    val bottom = if (Metrics.tv || wide && !low) 32.dp else 20.dp
    val room = androidx.compose.ui.unit.DpSize(width - pad * 2, (height - HEAD - bottom).coerceAtLeast(0.dp))
    /** Строка во всю ширину планшета и телевизора не читается */
    val column = if (wide) (room.width * 0.72f).coerceAtMost(800.dp) else room.width
    /** Кегль: телефон, планшет, телевизор */
    fun pick(phone: Int, wide: Int, tv: Int): Float = (if (Metrics.tv) tv else if (this.wide) wide else phone).toFloat()
    companion object {
        val TOP get() = if (Metrics.tv) 28.dp else 10.dp
        /** Полоски и крестик под ними */
        val HEAD get() = TOP + if (Metrics.tv) 24.dp else 56.dp
    }
}

/** Первый вид, которому хватает места. Прокрутки в рассказе нет: не помещается — всё мельче. `across` — мерить ширину, а не высоту */
@Composable
fun <T> Fitting(kinds: List<T>, across: Boolean = false, content: @Composable (T) -> Unit) {
    var settled by remember { mutableStateOf(false) }
    val found = remember { arrayOf<Any?>(0, null) }
    LaunchedEffect(Unit) { withFrameNanos {}; settled = true }
    SubcomposeLayout { space ->
        // Место прежнее — начинаем с найденного: непоместившееся при этом выбрасывается
        var i = if (settled && found[1] == space) found[0] as Int else 0
        val free = if (across) Constraints(maxHeight = space.maxHeight) else Constraints(maxWidth = space.maxWidth)
        while (true) {
            val last = i == kinds.lastIndex
            val p = subcompose(i) { content(kinds[i]) }.map { it.measure(if (last && across) space.copy(minWidth = 0, minHeight = 0) else free) }
            val w = p.maxOfOrNull { it.width } ?: 0; val h = p.maxOfOrNull { it.height } ?: 0
            if (last || (if (across) w <= space.maxWidth else h <= space.maxHeight)) {
                found[0] = i; found[1] = space
                val fit = minOf(h, space.maxHeight)
                return@SubcomposeLayout layout(minOf(w, space.maxWidth), fit) { for (x in p) x.placeRelative(0, fit - h) }
            }
            i++
        }
        @Suppress("UNREACHABLE_CODE") error("")
    }
}

/** Крупное — целиком: кегль меньше, пока самое длинное слово не встанет в строку, а всё вместе — в отведённую высоту. Всё в точках экрана */
class Headline(val size: Float, val lines: List<String>, /** У каждой буквы своё поле слева: крупные строки равняются по самим буквам */ val leads: List<Float>) {
    companion object {
        /** Шаг строк и интервал букв в долях кегля */
        const val STEP = 1.06f
        const val SPACING = -1f / 32
        // Неразрывный пробел сюда не входит: по нему строку не рвут
        private val WORDS = Regex("(?<=[ \\n\\-–—])")
        fun paint(face: Typeface?, size: Float) = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { typeface = face; textSize = size; letterSpacing = SPACING }

        fun fit(text: String, face: Typeface?, base: Float, width: Float, height: Float, least: Float): Headline {
            val p = paint(face, base)
            val widest = text.split(WORDS).maxOf { p.measureText(it.trimEnd()) }
            if (widest > width) p.textSize = base * width / widest * 0.99f
            while (true) {
                val l = StaticLayout.Builder.obtain(text, 0, text.length, p, width.toInt().coerceAtLeast(1)).build()
                if (p.textSize > least && l.lineCount * p.textSize * STEP > height) { p.textSize *= 0.94f; continue }
                val lines = List(l.lineCount) { text.substring(l.getLineStart(it), l.getLineEnd(it)).trim() }
                return Headline(p.textSize, lines, lines.map { s -> Rect().also { p.getTextBounds(s, 0, minOf(1, s.length), it) }.left.toFloat() })
            }
        }
    }
}
@Composable
private fun RecapHeadline(text: String, base: Float, width: Dp, height: Dp, modifier: Modifier = Modifier, counted: Boolean = false) {
    val context = LocalContext.current
    val density = LocalDensity.current
    with(density) {
        val h = remember(text, base, width, height, density) { Headline.fit(text, ResourcesCompat.getFont(context, R.font.onest_bold), base.dp.toPx(), width.toPx(), height.toPx(), 18.dp.toPx()) }
        val style = onest(24, Bold).copy(color = Color.text1, fontSize = h.size.toSp(), letterSpacing = Headline.SPACING.em, lineHeight = TextUnit.Unspecified)
        Column(modifier.clearAndSetSemantics { heading(); contentDescription = text }) {
            for ((i, line) in h.lines.withIndex()) Box(Modifier.height((h.size * Headline.STEP).toDp()).offset(-h.leads[i].toDp()), Alignment.CenterStart) {
                Rolling(line, style, Modifier.wrapContentHeight(unbounded = true), on = counted && h.lines.size == 1 && RecapCount.counts(line))
            }
        }
    }
}

/** Мягкое появление по очереди; с выключенными анимациями всё сразу на месте */
@Composable
private fun Modifier.rise(turn: Int): Modifier {
    val here = remember { Animatable(0f) }
    LaunchedEffect(Unit) { here.animateTo(1f, tween(500, 80 * turn, LinearOutSlowInEasing)) }
    return graphicsLayer { alpha = here.value; translationY = (1 - here.value) * 14.dp.toPx() }
}

/** Число набегает от нуля; место под ним сразу по итогу, поэтому вокруг ничего не двигается */
@Composable
private fun Rolling(text: String, style: TextStyle, modifier: Modifier = Modifier, on: Boolean) {
    if (!on) return BasicText(text, modifier, style, softWrap = false, maxLines = 1)
    val part = remember { Animatable(0f) }
    LaunchedEffect(Unit) { part.animateTo(1f, tween(1100, 100, LinearOutSlowInEasing)) }
    Box(modifier) {
        BasicText(text, Modifier.graphicsLayer { alpha = 0f }, style, softWrap = false, maxLines = 1)
        BasicText(RecapCount.at(text, part.value.toDouble()), Modifier.matchParentSize().clearAndSetSemantics {}, style, softWrap = false, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Visible)
    }
}

private infix fun Int.of(k: Float) = (this * k).roundToInt()

// Карточка

/** `finish` — кнопки последней карточки */
@Composable
fun RecapCardView(card: RecapCard, stage: RecapStage, finish: @Composable () -> Unit) = Frame(stage) {
    Fitting(listOf(1f, 0.88f, 0.76f, 0.64f, 0.54f)) { k -> Page(card, stage, k, finish) }
}
@Composable
private fun Frame(stage: RecapStage, content: @Composable () -> Unit) =
    Box(Modifier.padding(top = RecapStage.HEAD, bottom = stage.bottom, start = stage.pad, end = stage.pad).size(stage.room.width, stage.room.height), Alignment.BottomStart) { content() }

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Page(card: RecapCard, stage: RecapStage, k: Float, finish: @Composable () -> Unit) = when (card.look) {
    RecapCard.Look.cover -> Head(card, stage, k, stage.pick(116, 180, 116), 0.6f)
    RecapCard.Look.fact -> Column(verticalArrangement = Arrangement.spacedBy((28 of k).dp)) {
        Head(card, stage, k, if (RecapCount.counts(card.value ?: "")) stage.pick(84, 140, 96) else stage.pick(58, 96, 68), 0.5f)
        if (card.facts.isNotEmpty()) FlowRow(Modifier.rise(2), Arrangement.spacedBy((32 of k).dp), Arrangement.spacedBy((14 of k).dp)) { for (f in card.facts) Fact(f, 28 of k, 14 of k, counted = true) }
    }
    RecapCard.Look.list -> if (stage.low) Aside({ Head(card, stage, k, 52f, 0.6f, it) }, stage) { Lines(card, k) } else Column(verticalArrangement = Arrangement.spacedBy((24 of k).dp)) {
        Head(card, stage, k, stage.pick(38, 56, 40), 0.25f)
        if (stage.wide) Posters(card, stage, k) else Rows(card, k)
    }
    RecapCard.Look.bars -> if (stage.low) Aside({ Head(card, stage, k, 72f, 0.5f, it) }, stage) { Bars(card, k) } else Column(verticalArrangement = Arrangement.spacedBy((28 of k).dp)) {
        Head(card, stage, k, stage.pick(52, 88, 62), 0.4f)
        Box(Modifier.width(stage.room.width.coerceAtMost(560.dp))) { Bars(card, k) }
    }
    RecapCard.Look.finale -> Finale(card, stage, k, finish)
}

@Composable
private fun Aside(head: @Composable (Dp) -> Unit, stage: RecapStage, rest: @Composable () -> Unit) = Row(horizontalArrangement = Arrangement.spacedBy(32.dp), verticalAlignment = Alignment.Bottom) {
    head(stage.room.width * 0.42f)
    Box(Modifier.weight(1f)) { rest() }
}

/** Мелко — о чём речь, крупно — ответ, под ним — подробность */
@Composable
private fun Head(card: RecapCard, stage: RecapStage, k: Float, base: Float, share: Float, width: Dp = stage.column) = Column(Modifier.width(width), Arrangement.spacedBy((8 of k).dp)) {
    card.top?.let { Txt(it, 16 of k, Medium, Modifier.rise(0), color = Color.text2) }
    card.value?.let { RecapHeadline(it, base * k, width, stage.room.height * share, Modifier.rise(1), counted = true) }
    card.text?.let { Txt(it, 18 of k, modifier = Modifier.rise(2), color = Color.text2) }
}

@Composable
private fun Bars(card: RecapCard, k: Float) = Column(verticalArrangement = Arrangement.spacedBy((16 of k).dp)) {
    for ((i, b) in card.bars.withIndex()) {
        val share = b.share.toFloat().coerceIn(0f, 1f)
        val grown = remember { Animatable(0f) }
        LaunchedEffect(Unit) { grown.animateTo(1f, tween(800, 150 + 80 * i, LinearOutSlowInEasing)) }
        Column(Modifier.rise(i + 2).semantics(mergeDescendants = true) {}, Arrangement.spacedBy((7 of k).dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) { Txt(b.name, 16 of k, Medium, Modifier.weight(1f), color = Color.text1); Txt(b.note, 16 of k, Medium, color = Color.text2) }
            // Самая длинная — светлая, остальные тише
            Box(Modifier.fillMaxWidth().height(5.dp).clip(CircleShape).background(Color.fill2)) {
                Box(Modifier.fillMaxWidth(share).fillMaxHeight().graphicsLayer { transformOrigin = androidx.compose.ui.graphics.TransformOrigin(0f, 0.5f); scaleX = grown.value }.background(if (share >= 1f) Color.text1 else Color.text4, CircleShape))
            }
        }
    }
}

// Тайтлы

@Composable
private fun Rows(card: RecapCard, k: Float) = Column(verticalArrangement = Arrangement.spacedBy((12 of k).dp)) {
    for ((i, x) in card.items.withIndex()) Row(Modifier.fillMaxWidth().rise(i + 2).semantics(mergeDescendants = true) {}, Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Picture(x.poster, 60.dp, Modifier.size((60 of k).dp, (90 of k).dp).clip(RoundedCornerShape(Metrics.radius)))
        Named(x, k)
    }
}
/** То же для телефона на боку: время — справа от названия, иначе пять строк не встают */
@Composable
private fun Lines(card: RecapCard, k: Float) = Column(verticalArrangement = Arrangement.spacedBy((8 of k).dp)) {
    for ((i, x) in card.items.withIndex()) Row(Modifier.fillMaxWidth().rise(i + 2).semantics(mergeDescendants = true) {}, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Picture(x.poster, 32.dp, Modifier.size((32 of k).dp, (48 of k).dp).clip(RoundedCornerShape(4.dp)))
        Txt(x.title, 15 of k, Semi, Modifier.weight(1f), color = Color.text1)
        x.note?.takeIf { it.isNotEmpty() }?.let { Txt(it, 14 of k, color = Color.text2, lines = 1) }
    }
}
@Composable
private fun Posters(card: RecapCard, stage: RecapStage, k: Float) {
    val gap = Metrics.gap * 1.6f
    val n = maxOf(5, card.items.size)
    val w = minOf((stage.room.width - gap * (n - 1)) / n, stage.room.height * 0.52f / 1.5f, 220.dp) * k
    Row(horizontalArrangement = Arrangement.spacedBy(gap)) {
        for ((i, x) in card.items.withIndex()) Column(Modifier.width(w).rise(i + 2).semantics(mergeDescendants = true) {}, Arrangement.spacedBy((10 of k).dp)) {
            Picture(x.poster, w, Modifier.size(w, w * 1.5f).clip(RoundedCornerShape(Metrics.radius)))
            Named(x, k)
        }
    }
}
@Composable
private fun Named(x: RecapCard.Item, k: Float) = Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
    Txt(x.title, 16 of k, Semi, color = Color.text1)
    x.note?.takeIf { it.isNotEmpty() }?.let { Txt(it, 14 of k, color = Color.text2) }
}

// Финал

@Composable
private fun Finale(card: RecapCard, stage: RecapStage, k: Float, finish: @Composable () -> Unit) {
    val base = stage.pick(48, 76, 56)
    val room = stage.room
    val mosaic = @Composable { w: Dp ->
        if (card.items.isNotEmpty()) Mosaic(card.items.size, w, Modifier.rise(2).clearAndSetSemantics { contentDescription = card.items.joinToString { it.title } }) { i, cell ->
            Picture(card.items[i].poster, cell, Modifier.size(cell, cell * 1.5f).clip(RoundedCornerShape(Metrics.radius)))
        }
    }
    if (stage.wide) {
        val gap = if (stage.low) 32.dp else 56.dp
        // Постеры — сколько позволит высота, но не больше половины ширины
        val side = if (card.items.isEmpty()) 0.dp else minOf(room.width * (if (stage.low) 0.4f else 0.48f), mosaicWidth(card.items.size, room.height * 0.94f))
        val left = room.width - side - gap
        Row(horizontalArrangement = Arrangement.spacedBy(gap), verticalAlignment = Alignment.Bottom) {
            Column(Modifier.width(left), Arrangement.spacedBy((28 of k).dp)) { Head(card, stage, k, base, 0.4f, left); Facts(card, 20 of k, 14 of k); Box(Modifier.rise(4)) { finish() } }
            mosaic(side)
        }
    } else Column(verticalArrangement = Arrangement.spacedBy((22 of k).dp)) {
        Head(card, stage, k, base, 0.2f)
        mosaic(room.width * if (k == 1f) 1f else k * 0.94f)
        Facts(card, 18 of k, 13 of k)
        Box(Modifier.rise(4)) { finish() }
    }
}

/** Ширина, при которой мозаика не выше заданного */
private fun mosaicWidth(count: Int, height: Dp) = height * if (count == 5) 1.375f else if (count == 3) 1.015f else 0.667f * count
/** Главный постер крупно, остальные рядом по два: ни один не обрезан. Два и четыре — ровным рядом */
@Composable
private fun Mosaic(count: Int, width: Dp, modifier: Modifier, cell: @Composable (Int, Dp) -> Unit) {
    val gap = width / 44
    if (count == 5 || count == 3) {
        // Высота большого — две малых и зазор между ними
        val columns = count / 2
        val s = (width - gap * (columns + 2f / 3)) / (columns + 2)
        Row(modifier, Arrangement.spacedBy(gap)) {
            cell(0, s * 2 + gap * 2 / 3)
            for (i in 1 until count step 2) Column(verticalArrangement = Arrangement.spacedBy(gap)) { cell(i, s); cell(i + 1, s) }
        }
    } else {
        val w = minOf((width - gap * (count - 1)) / count, width * 0.6f)
        Row(modifier, Arrangement.spacedBy(gap)) { for (i in 0 until count) cell(i, w) }
    }
}

@Composable
private fun Fact(f: RecapCard.Fact, size: Int, name: Int, modifier: Modifier = Modifier, counted: Boolean = false) = Column(modifier.semantics(mergeDescendants = true) {}, Arrangement.spacedBy(2.dp)) {
    if (counted && RecapCount.counts(f.value, bare = true)) Rolling(f.value, onest(size, Semi).copy(color = Color.text1), on = true) else Txt(f.value, size, Semi, color = Color.text1)
    Txt(f.name, name, color = Color.text3)
}
/** Факты в два столбца */
@Composable
private fun Facts(card: RecapCard, size: Int, name: Int) = Column(Modifier.rise(3), Arrangement.spacedBy((size * 0.8f).dp)) {
    for (pair in card.facts.chunked(2)) Row(horizontalArrangement = Arrangement.spacedBy(size.dp)) {
        for (f in pair) Fact(f, size, name, Modifier.weight(1f))
        if (pair.size == 1) Box(Modifier.weight(1f))
    }
}

// Вопрос

/** Сначала угадать: вопрос и варианты. После выбора видно, верно ли, и открывается сама карточка */
@Composable
fun RecapQuestion(guess: RecapCard.Guess, choice: Int?, stage: RecapStage, pick: (Int) -> Unit) = Frame(stage) {
    Fitting(listOf(1f, 0.86f, 0.72f)) { k ->
        val width = if (stage.low) stage.room.width * 0.48f else stage.column
        val line = @Composable { text: String, m: Modifier -> RecapHeadline(text, if (stage.low) 44 * k else stage.pick(40, 64, 46) * k, width, stage.room.height * if (stage.low) 0.9f else 0.45f, m) }
        val first = remember { FocusRequester() }
        if (Metrics.tv) LaunchedEffect(Unit) { delay(150); runCatching { first.requestFocus() } }
        val head = @Composable {
            // Ответ встаёт на место вопроса: ничего не прыгает
            Box(Modifier.width(width).rise(0), Alignment.BottomStart) {
                line(guess.question, if (choice == null) Modifier else Modifier.graphicsLayer { alpha = 0f }.clearAndSetSemantics {})
                if (choice != null) line(verdict(choice == guess.answer), Modifier)
            }
        }
        val options = @Composable {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                for ((i, text) in guess.options.withIndex()) Option(text, if (choice == null) null else i == guess.answer, i == choice, k, Modifier.rise(i + 1).then(if (i == 0) Modifier.focusRequester(first) else Modifier)) { pick(i) }
            }
        }
        if (stage.low) Row(horizontalArrangement = Arrangement.spacedBy(32.dp), verticalAlignment = Alignment.Bottom) { head(); Box(Modifier.weight(1f)) { options() } }
        else Column(verticalArrangement = Arrangement.spacedBy((28 of k).dp)) { head(); Box(Modifier.width(stage.room.width.coerceAtMost(560.dp))) { options() } }
    }
}
/** right: null — ещё не отвечали */
@Composable
private fun Option(text: String, right: Boolean?, chosen: Boolean, k: Float, modifier: Modifier, onClick: () -> Unit) = Press(onClick, modifier.fillMaxWidth(), enabled = right == null, shape = RoundedCornerShape(12.dp)) { focused ->
    val ink = if (focused || right == true) Color.Black else if (right == null) Color.text1 else Color.text3
    CompositionLocalProvider(LocalInk provides ink) {
        Row(
            Modifier.fillMaxWidth().background(if (right == true) Color.text1 else if (focused) Color.Transparent else if (right == null) Color.fill2 else Color.fill1).heightIn(min = maxOf(48, 58 of k).dp).padding(horizontal = 20.dp, vertical = (12 of k).dp),
            Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
        ) {
            Txt(text, 17 of k, Semi, Modifier.weight(1f))
            if (right == true || chosen) Sign(if (right == true) Ic.check else Ic.close, 18.dp)
        }
    }
}
