package rest.daly.cinema.ui

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.*

/** Каталог с отбором: «всё кино» или свой сервер. Для полки витрины — её `id`, для своей полки — она сама */
class CatalogModel(private val source: CatalogFilter.Source, private val id: String, val scope: Scope, val shelf: OwnShelf? = null) {
    var filter by mutableStateOf(shelf?.filter ?: CatalogFilter(source))
    var choosing by mutableStateOf(false)
    val fields = Loader<CatalogFields>()
    val wide = Pager<DiscoverItem> { it.key }
    val mine = Pager<TitleCard> { it.id }
    private val all get() = source == CatalogFilter.Source.all

    val found get() = if (all) wide.found else mine.found
    val title get() = wide.title
    /** Собранное под человека сервер не фильтрует */
    val personal get() = all && CatalogFilter.personal(id)
    /** Раздел, где отбор можно оставить полкой */
    val section get() = scope.takeIf { it != Scope.all && id == "all" }
    /** Порядок, который действует, пока другой не выбран: у полки он свой, у каталога — сначала популярное */
    val usual get() = if (!all) L("Сначала новые") else if (id == "all") L("Сначала популярные") else L("По умолчанию")
    val sorts get() = if (!all) listOf("title" to L("По названию"), "year" to L("По году"), "rating" to L("По оценке"))
        else (if (id == "all") emptyList() else listOf("popular" to L("Сначала популярные"))) + listOf("rating" to L("По оценке"), "new" to L("Сначала новые"))
    fun known(old: Boolean) = (fields.value ?: CatalogFields()).let { if (!all && old) it.copy(dubbed = false) else it }

    private val base get() = when (scope) { Scope.movies -> "kind=movie&anime=false"; Scope.series -> "kind=series&anime=false"; Scope.anime -> "anime=true"; Scope.all -> "" }
    private fun query(old: Boolean) = if (personal) "" else if (all) CatalogFilter.text(filter.query(old)) else
        "$base&" + CatalogFilter.text(filter.query(old) + mapOf("sort" to (filter.sort ?: "added"), "order" to (filter.order ?: if (filter.sort == "title") "asc" else "desc")))

    /** Загрузка идёт, пока каталог на экране */
    @Composable
    fun Live() {
        val app = LocalApp.current
        val q = query(app.shelves.old)
        if (!personal) {
            Fresh(app.revision, name = "own-shelves") { app.shelves.refresh(app) }
            LaunchedEffect(Unit) { if (fields.value == null) fields.load(app) { if (all) exploreFields(it, scope, CatalogFilter.anyKind(id, scope)) else libraryFields(it, scope, base) } }
        }
        // Лист открывают и из шапки, когда до самих фильтров ещё не долистали
        if (choosing) FilterSheet(this, known(app.shelves.old)) { choosing = false }
        // О просмотренном витрина ничего не знает: отметки её не меняют
        LaunchedEffect(q, if (all) 0 else app.revision) { load(app, q) }
    }
    private suspend fun load(app: AppModel, q: String) {
        if (all) wide.load(app, q, 0) { api, at ->
            val p: ExplorePage = api.get("/api/explore/$id?$q", "section" to scope.name, "page" to (at ?: "1"))
            Chunk(p.items, if (p.page < p.pages) "${p.page + 1}" else null, p.title, if (p.pages <= 1) Found(p.items.size, true) else p.total?.let { Found(it, false) })
        } else mine.load(app, q, app.revision) { api, at -> titles(api, q, at) }
    }
    fun again(app: AppModel) { app.go { load(app, query(app.shelves.old)) } }

    /** Фильтры и сетка */
    fun LazyListScope.content(app: AppModel, columns: Columns) {
        // На пустом сервере отбирать не из чего
        val bare = filter.isEmpty && (if (all) wide.run { loaded && items.isEmpty() } else mine.run { loaded && items.isEmpty() })
        if (!personal && !bare) item("filters") { Box(Modifier.padding(bottom = if (Metrics.tv) 14.dp else 8.dp)) { FilterHead(this@CatalogModel) } }
        if (all) grid(app, wide, columns, { again(app) }, { NothingFound(!filter.isEmpty) }) { x, w -> DiscoverCard(x, w, telling = id == "anime-season") }
        else grid(app, mine, columns, { again(app) }, { if (filter.isEmpty) MessageView(Ic.films, L("Здесь пока пусто"), L("Когда на сервере появятся видео, они окажутся здесь")) else NothingFound(true) }) { x, w -> PosterCard(x, w) }
    }

    companion object {
        /** Тайтлы сервера по запросу GET /api/titles */
        suspend fun titles(api: Api, query: String, at: String?): Chunk<TitleCard> {
            val p: Page<TitleCard> = api.get("/api/titles?$query", "cursor" to at, "limit" to 60)
            return Chunk(p.items, p.nextCursor, found = p.total?.let { Found(it, true) })
        }
    }
}

/** «Сбросить» и сами метки — прямо над этим местом */
@Composable
fun NothingFound(filtered: Boolean) = MessageView(Ic.search, L("Ничего не нашлось"), if (filtered) L("Уберите один из\u00A0фильтров: они действуют все вместе.") else null)

/** Тайтлы сервера без отбора: жанр, полка сервера, «Мой список» */
class TitlesModel(private val query: String) {
    val pager = Pager<TitleCard> { it.id }
    @Composable
    fun Live() { val app = LocalApp.current; LaunchedEffect(app.revision) { load(app) } }
    private suspend fun load(app: AppModel) = pager.load(app, query, app.revision) { api, at -> CatalogModel.titles(api, query, at) }
    fun LazyListScope.content(app: AppModel, columns: Columns, empty: @Composable () -> Unit) = grid(app, pager, columns, { app.go { load(app) } }, empty) { x, w -> PosterCard(x, w) }
}

// Разделы

/** Раздел «Фильмы», «Сериалы», «Аниме»: всё кино, рядом — только то, что на сервере */
class SectionModel(val scope: Scope) {
    val explore = Loader<Explore>()
    val mine = Loader<List<MyShow>>()
    val own = Loader<List<OwnRow>>()
    val dubs = Loader<MyDubs>()
    private var late by mutableStateOf(false)
    var server by mutableStateOf(false)
    val library = CatalogModel(CatalogFilter.Source.server, "all", scope)
    val whole = CatalogModel(CatalogFilter.Source.all, "all", scope)

    /** Без ключа TMDB показать нечего, кроме своего */
    val closed get() = explore.value?.let { !it.enabled && it.shelves.isEmpty() } ?: false
    val catalog get() = if (closed || server) library else whole
    val filtered get() = !Metrics.tv && !catalog.filter.isEmpty
    /** Полки и каталог появляются вместе: иначе полки сдвинули бы то, на что уже смотрят */
    val ready get() = explore.settled && (own.settled || late) && (scope != Scope.series || mine.settled)
    val rows by derivedStateOf { if (closed || server) HomeRow.mix(null, null, own.value?.filter { it.shelf.source == CatalogFilter.Source.server }) else HomeRow.mix(explore.value, null, own.value) }
    /** Без внешнего каталога и своих полок фильтры и так сразу под шапкой: строка стояла бы пустой */
    val headed get() = Metrics.tv || !closed || rows.isNotEmpty()

    suspend fun load(app: AppModel) = coroutineScope {
        val timer = launch { delay(1500); late = true }
        listOfNotNull(
            launch { explore.load(app) { HomeModel.fetch(it, scope) } }, launch { own.load(app) { OwnRow.fetch(it, scope.name) } },
            if (scope == Scope.series) launch { mine.load(app) { myShows(it, scope) } } else null, if (scope == Scope.anime && dubs.value == null) launch { dubs.load(app) { it.get("/api/anime/dubs") } } else null,
        ).joinAll()
        timer.cancel()
    }
}

@Composable
fun SectionScreen(scope: Scope) = Section(scope, null)

/** Вкладка «Каталог» на телефоне: фильмы, сериалы и аниме в одном месте */
@Composable
fun LibraryScreen() {
    val app = LocalApp.current
    val all = listOfNotNull(Scope.movies, Scope.series, Scope.anime.takeIf { app.me?.has(Features::anime) != false })
    var part by rememberSaveable { mutableStateOf(Scope.movies) }
    val states = rememberSaveableStateHolder()
    // У каждой части своя прокрутка
    states.SaveableStateProvider(part.name) { Section(part) { TextTabs(all, { it.title }, part) { part = it } } }
}

/** `tabs` — вместо шапки: разделы и есть заголовок */
@Composable
private fun Section(scope: Scope, tabs: (@Composable () -> Unit)?) {
    val app = LocalApp.current
    val m = keep(scope.name) { SectionModel(scope) }
    val columns = posterColumns()
    val state = rememberLazyListState()
    val gap = if (Metrics.tv) 18.dp else 28.dp
    Fresh(app.revision, name = scope.name) { m.load(app) }
    if (m.ready) key(m.catalog) { m.catalog.Live() }
    // Отобранное встаёт сразу под шапку, на место полок
    var was by remember { mutableStateOf(m.filtered) }
    LaunchedEffect(m.filtered) { if (was != m.filtered) { was = m.filtered; state.scrollToItem(0) } }
    Screen(scope.title, bar = tabs == null, state = state, refresh = { m.load(app) }) {
        if (tabs != null) item("tabs") { Box(Modifier.padding(horizontal = Metrics.pad)) { tabs() } }
        if (m.headed) item("head") { SectionHead(m, app) }
        if (m.explore.value?.enabled == false && app.addsKey) item("note") { Box(Modifier.padding(bottom = 12.dp)) { ExploreNote() } }
        m.dubs.value?.suggest?.let { if (m.ready && !m.filtered) item("dub") { Box(Modifier.padding(bottom = gap - 8.dp)) { DubAsk(m.dubs, it) } } }
        if (!m.ready) item("wait") { LoadingView(Modifier.height(400.dp)) } else {
            if (!m.filtered) {
                m.mine.value?.takeIf { it.isNotEmpty() && !m.server }?.let { item("shows") { Box(Modifier.padding(bottom = gap)) { MyShowsRow(it) } } }
                rows(m.rows, scope, gap)
                if (!m.closed && !m.server) item("whole") { Box(Modifier.padding(bottom = if (Metrics.tv) 10.dp else 4.dp)) { ShelfHeader(L("Весь каталог")) } }
            }
            with(m.catalog) { content(app, columns) }
        }
    }
}

@Composable
private fun SectionHead(m: SectionModel, app: AppModel) = Row(Modifier.fillMaxWidth().padding(start = Metrics.pad, end = if (Metrics.tv) Metrics.pad else Metrics.edge, bottom = if (Metrics.tv) 16.dp else 12.dp), Arrangement.spacedBy(if (Metrics.tv) 10.dp else 4.dp), Alignment.CenterVertically) {
    if (m.explore.settled && !m.closed) for ((name, on) in listOf(L("Всё") to false, L("На\u00A0сервере") to true)) Chip(name, { if (m.server != on) { m.catalog.run { filter = filter.cleared }; m.server = on } }, on = m.server == on, fill = Color.Transparent)
    // Рядом с разделами и вместе с ними: у дальнего края пульт её не найдёт, а появись она первой — забрала бы фокус себе
    if (Metrics.tv && m.scope == Scope.anime && m.explore.settled) DubsButton()
    Spacer(Modifier.weight(1f))
    // Сам каталог ниже полок, а отобрать можно не листая до него
    if (!Metrics.tv && m.ready && m.rows.isNotEmpty() && !app.shelves.old && !m.filtered) SignButton(Ic.sliders, L("Подобрать по\u00A0фильтрам"), { m.catalog.choosing = true }, side = 48.dp)
}

/** Разделы экрана крупным текстом: они и есть его заголовок */
@Composable
fun <T> TextTabs(all: List<T>, name: (T) -> String, now: T, pick: (T) -> Unit) = Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(20.dp), Alignment.CenterVertically) {
    for (x in all) Press({ pick(x) }, selected = x == now, role = Role.Tab) { focused -> Box(Modifier.heightIn(min = 48.dp), Alignment.Center) { Txt(name(x), if (LocalSpace.current.width < 380.dp) 22 else 24, Bold, color = if (focused) LocalInk.current else if (x == now) Color.text1 else Color.text4, lines = 1) } }
}

// Отдельные страницы

/** Полка целиком или всё от одной студии */
@Composable
fun ExploreScreen(id: String, title: String, scope: Scope) {
    val app = LocalApp.current
    val m = keep { CatalogModel(CatalogFilter.Source.all, id, scope) }
    val columns = posterColumns()
    m.Live()
    Screen(title.ifEmpty { m.title.orEmpty() }) { with(m) { content(app, columns) } }
}

@Composable
fun ListScreen(title: String, query: String) {
    val app = LocalApp.current
    val m = keep { TitlesModel(query) }
    val columns = posterColumns()
    m.Live()
    Screen(title) { with(m) { content(app, columns) { MessageView(Ic.films, L("Здесь пока пусто"), L("Когда на сервере появятся видео, они окажутся здесь")) } } }
}

@Composable
fun PersonScreen(id: String, name: String) {
    val app = LocalApp.current
    val m = keep { Loader<PersonDetail>() }
    val load: suspend () -> Unit = { m.load(app) { it.get("/api/people/$id") } }
    val columns = posterColumns()
    Fresh(app.revision) { load() }
    val p = m.value
    // Имя уже стоит рядом с портретом: в шапку оно переходит, когда портрет уехал
    Screen(p?.name ?: name, under = p != null) {
        if (p == null) item { m.error?.let { e -> FailView(e) { app.go { load() } } } ?: LoadingView() } else {
            item("head") {
                Row(Modifier.padding(start = Metrics.pad, end = Metrics.pad, top = if (Metrics.tv) 32.dp else barTop() + 8.dp, bottom = 28.dp), Arrangement.spacedBy(20.dp)) {
                    val side = if (LocalSpace.current.compact) 104.dp else 128.dp
                    if (p.photo != null) Picture(p.photo, side, Modifier.size(side).clip(CircleShape)) else Avatar(p.name, null, side)
                    Column(Modifier.weight(1f).heightIn(min = side).widthIn(max = Metrics.column), Arrangement.spacedBy(8.dp, if (p.bio == null) Alignment.CenterVertically else Alignment.Top)) { Heading(p.name, 28); p.bio?.let { Overview(it, 15, 6) } }
                }
            }
            if (p.titles.isNotEmpty()) item("here") { Box(Modifier.padding(bottom = 14.dp)) { ShelfHeader(L("На сервере")) } }
            posters(p.titles.distinctBy { it.id }, columns, { it.id }) { x, w -> PosterCard(x, w) }
        }
    }
}
