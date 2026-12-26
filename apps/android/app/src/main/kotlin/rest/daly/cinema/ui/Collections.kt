package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.act
import rest.daly.cinema.core.*
import rest.daly.cinema.core.Role

/** Правит хозяин, а общую — ещё и администратор */
fun AppModel.edits(c: CollectionCard): Boolean = c.mine || c.shared && me?.roles?.contains(Role.admin) == true
private val CollectionCard.meta get() = Format.titles(count) + if (shared) L(" · общая") else ""

private enum class MyPart { List, Collections; val title get() = if (this == List) L("Мой\u00A0список") else L("Подборки") }

/** Своё: список «посмотреть потом» и подборки */
@Composable
fun MyListScreen() {
    val app = LocalApp.current
    val open = LocalOpen.current
    var part by rememberSaveable { mutableStateOf(MyPart.List) }
    var creating by remember { mutableStateOf(false) }
    val list = keep { TitlesModel("inList=true&sort=added") }
    val sets = keep("collections") { Loader<List<CollectionCard>>() }
    val load: suspend () -> Unit = { sets.load(app) { it.get("/api/collections") } }
    if (part == MyPart.List) list.Live() else Fresh(app.revision, name = "collections") { load() }
    val posters = posterColumns()
    val tiles = gridColumns(if (Metrics.tv) 240.dp else 260.dp)
    Screen(if (Metrics.tv) L("Мой список") else "", bar = false, refresh = { if (part == MyPart.Collections) load() else app.touch() }) {
        item("tabs") {
            if (Metrics.tv) Row(Modifier.padding(horizontal = Metrics.pad).padding(bottom = 16.dp), Arrangement.spacedBy(10.dp)) {
                for (p in MyPart.entries) Chip(if (p == MyPart.List) L("Список") else L("Подборки"), { part = p }, on = p == part)
            } else Row(Modifier.fillMaxWidth().padding(start = Metrics.pad, end = Metrics.edge, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.weight(1f)) { TextTabs(MyPart.entries, { it.title }, part) { part = it } }
                if (part == MyPart.Collections) SignButton(Ic.plus, L("Новая подборка"), { creating = true }, side = 48.dp)
            }
        }
        if (part == MyPart.List) with(list) { content(app, posters) { MessageView(Ic.bookmark, L("Список пуст"), L("Добавляйте сюда то, что хочется посмотреть: кнопка «В список» есть у каждого тайтла")) } }
        else {
            val all = sets.value
            if (all == null) item { sets.error?.let { FailView(it) { app.go { load() } } } ?: LoadingView() }
            else if (all.isEmpty()) item { MessageView(Ic.stack, L("Подборок пока нет"), L("Соберите фильмы и\u00A0сериалы под настроение, для вечера или для семьи."), action = L("Новая подборка")) { creating = true } }
            else posters(all.distinctBy { it.id }, tiles, { it.id }) { x, w -> CollectionTile(x, w) }
        }
    }
    if (creating) CollectionForm(null, { creating = false }) { open(Route.Collection(it.id, it.title)) }
}

@Composable
private fun CollectionTile(card: CollectionCard, width: Dp) {
    val open = LocalOpen.current
    Column(Modifier.width(width), Arrangement.spacedBy(9.dp)) {
        Press({ open(Route.Collection(card.id, card.title)) }, label = "${card.title}, ${card.meta}", lit = Lit.Card, shape = RoundedCornerShape(Metrics.radius)) {
            // Четыре первые афиши в ряд; пустые места видно, что пустые
            Row(Modifier.width(width).background(Color.ink1), Arrangement.spacedBy(2.dp)) {
                val w = (width - 6.dp) / 4
                for (i in 0..3) Box(Modifier.size(w, w * 1.5f).background(Color.ink2)) { card.posters.getOrNull(i)?.let { Picture(it, w, Modifier.fillMaxSize(), symbol = false) } }
            }
        }
        CardText(card.title, card.meta)
    }
}

/** Одна подборка: порядок и правка — у хозяина, общие правит и администратор */
@Composable
fun CollectionScreen(id: String, title: String) {
    val app = LocalApp.current
    val back = LocalBack.current
    val m = keep { Loader<CollectionDetail>() }
    val load: suspend () -> Unit = { m.load(app) { it.get("/api/collections/$id") } }
    val columns = posterColumns()
    var menu by remember { mutableStateOf(false) }
    var ordering by remember { mutableStateOf(false) }
    var editing by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf(false) }
    Fresh(app.revision) { load() }
    val c = m.value
    val editable = c != null && app.edits(c.card)
    val actions = @Composable {
        if (editable) Box {
            SignButton(Ic.more, L("Действия с\u00A0подборкой"), { menu = true }, side = 48.dp)
            Menu(menu, { menu = false }, listOfNotNull(
                // Пультом строку не потащить
                if (Metrics.tv) null else Item(L("Порядок"), Ic.sort, enabled = c.items.size > 1) { ordering = true },
                Item(L("Изменить"), Ic.pencil) { editing = true }, Item(L("Удалить подборку"), Ic.trash, danger = true) { removing = true },
            ), c.card.title)
        }
    }
    Screen(c?.card?.title ?: title, actions = { actions() }, refresh = load) {
        if (c == null) item { m.error?.let { FailView(it) { app.go { load() } } } ?: LoadingView() } else {
            item("note") {
                Row(Modifier.padding(horizontal = Metrics.pad).padding(bottom = 16.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                    Txt("${Format.titles(c.items.size)} · ${if (c.card.shared) L("видна всем") else L("видна только вам")}", 14, color = Color.text3)
                    if (Metrics.tv) actions()
                }
            }
            if (c.items.isEmpty()) item { MessageView(Ic.stack, L("Здесь пока пусто"), if (editable) L("Откройте «…» у\u00A0фильма или сериала и\u00A0выберите «В\u00A0подборку».") else null) }
            posters(c.items.distinctBy { it.id }, columns, { it.id }) { t, w ->
                PosterCard(t, w, onRemove = if (editable) ({
                    m.mutate { it.copy(items = it.items - t) }
                    app.go { app.act { it.call("DELETE", "/api/collections/$id/titles/${t.id}") } }
                }) else null)
            }
        }
    }
    if (c == null) return
    if (ordering) OrderSheet(c, { ordering = false }) { next -> m.mutate { it.copy(items = next) } }
    if (editing) CollectionForm(c.card, { editing = false }) {}
    if (removing) Ask(L("Удалить подборку «%@»?", c.card.title), { removing = false }, L("Фильмы и\u00A0сериалы останутся в\u00A0каталоге."), listOf(
        Item(L("Удалить"), danger = true) { app.go { if (app.act(L("Подборка удалена")) { it.call("DELETE", "/api/collections/$id") }) back?.invoke() } },
    ))
}

/** Порядок: строки переставляют за ручку, а чтение с экрана — действиями */
@Composable
private fun OrderSheet(c: CollectionDetail, onClose: () -> Unit, saved: (List<TitleCard>) -> Unit) = Panel(L("Порядок"), onClose, full = true, scroll = false) {
    val app = LocalApp.current
    val state = rememberLazyListState()
    val scope = rememberCoroutineScope()
    var items by remember { mutableStateOf(c.items.distinctBy { it.id }) }
    var busy by remember { mutableStateOf(false) }
    val order = remember { Reorder(state, scope, { true }, { a, b -> items = items.moved(items.indexOfFirst { it.id == a }, items.indexOfFirst { it.id == b }) }) {} }
    LazyColumn(Modifier.fillMaxWidth().weight(1f, fill = false), state) {
        items(items.size, { items[it].id }) { i ->
            val t = items[i]
            Row(carried(order, t.id).fillMaxWidth().padding(vertical = 5.dp).semantics(mergeDescendants = true) {
                customActions = listOf(CustomAccessibilityAction(L("Поднять выше")) { items = items.moved(i, i - 1); true }, CustomAccessibilityAction(L("Опустить ниже")) { items = items.moved(i, i + 1); true })
            }, Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                Picture(t.poster ?: t.backdrop, 36.dp, Modifier.size(36.dp, 54.dp).clip(RoundedCornerShape(4.dp)))
                Txt(t.title, 15, Medium, Modifier.weight(1f), lines = 2)
                Handle(order, t.id)
            }
        }
    }
    PlayButton(L("Готово"), {
        if (items.map { it.id } == c.items.map { it.id }) onClose() else {
            busy = true
            app.go {
                if (app.act { it.call("PATCH", "/api/collections/${c.card.id}", body("order" to items.map { x -> x.id })) }) { saved(items); onClose() }
                busy = false
            }
        }
    }, Modifier.padding(top = 14.dp), wide = true, busy = busy)
}

/** Название и видимость: новая подборка или правка */
@Composable
private fun CollectionForm(card: CollectionCard?, onClose: () -> Unit, saved: (CollectionCard) -> Unit) = Panel(if (card == null) L("Новая подборка") else L("Изменить подборку"), onClose, full = true) {
    val app = LocalApp.current
    var title by rememberSaveable { mutableStateOf(card?.title.orEmpty()) }
    var shared by rememberSaveable { mutableStateOf(card?.shared == true) }
    var busy by remember { mutableStateOf(false) }
    val typing = remember { FocusRequester() }
    // Показать всем решает только хозяин
    val mine = card?.mine ?: true
    fun save() {
        val api = app.api
        if (title.isBlank() || busy || api == null) return
        busy = true
        app.go {
            val b = if (mine) body("title" to title.trim(), "shared" to shared) else body("title" to title.trim())
            try {
                val c: CollectionCard = if (card != null) api.send("PATCH", "/api/collections/${card.id}", b) else api.send("POST", "/api/collections", b)
                if (card == null) app.say(L("Подборка создана"))
                app.touch()
                onClose()
                saved(c)
            } catch (e: ApiError) { app.handle(e) }
            busy = false
        }
    }
    if (card == null && !Metrics.tv) LaunchedEffect(Unit) { runCatching { typing.requestFocus() } }
    InputField(title, { title = it }, L("Название"), Modifier.focusRequester(typing), onDone = ::save)
    if (mine) Box(Modifier.padding(top = 8.dp)) { Toggle(L("Показывать всем"), shared, L("Менять подборку сможете только вы и\u00A0администратор.")) { shared = it } }
    PlayButton(if (card == null) L("Создать") else L("Сохранить"), ::save, Modifier.padding(top = 16.dp), wide = true, enabled = title.isNotBlank(), busy = busy)
}

/** «В подборку»: отметки против своих подборок и новая прямо здесь */
@Composable
fun CollectSheet(card: TitleCard, onClose: () -> Unit) = Panel(L("В\u00A0подборку"), onClose, full = true) {
    val app = LocalApp.current
    val m = remember { Loader<List<CollectionCard>>() }
    var name by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    val load: suspend () -> Unit = { m.load(app) { it.get("/api/collections", "title" to card.id) } }
    LaunchedEffect(Unit) { load() }
    fun mark(id: String, on: Boolean) = m.mutate { l -> l.map { if (it.id == id) it.copy(has = on, count = it.count + if (on) 1 else -1) else it } }
    suspend fun put(id: String, on: Boolean) = app.act { it.call(if (on) "PUT" else "DELETE", "/api/collections/$id/titles/${card.id}") }
    Txt(card.title, 15, Medium, Modifier.padding(bottom = 8.dp), color = Color.text2)
    val e = m.error
    if (m.value == null) Box(Modifier.fillMaxWidth().padding(20.dp), Alignment.Center) {
        if (e == null) Spin(24.dp) else Column(horizontalAlignment = Alignment.CenterHorizontally) { Txt(e, 14, color = Color.text2, align = TextAlign.Center); TextButton(L("Повторить"), { app.go { load() } }) }
    }
    for (c in m.value.orEmpty().filter(app::edits)) key(c.id) {
        val on = c.has == true
        FormRow(c.title, {
            // Отметка видна сразу, при сбое возвращается
            mark(c.id, !on)
            app.go { if (!put(c.id, !on)) mark(c.id, on) }
        }, sub = c.meta, arrow = false, trailing = { Sign(if (on) Ic.checkCircleFill else Ic.circle, 22.dp, color = if (on && LocalInk.current != Color.Black) Color.amber else LocalInk.current, alpha = if (on) 1f else 0.34f) })
    }
    fun create() {
        val api = app.api
        val clean = name.trim()
        if (clean.isEmpty() || busy || api == null) return
        busy = true
        app.go {
            try {
                val c: CollectionCard = api.send("POST", "/api/collections", body("title" to clean))
                name = ""
                if (put(c.id, true)) app.say(L("«%@» в\u00A0подборке «%@»", card.title, c.title))
            } catch (x: ApiError) { app.handle(x) }
            load()
            busy = false
        }
    }
    Row(Modifier.padding(top = 18.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        InputField(name, { name = it }, L("Новая подборка"), Modifier.weight(1f), onDone = ::create)
        GhostButton(L("Создать"), ::create, enabled = name.isNotBlank(), busy = busy)
    }
}
