package rest.daly.cinema.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.toRect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import java.text.NumberFormat
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.log10
import kotlin.math.pow
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Lang
import rest.daly.cinema.core.PluginBlock
import rest.daly.cinema.core.PluginForm
import rest.daly.cinema.core.PluginLine
import rest.daly.cinema.core.PluginPlace
import rest.daly.cinema.core.PluginPoint
import rest.daly.cinema.core.PluginPress
import rest.daly.cinema.core.PluginSetting
import rest.daly.cinema.core.PluginStat
import rest.daly.cinema.core.PluginValue

private fun number(n: Double): String = NumberFormat.getNumberInstance(Lang.locale).apply { maximumFractionDigits = 2 }.format(n)

/**
 * Блоки плагина родными средствами: он присылает данные, рисует приложение. `side` — поля слева и справа,
 * `go` — открыть ещё одну страницу, `turn` — сменить место на этой, `typing` — человек что-то пишет.
 */
@Composable
fun PluginBlocks(
    blocks: List<PluginBlock>, side: Dp = Metrics.pad, busy: Boolean = false, typing: (Boolean) -> Unit = {},
    go: (String) -> Unit, turn: (PluginPlace) -> Unit = {}, send: (String, JsonObject) -> Unit = { _, _ -> },
) {
    var asking by remember { mutableStateOf<PluginPress?>(null) }
    val press = { p: PluginPress -> if (p.confirm != null) asking = p else send(p.path, JsonObject(emptyMap())) }
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(24.dp)) {
        for (b in blocks) when (b) {
            is PluginBlock.Unknown -> {}
            is PluginBlock.Cards -> Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                b.title?.let { Head(it, Modifier.padding(horizontal = side)) }
                ShelfRow(pad = side) { items(b.items.size) { PosterCard(b.items[it]) } }
            }
            else -> Box(Modifier.fillMaxWidth().padding(horizontal = side)) { Block(b, busy, typing, press, go, turn, send) }
        }
    }
    asking?.let { p -> Ask(p.confirm.orEmpty(), { asking = null }, answers = listOf(Item(p.label, danger = p.icon == "trash") { send(p.path, JsonObject(emptyMap())) })) }
}

@Composable
private fun Head(text: String, modifier: Modifier = Modifier) = Txt(text, 20, Semi, modifier.semantics { heading() }, color = Color.text1)

@Composable
private fun Block(b: PluginBlock, busy: Boolean, typing: (Boolean) -> Unit, press: (PluginPress) -> Unit, go: (String) -> Unit, turn: (PluginPlace) -> Unit, send: (String, JsonObject) -> Unit) = when (b) {
    is PluginBlock.Heading -> Head(b.text)
    is PluginBlock.Text -> Prose(b.text)
    PluginBlock.Divider -> Hair()
    is PluginBlock.Stats -> Stats(b.items)
    is PluginBlock.Table -> Table(b.columns, b.rows)
    is PluginBlock.Lines -> Column { for (x in b.items) Line(x, press, go) }
    is PluginBlock.Button -> GhostButton(b.press.label, { press(b.press) })
    is PluginBlock.Chart -> Bars(b.title, b.unit, b.points)
    is PluginBlock.Image -> Shot(b.url, b.note)
    is PluginBlock.Progress -> Column(Modifier.widthIn(max = 700.dp).readable(12.dp).semantics(mergeDescendants = true) {}, Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Txt(b.label, 15, modifier = Modifier.weight(1f), color = Color.text1)
            Txt(b.note ?: "${number(b.value)} / ${number(b.max)}", 15, color = Color.text3, digits = true)
        }
        ProgressLine(if (b.max > 0) b.value / b.max else 0.0)
    }
    is PluginBlock.Tabs -> Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(if (Metrics.tv) 4.dp else 22.dp)) {
        for (t in b.items) Press({ if (t.path != b.current) turn(PluginPlace(t.path)) }, selected = t.path == b.current) { focused ->
            Box(Modifier.heightIn(min = 48.dp).padding(horizontal = if (Metrics.tv) 14.dp else 0.dp), Alignment.Center) { Txt(t.title, 15, Semi, color = if (focused) Color.Black else if (t.path == b.current) Color.amber else Color.text1, lines = 1) }
        }
    }
    is PluginBlock.Search -> {
        var text by remember(b.value) { mutableStateOf(b.value) }
        InputField(text, { text = it }, b.label ?: L("Поиск"), Modifier.widthIn(max = 420.dp).onFocusChanged { typing(it.isFocused) }, icon = Ic.search, action = ImeAction.Search) { turn(PluginPlace(b.path, text.trim())) }
    }
    is PluginBlock.Pager -> Row(Modifier.offset(x = (-15).dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        SignButton(Ic.left, L("Назад"), { turn(PluginPlace(b.path, b.q, b.page - 1)) }, side = 48.dp, size = 18.dp, enabled = b.page > 1)
        Txt(L("%@ из\u00A0%@", b.page, b.pages), 14, color = Color.text2, digits = true)
        SignButton(Ic.right, L("Дальше"), { turn(PluginPlace(b.path, b.q, b.page + 1)) }, side = 48.dp, size = 18.dp, enabled = b.page < b.pages)
    }
    is PluginBlock.Form ->
        if (Metrics.tv) Txt(L("Форму удобнее заполнить на\u00A0телефоне или на\u00A0сайте"), 14, modifier = Modifier.readable(12.dp).padding(vertical = 6.dp), color = Color.text3)
        else FormBlock(b, busy, typing) { send(b.path, it) }
    is PluginBlock.Cards, PluginBlock.Unknown -> {}
}

// Текст: из разметки — только то, что бывает внутри строки

private val MARK = Regex("""\[([^\]\n]+)]\(([^)\s]+)\)|\*\*(.+?)\*\*|~~(.+?)~~|`([^`\n]+)`|(?<![\p{L}\p{N}*])\*([^*\n]+)\*|(?<![\p{L}\p{N}_])_([^_\n]+)_(?![\p{L}\p{N}])""")
private fun prose(s: String, open: (String) -> Unit): AnnotatedString = buildAnnotatedString { inline(s, open) }
private fun AnnotatedString.Builder.inline(s: String, open: (String) -> Unit) {
    var at = 0
    for (m in MARK.findAll(s)) {
        append(s.substring(at, m.range.first)); at = m.range.last + 1
        val (words, url, bold, gone, code, slant, slant2) = m.destructured
        when {
            // Ссылки в тексте плагина ведут только на сайты
            url.isNotEmpty() -> if (Metrics.tv || !url.startsWith("https://", true) && !url.startsWith("http://", true)) inline(words, open) else {
                pushLink(LinkAnnotation.Clickable(url, TextLinkStyles(SpanStyle(color = Color.text1, textDecoration = TextDecoration.Underline))) { open(url) })
                inline(words, open); pop()
            }
            bold.isNotEmpty() -> withStyle(SpanStyle(color = Color.text1, fontWeight = Semi)) { inline(bold, open) }
            gone.isNotEmpty() -> withStyle(SpanStyle(textDecoration = TextDecoration.LineThrough)) { inline(gone, open) }
            code.isNotEmpty() -> withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append(code) }
            else -> withStyle(SpanStyle(fontStyle = FontStyle.Italic)) { inline(slant + slant2, open) }
        }
    }
    append(s.substring(at))
}
@Composable
private fun Prose(text: String) {
    val context = LocalContext.current
    BasicText(remember(text) { prose(text) { openPage(context, it) } }, Modifier.widthIn(max = 700.dp).readable(12.dp), style = onest(15, line = 1.5f).copy(color = Color.text2))
}

@Composable
private fun Stats(items: List<PluginStat>) = BoxWithConstraints(Modifier.fillMaxWidth()) {
    val n = ((maxWidth + 20.dp) / 150.dp).toInt().coerceAtLeast(1)
    Column(verticalArrangement = Arrangement.spacedBy(18.dp)) {
        for (row in items.chunked(n)) Row(Modifier.readable(12.dp).fillMaxWidth(), Arrangement.spacedBy(20.dp)) {
            for (x in row) Column(Modifier.weight(1f).semantics(mergeDescendants = true) {}, Arrangement.spacedBy(3.dp)) {
                Txt(x.value, 26, Semi, color = Color.text1, lines = 1)
                Txt(listOfNotNull(x.label, x.note).joinToString(" · "), 13, color = Color.text3)
            }
            repeat(n - row.size) { Box(Modifier.weight(1f)) }
        }
    }
}

/** Таблица: ширину столбцу задаёт самая длинная ячейка, но не больше 220 точек. Не помещается — листается вбок, пультом тоже */
@Composable
private fun Table(columns: List<String>, rows: List<List<String>>) {
    val scroll = rememberScrollState()
    val scope = rememberCoroutineScope()
    val lines = listOf(columns) + rows
    Layout(
        {
            for ((y, r) in lines.withIndex()) for (x in columns.indices) Txt(r.getOrElse(x) { "" }, 14, color = if (y == 0) Color.text3 else Color.text1)
            repeat(rows.size) { Hair() }
        },
        Modifier.onPreviewKeyEvent { e ->
            val way = if (e.key == Key.DirectionRight && scroll.canScrollForward) 1 else if (e.key == Key.DirectionLeft && scroll.canScrollBackward) -1 else 0
            if (way != 0 && e.type == KeyEventType.KeyDown) scope.launch { scroll.animateScrollTo(scroll.value + way * 400) }
            way != 0
        }.readable(12.dp).horizontalScroll(scroll),
    ) { all, _ ->
        val n = columns.size
        val gap = 24.dp.roundToPx(); val air = 10.dp.roundToPx()
        val cells = all.take(n * lines.size).map { it.measure(Constraints(maxWidth = 220.dp.roundToPx())) }
        val wide = (0 until n).map { x -> lines.indices.maxOf { cells[it * n + x].width } }
        val high = lines.indices.map { y -> (0 until n).maxOfOrNull { cells[y * n + it].height } ?: 0 }
        val width = wide.sum() + gap * (n - 1).coerceAtLeast(0)
        val hairs = all.drop(n * lines.size).map { it.measure(Constraints.fixedWidth(width)) }
        layout(width, high.sum() + lines.size * air * 2) {
            var y = 0
            for (l in lines.indices) {
                if (l > 0) hairs[l - 1].place(0, y)
                var x = 0
                for (c in 0 until n) { cells[l * n + c].place(x, y + air); x += wide[c] + gap }
                y += high[l] + air * 2
            }
        }
    }
}

@Composable
private fun Line(x: PluginLine, press: (PluginPress) -> Unit, go: (String) -> Unit) = Column {
    val app = LocalApp.current
    val context = LocalContext.current
    val url = if (Metrics.tv) null else x.link?.let(app::safeLink)
    val path = x.path
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        val inside = @Composable { sign: Int? ->
            Row(Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) { Txt(x.title, 15, Medium); x.note?.let { Txt(it, 13, alpha = 0.56f) } }
                if (sign != null) Sign(sign, 14.dp, alpha = 0.5f)
            }
        }
        if (path != null) Press({ go(path) }, Modifier.weight(1f)) { inside(Ic.right) }
        else if (url != null) Press({ openPage(context, url.toString()) }, Modifier.weight(1f)) { inside(Ic.external) }
        else Box((if (x.buttons.isNullOrEmpty()) Modifier.readable(12.dp) else Modifier).weight(1f)) { inside(null) }
        for (p in x.buttons.orEmpty()) {
            if (p.icon != null) SignButton(pluginSign(p.icon), "${p.label}: ${x.title}", { press(p) }, size = 20.dp, side = 48.dp) else TextButton(p.label, { press(p) })
        }
    }
    Hair()
}

/** Круглые отметки оси: 1, 2 или 5 на степень десяти, не больше трёх промежутков */
private fun step(max: Double): Double {
    if (max <= 0) return 1.0
    val ten = 10.0.pow(floor(log10(max / 3)))
    return listOf(1, 2, 5, 10).map { it * ten }.first { max / it <= 3 }
}
/** Столбцы: один ряд значений, поэтому и цвет один — спокойный; янтарь остаётся прогрессу */
@Composable
private fun Bars(title: String, unit: String?, points: List<PluginPoint>) = Column(Modifier.widthIn(max = 700.dp), Arrangement.spacedBy(14.dp)) {
    Head(title)
    val measure = rememberTextMeasurer()
    val small = onest(11).copy(color = Color.text3)
    val step = step(points.maxOfOrNull { it.value } ?: 0.0)
    val marks = ceil((points.maxOfOrNull { it.value } ?: 0.0) / step).toInt().coerceAtLeast(1)
    val said = points.joinToString(", ") { listOfNotNull(it.label, number(it.value), unit).joinToString(" ") }
    Canvas(Modifier.readable(12.dp).fillMaxWidth().height(170.dp).semantics { contentDescription = "$title. $said" }) {
        val names = (0..marks).map { measure.measure(number(it * step) + if (it == marks && unit != null) "\u00A0$unit" else "", small) }
        val left = names.maxOf { it.size.width } + 8.dp.toPx()
        val line = names[0].size.height
        val top = line / 2f; val bottom = size.height - line - 6.dp.toPx()
        fun y(v: Double) = (bottom - (bottom - top) * v / (marks * step)).toFloat()
        for ((i, n) in names.withIndex()) {
            val at = y(i * step)
            drawLine(Color.hair, Offset(left, at), Offset(size.width, at), 1.dp.toPx())
            drawText(n, topLeft = Offset(left - 8.dp.toPx() - n.size.width, at - line / 2f))
        }
        val slot = (size.width - left) / points.size.coerceAtLeast(1)
        val wide = minOf(slot - 2.dp.toPx(), slot * 0.62f, 44.dp.toPx()).coerceAtLeast(1f)
        val labels = points.map { measure.measure(it.label, small) }
        // Подписи не налезают друг на друга: показываем каждую вторую, третью…
        val every = ceil(((labels.maxOfOrNull { it.size.width } ?: 0) + 6.dp.toPx()) / slot).toInt().coerceAtLeast(1)
        for ((i, p) in points.withIndex()) {
            val mid = left + slot * (i + 0.5f)
            if (p.value > 0) {
                val r = CornerRadius(minOf(4.dp.toPx(), wide / 2, bottom - y(p.value)))
                drawPath(Path().apply { addRoundRect(RoundRect(Size(wide, bottom - y(p.value)).toRect().translate(mid - wide / 2, y(p.value)), topLeft = r, topRight = r)) }, Color.text3.compositeOver(Color.Black))
            }
            if (i % every == 0) drawText(labels[i], topLeft = Offset((mid - labels[i].size.width / 2f).coerceIn(0f, size.width - labels[i].size.width), size.height - line))
        }
    }
}

/** Картинка целиком, в своих пропорциях. Только с нашего сервера: чужой сайт о человеке знать не должен */
@Composable
private fun Shot(path: String, note: String?) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    val api = LocalApp.current.api
    val name = note ?: L("Картинка")
    var shown by remember(path) { mutableStateOf(false) }
    if (path.startsWith("/") && !path.startsWith("//")) Box(Modifier.readable(12.dp).padding(if (Metrics.tv) 6.dp else 0.dp)) {
        AsyncImage(
            api?.image(path, 1280), name, contentScale = ContentScale.Fit, alignment = Alignment.CenterStart, onSuccess = { shown = true },
            modifier = Modifier.widthIn(max = 700.dp).heightIn(max = 460.dp).then(if (shown) Modifier else Modifier.fillMaxWidth().height(200.dp).background(Color.ink2, RoundedCornerShape(10.dp))).clip(RoundedCornerShape(10.dp)),
        )
    }
    if (note != null) Txt(note, 13, color = Color.text3)
}

// Поля

/** Одно поле, как его описал плагин. `kept` — секрет уже сохранён */
@Composable
fun PluginField(field: PluginSetting, value: PluginValue, kept: Boolean = false, modifier: Modifier = Modifier, set: (PluginValue) -> Unit) = Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp)) {
    val typed = field.kind !in listOf("switch", "choice", "secret")
    val hint = field.default?.shown ?: field.note ?: ""
    // У переключателя и выбора пояснение — часть строки, у поля — под ним
    val sub = field.note
    when {
        field.kind == "switch" -> Toggle(field.label, value == PluginValue.Flag(true), sub) { set(PluginValue.Flag(it)) }
        field.kind == "choice" && field.many == true -> {
            val list = (value as? PluginValue.Many)?.value.orEmpty()
            FieldLabel(field.label)
            for (o in field.options.orEmpty()) Toggle(o.label, o.value in list) { on -> set(PluginValue.Many(list.filter { it != o.value } + if (on) listOf(o.value) else emptyList())) }
            if (sub != null) Txt(sub, 13, color = Color.text3)
        }
        field.kind == "choice" ->
            Pick(field.label, value.shown, (if (value.shown.isEmpty()) listOf("" to L("Не выбрано")) else emptyList()) + field.options.orEmpty().map { it.value to it.label }, sub) { set(PluginValue.Text(it)) }
        else -> {
            FieldLabel(field.label)
            val long = field.kind == "list" || field.kind == "text-long"
            InputField(
                value.shown, { set(PluginValue.Text(it)) }, field.label, modifier, hint = if (field.kind == "secret") (if (kept) L("Сохранён, можно заменить") else " ") else hint.ifEmpty { " " }, limit = if (long) 20_000 else 4000,
                lines = if (long) 8 else 1, secret = field.kind == "secret", plain = true, keyboard = if (field.kind == "number") KeyboardType.Decimal else KeyboardType.Text,
            )
            if (sub != null && (sub != hint || !typed)) Txt(sub, 13, color = Color.text3)
        }
    }
}

@Composable
private fun FormBlock(b: PluginBlock.Form, busy: Boolean, typing: (Boolean) -> Unit, send: (JsonObject) -> Unit) {
    var form by remember(b.fields) { mutableStateOf(PluginForm(b.fields)) }
    Column(Modifier.widthIn(max = 520.dp), Arrangement.spacedBy(18.dp)) {
        for (f in form.shown) FieldOf(form, f, typing = typing) { form = it }
        PlayButton(b.submit, { send(form.all) }, busy = busy, enabled = form.shown.all { form.issue(it) == null })
    }
}
/** Поле формы с тем, что в нём не так; пустое не ругаем — ещё не дошли */
@Composable
fun FieldOf(form: PluginForm, f: PluginSetting, kept: List<String> = emptyList(), typing: (Boolean) -> Unit = {}, change: (PluginForm) -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    val v = form.values[f.key] ?: PluginValue.Text("")
    PluginField(f, v, f.key in kept, Modifier.onFocusChanged { typing(it.isFocused) }) { change(form.put(f.key, it)) }
    if (v.shown.isNotEmpty()) form.issue(f, kept)?.let { Txt(it, 13, color = Color.danger) }
}
