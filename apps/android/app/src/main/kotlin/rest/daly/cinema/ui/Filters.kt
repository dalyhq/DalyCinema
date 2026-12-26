package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import java.time.LocalDate
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.*

/** Метка: выбранная — светлая с тёмным текстом. Сама она ниже, чем площадка под палец. На телевизоре светлеет та, что в фокусе, а выбранную отмечает галочка */
@Composable
fun Chip(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, on: Boolean = false, icon: Int? = null, tail: Int? = null, label: String? = null, fill: Color = Color.fill1, selected: Boolean? = on, tick: Boolean = true) =
    Press(onClick, modifier, label = label, selected = selected, lit = Lit.Ring, shape = CircleShape, align = Alignment.Center) { focused ->
        val light = focused || on && !Metrics.tv
        Box(Modifier.heightIn(min = if (Metrics.tv) 38.dp else 48.dp), Alignment.Center) {
            CompositionLocalProvider(LocalInk provides if (light) Color.Black else if (fill == Color.Transparent && !on) Color.text2 else Color.text1) {
                Row(Modifier.background(if (light) Color.text1 else if (Metrics.tv) (if (on) Color.fill3 else Color.fill1) else fill, CircleShape).heightIn(min = 38.dp).padding(horizontal = 14.dp), Arrangement.spacedBy(7.dp), Alignment.CenterVertically) {
                    if (icon != null) Sign(icon, 16.dp) else if (Metrics.tv && on && tick) Sign(Ic.check, 14.dp)
                    if (text.isNotEmpty()) Txt(text, 14, Medium, Modifier.widthIn(max = 280.dp), lines = 1)
                    if (tail != null) Sign(tail, 12.dp, alpha = 0.55f)
                }
            }
        }
    }

/** Выбор меткой с меню. `any` — пункт «не выбрано», `face` — что написано на метке, пока так; `label` — вместо выбранного, когда выбрано не одно */
@Composable
fun <V : Any> FilterMenu(name: String, options: List<Pair<V, String>>, value: V?, any: String, face: String = any, label: String? = null, set: (V?) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val shown = label ?: options.firstOrNull { it.first == value }?.second ?: face
    Box {
        Chip(shown, { open = true }, on = value != null || label != null, tail = Ic.down, label = if (shown == name) name else "$name: $shown", selected = null, tick = false)
        Menu(open, { open = false }, listOf(Item(any, on = value == null && label == null) { set(null) }) + options.map { (v, t) -> Item(t, on = v == value) { set(v) } }, name)
    }
}

/** Чем отбирают этот каталог. Старый сервер знает меньше */
suspend fun exploreFields(api: Api, scope: Scope, kinds: Boolean): CatalogFields {
    val anime = api.features?.anime ?: true
    return try { CatalogFields(api.get<ExploreFields>("/api/explore/filters", "section" to scope.name), scope, kinds, anime) } catch (e: ApiError) {
        if (!e.isNotFound) throw e
        CatalogFields(ExploreFields(genres = api.get("/api/explore/genres", "section" to scope.name)), scope, kinds, anime)
    }
}
suspend fun libraryFields(api: Api, scope: Scope, base: String): CatalogFields = try { CatalogFields(api.get<Facets>("/api/titles/facets?$base"), scope) } catch (e: ApiError) {
    if (!e.isNotFound) throw e
    CatalogFields(Facets(genres = api.get<List<Genre>>("/api/genres?$base").map { Facets.Value(it.name, it.name) }), scope)
}

/** Фильтры над сеткой: частое — строкой, остальное — в листе «Фильтры», выбранное — метками, которые снимаются нажатием */
@Composable
fun FilterHead(m: CatalogModel) {
    val app = LocalApp.current
    val f = m.filter
    val fields = m.known(app.shelves.old)
    val chips = f.chips(fields)
    val side = Metrics.pad
    Column(verticalArrangement = Arrangement.spacedBy(if (Metrics.tv) 10.dp else 0.dp)) {
        LazyRow(Modifier.fillMaxWidth().focusRestorer().focusGroup(), contentPadding = PaddingValues(horizontal = side), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            // На телевизоре листа нет: всё, что выбирают пультом, стоит в ряду, и выбранное видно в самих меню
            if (Metrics.tv) {
                if (fields.kinds.isNotEmpty()) item("kind") { KindMenu(m, fields) }
                item("genre") { GenreMenu(m, fields) }
                item("year") { YearMenu(m, app.shelves.old) }
                if (!app.shelves.old) {
                    item("rating") { FilterMenu(L("Оценка"), CatalogFields.ratings.map { it to L("Оценка от\u00A0%@", it) }, f.minRating, L("Любая оценка")) { m.filter = f.copy(minRating = it) } }
                    item("length") { FilterMenu(L("Длина"), fields.lengths.pairs, f.length, L("Любая длина")) { m.filter = f.copy(length = it) } }
                    if (fields.status) item("status") { FilterMenu(L("Выход"), CatalogFields.statuses.pairs, f.status, L("Выходит или\u00A0завершён")) { m.filter = f.copy(status = it) } }
                }
                item("sort") { SortMenu(m) { shown, open -> Chip(shown, open, tail = Ic.down, label = "${L("Порядок")}: $shown", selected = null) } }
                if (chips.isNotEmpty()) item("clear") { Chip(L("Сбросить"), { m.filter = f.cleared }, selected = null) }
            } else {
                if (!app.shelves.old) item("all") {
                    Chip(if (chips.isEmpty()) L("Фильтры") else "${chips.size}", { m.choosing = true }, icon = Ic.sliders, selected = null, label = if (chips.isEmpty()) L("Фильтры") else "${L("Фильтры")}, ${L("выбрано %@", chips.size)}")
                }
                items(chips.size, { "chip/${chips[it].id}" }) { i -> chips[i].let { c -> Chip(c.name, { m.filter = c.without }, Modifier.animateItem(), on = true, tail = Ic.close, label = L("Убрать: %@", c.name), selected = null) } }
                if (f.kind == null && fields.kinds.isNotEmpty()) item("kind") { KindMenu(m, fields) }
                if (f.genres.isEmpty()) item("genre") { GenreMenu(m, fields) }
                if (f.years == null) item("year") { YearMenu(m, app.shelves.old) }
                if (chips.isNotEmpty()) item("clear") { TextButton(L("Сбросить"), { m.filter = f.cleared }, Modifier.padding(horizontal = 6.dp), quiet = true) }
            }
        }
        if (Metrics.tv) { if (chips.isNotEmpty()) Txt((listOfNotNull(m.found?.name) + chips.map { it.name }).joinToString(" · "), 14, modifier = Modifier.padding(horizontal = side), color = Color.text3, lines = 1) }
        else Row(Modifier.fillMaxWidth().padding(horizontal = side), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            m.found?.name?.let { Txt("$it ·", 14, color = Color.text3, lines = 1) }
            SortMenu(m) { shown, open ->
                Press(open, label = "${L("Порядок")}: $shown") { focused -> Row(Modifier.heightIn(min = 48.dp), Arrangement.spacedBy(5.dp), Alignment.CenterVertically) { Txt(shown, 14, color = if (focused) LocalInk.current else Color.text2, lines = 1); Sign(Ic.down, 12.dp, alpha = 0.55f) } }
            }
            Spacer(Modifier.weight(1f))
            m.section?.let { if (chips.isNotEmpty() && app.shelves.list != null) SaveShelf(it, f, f.title(fields), m.shelf?.id) }
        }
    }
}

private val List<CatalogFields.Choice>.pairs get() = map { it.value to it.name }

/** На телефоне ряд тесный: пока не выбрано, на метке только название */
private fun brief(short: String, full: String) = if (Metrics.tv) full else short

@Composable
private fun KindMenu(m: CatalogModel, fields: CatalogFields) {
    FilterMenu(L("Тип"), fields.kinds.pairs, m.filter.kind, L("Фильмы и\u00A0сериалы"), brief(L("Тип"), L("Фильмы и\u00A0сериалы"))) { m.filter = m.filter.copy(kind = it) }
}
/** Снаружи жанр один; несколько и «кроме» — в листе */
@Composable
private fun GenreMenu(m: CatalogModel, fields: CatalogFields) {
    val f = m.filter
    FilterMenu(L("Жанр"), fields.genres.pairs, f.genres.singleOrNull(), L("Все жанры"), brief(L("Жанр"), L("Все жанры")), label = if (f.genres.size > 1) L("Жанры: %@", f.genres.size) else null) { v -> m.filter = f.copy(genres = listOfNotNull(v), without = f.without - listOfNotNull(v).toSet()) }
}
@Composable
private fun YearMenu(m: CatalogModel, old: Boolean) {
    val y = m.filter.years
    val all = remember(old, y) { CatalogFilter.spans(single = old).let { if (y == null || y in it) it else it + y } }
    FilterMenu(L("Год"), all.map { it to Format.years(it) }, y, L("Любой год"), brief(L("Год"), L("Любой год"))) { m.filter = m.filter.copy(years = it) }
}
/** Порядок — не фильтр: «Сбросить» его не трогает */
@Composable
private fun SortMenu(m: CatalogModel, face: @Composable (String, () -> Unit) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val f = m.filter
    Box {
        face(m.sorts.firstOrNull { it.first == f.sort }?.second ?: m.usual) { open = true }
        Menu(open, { open = false }, listOf(Item(m.usual, on = f.sort == null) { m.filter = f.copy(sort = null, order = null) }) + m.sorts.map { (v, t) -> Item(t, on = f.sort == v) { m.filter = f.copy(sort = v, order = null) } }, L("Порядок"))
    }
}

/** Все фильтры каталога. Чего провайдер не умеет, того здесь нет; сетка под листом меняется сразу */
@Composable
fun FilterSheet(m: CatalogModel, fields: CatalogFields, onClose: () -> Unit) = Panel(L("Фильтры"), onClose, full = true, scroll = false) {
    val f = m.filter
    Column(Modifier.fillMaxWidth().weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(bottom = 16.dp), Arrangement.spacedBy(22.dp)) {
        if (fields.kinds.isNotEmpty()) Group(L("Тип")) { One(fields.kinds, f.kind) { m.filter = f.copy(kind = it) } }
        if (fields.genres.isNotEmpty()) Group(L("Жанры")) {
            Wrap { for (g in fields.genres) Chip(g.name, { m.filter = f.toggleGenre(g.value) }, on = g.value in f.genres) }
            Many(L("Кроме"), L("Кроме жанров"), fields.genres, f.without) { m.filter = f.toggleWithout(it) }
        }
        Group(L("Годы")) {
            Row(Modifier, Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
                YearEdge(m, from = true)
                Txt("—", 15, modifier = Modifier.clearAndSetSemantics {}, color = Color.text3)
                YearEdge(m, from = false)
            }
        }
        Group(L("Оценка не\u00A0ниже")) { One(CatalogFields.ratings.map { CatalogFields.Choice(it, it) }, f.minRating) { m.filter = f.copy(minRating = it) } }
        Group(if (fields.episodes) L("Длина серии") else L("Длина")) { One(fields.lengths, f.length) { m.filter = f.copy(length = it) } }
        if (fields.status) Group(L("Выход")) { One(CatalogFields.statuses, f.status) { m.filter = f.copy(status = it) } }
        if (fields.countries.isNotEmpty()) Group(L("Страна")) { FilterMenu(L("Страна"), fields.countries.pairs, f.countries.firstOrNull(), L("Любая страна")) { m.filter = f.copy(countries = listOfNotNull(it)) } }
        if (fields.dubbed) Group(L("Озвучка")) {
            Chip(L("Есть озвучка"), { m.filter = f.copy(dubbed = !f.dubbed) }, on = f.dubbed)
            if (fields.langs.isNotEmpty()) Many(L("Язык озвучки"), L("Язык озвучки"), fields.langs, f.langs) { m.filter = f.copy(langs = CatalogFilter.toggle(f.langs, it)) }
        }
        Group(L("Просмотренное")) { Chip(L("Не\u00A0начинали"), { m.filter = f.copy(unseen = !f.unseen) }, on = f.unseen) }
    }
    Row(Modifier.fillMaxWidth().padding(top = 12.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
        PlayButton(m.found?.show ?: L("Показать"), onClose, Modifier.weight(1f), wide = true)
        if (!f.isEmpty) TextButton(L("Сбросить"), { m.filter = f.cleared }, quiet = true)
    }
}

@Composable
private fun Group(name: String, content: @Composable ColumnScope.() -> Unit) = Column { Txt(name, 15, Semi, Modifier.padding(bottom = 4.dp).semantics { heading() }); content() }
@Composable
private fun Wrap(content: @Composable () -> Unit) = FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) { content() }
/** Одно из нескольких: повторное нажатие снимает */
@Composable
private fun One(all: List<CatalogFields.Choice>, value: String?, set: (String?) -> Unit) = Wrap { for (c in all) Chip(c.name, { set(if (value == c.value) null else c.value) }, on = value == c.value) }
@Composable
private fun Many(name: String, empty: String, all: List<CatalogFields.Choice>, on: List<String>, toggle: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val picked = all.filter { it.value in on }.joinToString(", ") { it.name }
    Box {
        Chip(if (picked.isEmpty()) empty else "$name: $picked", { open = true }, on = picked.isNotEmpty(), tail = Ic.down, selected = null)
        Menu(open, { open = false }, all.map { c -> Item(c.name, on = c.value in on) { toggle(c.value) } }, name, stay = true)
    }
}
@Composable
private fun YearEdge(m: CatalogModel, from: Boolean) {
    val y = m.filter.years
    val all = remember { (LocalDate.now().year downTo 1900).map { it to "$it" } }
    FilterMenu(if (from) L("С") else L("По"), all, if (from) y?.from else y?.to, if (from) L("С\u00A0любого") else L("По\u00A0любой")) { v ->
        // Края не перекрещиваются: второй идёт за первым
        val a = if (from) v else y?.from?.let { if (v != null) minOf(it, v) else it }; val b = if (from) y?.to?.let { if (v != null) maxOf(it, v) else it } else v
        m.filter = m.filter.copy(years = if (a == null && b == null) null else CatalogFilter.Years(a, b))
    }
}
