package rest.daly.cinema.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.act
import rest.daly.cinema.core.*

private suspend fun AppModel.editShelf(s: OwnShelf, done: String, vararg b: Pair<String, Any?>) = act(done) { it.call("PATCH", "/api/shelves/${s.id}", body(*b)) }
/** Порядок виден сразу, а при сбое возвращается прежний */
private suspend fun AppModel.orderShelves(all: List<OwnShelf>, was: List<OwnShelf>?) { if (!act { it.call("PUT", "/api/shelves/order", body("ids" to all.map { s -> s.id })) }) shelves.list = was }

/** Отбор на экране можно оставить полкой, а у открытой своей полки — поправить */
@Composable
fun SaveShelf(section: Scope, filter: CatalogFilter, name: String, first: String?) {
    val app = LocalApp.current
    var opened by rememberSaveable { mutableStateOf(first) }
    var naming by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    val shelf = app.shelves.list?.firstOrNull { it.id == opened }
    if (shelf == null) TextButton(L("Полка"), { naming = true }, icon = Ic.bookmark)
    else if (shelf.filter != filter) Box {
        TextButton(L("Сохранить"), { menu = true }, icon = Ic.bookmark)
        Menu(menu, { menu = false }, listOf(
            Item(L("Изменить полку «%@»", shelf.title), Ic.check) { app.go { app.editShelf(shelf, L("Полка «%@» изменена", shelf.title), "query" to filter.text) } },
            Item(L("Новая полка"), Ic.bookmark) { naming = true },
        ))
    }
    if (naming) ShelfForm(null, Triple(section, filter, name), { naming = false }) { opened = it.id }
}

/** Название полки: новой — из отбора, своей — другое */
@Composable
private fun ShelfForm(shelf: OwnShelf?, draft: Triple<Scope, CatalogFilter, String>?, onClose: () -> Unit, saved: (OwnShelf) -> Unit = {}) = Panel(if (shelf == null) L("Своя полка") else L("Переименовать"), onClose, full = true) {
    val app = LocalApp.current
    var title by rememberSaveable { mutableStateOf(shelf?.title ?: draft?.third?.take(60).orEmpty()) }
    var home by rememberSaveable { mutableStateOf(shelf?.home == true) }
    var busy by remember { mutableStateOf(false) }
    fun save() {
        val api = app.api
        if (title.isBlank() || busy || api == null) return
        busy = true
        app.go {
            val b = buildMap<String, Any?> {
                put("title", title.trim()); put("home", home)
                draft?.let { (s, f) -> put("section", s.name); put("source", f.source.name); put("query", f.text) }
            }.toList().toTypedArray()
            try {
                val s: OwnShelf = if (shelf != null) api.send("PATCH", "/api/shelves/${shelf.id}", body(*b)) else api.send("POST", "/api/shelves", body(*b))
                app.shelves.refresh(app)
                app.say(L("Полка «%@» сохранена", s.title))
                app.touch()
                onClose()
                saved(s)
            } catch (e: ApiError) { app.handle(e) }
            busy = false
        }
    }
    InputField(title, { title = it }, L("Название полки"), limit = 60, onDone = ::save)
    Box(Modifier.padding(vertical = 8.dp)) { Toggle(L("Показывать и\u00A0на\u00A0главной"), home) { home = it } }
    PlayButton(L("Сохранить"), ::save, Modifier.padding(top = 8.dp), wide = true, enabled = title.isNotBlank(), busy = busy)
}

/** Что можно сделать со своей полкой. `here` — уже на странице этой полки или в списке всех */
@Composable
fun OwnShelfMenu(shelf: OwnShelf, here: Boolean = false, more: List<Item> = emptyList(), removed: () -> Unit = {}) {
    val app = LocalApp.current
    val open = LocalOpen.current
    var menu by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf(false) }
    Box {
        SignButton(Ic.more, L("Действия с\u00A0полкой «%@»", shelf.title), { menu = true }, side = 48.dp, color = Color.text2)
        Menu(menu, { menu = false }, buildList {
            if (!here) add(Item(L("Изменить отбор"), Ic.sliders) { open(Route.Own(shelf)) })
            addAll(more)
            add(Item(L("Переименовать"), Ic.pencil) { renaming = true })
            add(Item(if (shelf.home) L("Убрать с\u00A0главной") else L("Показать на\u00A0главной"), Ic.home) {
                app.go { app.editShelf(shelf, if (shelf.home) L("Полки «%@» на\u00A0главной больше нет", shelf.title) else L("Полка «%@» теперь и\u00A0на\u00A0главной", shelf.title), "home" to !shelf.home) }
            })
            if (!here) add(Item(L("Все мои полки"), Ic.list) { open(Route.Shelves) })
            add(Item(L("Удалить полку"), Ic.trash, danger = true) { removing = true })
        }, shelf.title)
    }
    if (renaming) ShelfForm(shelf, null, { renaming = false })
    if (removing) Ask(L("Удалить полку «%@»?", shelf.title), { removing = false }, L("Сами фильмы и\u00A0сериалы останутся на\u00A0месте."), listOf(
        Item(L("Удалить"), danger = true) { app.go { if (app.act { it.call("DELETE", "/api/shelves/${shelf.id}") }) removed() } },
    ))
}

/** Все свои полки: порядок — за ручку. Новую заводят в каталоге, здесь об этом и сказано */
@Composable
fun ShelvesScreen() {
    val app = LocalApp.current
    val open = LocalOpen.current
    val state = rememberLazyListState()
    val scope = rememberCoroutineScope()
    val all = app.shelves.list.orEmpty()
    var was by remember { mutableStateOf<List<OwnShelf>?>(null) }
    fun shift(from: Int, to: Int) { val before = app.shelves.list; val next = all.moved(from, to); app.shelves.list = next; app.go { app.orderShelves(next, before) } }
    val order = remember {
        Reorder(state, scope, { k -> app.shelves.list.orEmpty().any { it.id == k } }, { a, b ->
            val l = app.shelves.list.orEmpty()
            if (was == null) was = l
            app.shelves.list = l.moved(l.indexOfFirst { it.id == a }, l.indexOfFirst { it.id == b })
        }) { was?.let { w -> was = null; app.go { app.orderShelves(app.shelves.list.orEmpty(), w) } } }
    }
    LaunchedEffect(app.revision) { app.shelves.refresh(app) }
    Screen(L("Мои полки"), column = Metrics.column, state = state) {
        items(all.size, { all[it].id }) { i ->
            val s = all[i]
            Row(carried(order, s.id).fillMaxWidth(), Arrangement.spacedBy(0.dp), Alignment.CenterVertically) {
                if (!Metrics.tv && all.size > 1) Box(Modifier.offset(x = (-14).dp)) { Handle(order, s.id) }
                Press({ open(Route.Own(s)) }, Modifier.weight(1f)) {
                    Column(Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(2.dp, Alignment.CenterVertically)) {
                        Txt(s.title, 16)
                        Txt(listOfNotNull(s.section.title, if (s.source == CatalogFilter.Source.server) L("на\u00A0сервере") else null, if (s.home) L("на\u00A0главной") else null).joinToString(" · "), 13, alpha = 0.6f)
                    }
                }
                OwnShelfMenu(s, here = true, more = listOfNotNull(if (i > 0) Item(L("Поднять выше"), Ic.up) { shift(i, i - 1) } else null, if (i < all.lastIndex) Item(L("Опустить ниже"), Ic.down) { shift(i, i + 1) } else null))
            }
        }
        item("note") { Txt(L("Новая полка — это сохранённый отбор из\u00A0каталога"), 13, modifier = Modifier.padding(top = 14.dp), color = Color.text3) }
    }
}

/** Своя полка целиком: её отбор можно тут же поменять */
@Composable
fun OwnShelfScreen(shelf: OwnShelf) {
    val app = LocalApp.current
    val back = LocalBack.current
    val now = app.shelves.list?.firstOrNull { it.id == shelf.id } ?: shelf
    val m = keep { CatalogModel(shelf.source, "all", shelf.section, shelf) }
    val columns = posterColumns()
    m.Live()
    Screen(now.title, actions = { OwnShelfMenu(now, here = true) { back?.invoke() } }) { with(m) { content(app, columns) } }
}
