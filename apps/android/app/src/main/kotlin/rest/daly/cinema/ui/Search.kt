package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.*

private class SearchModel {
    var text by mutableStateOf("")
    val here = Loader<SearchResult>()
    /** Не на сервере: у каждого вопроса свой ответ */
    var wide by mutableStateOf(Loader<DiscoverResult>())
    var asked = ""
    val genres = Loader<List<Genre>>()
}

@Composable
fun SearchScreen() {
    val app = LocalApp.current
    val m = keep { SearchModel() }
    val state = rememberLazyListState()
    val focus = LocalFocusManager.current
    LaunchedEffect(app.query) { if (app.query.isNotEmpty()) { m.text = app.query; app.query = "" } }
    val clean = m.text.trim()
    val ask: suspend () -> Unit = {
        val q = clean
        m.here.load(app) { it.get("/api/search", "q" to q) }
    }
    val askWide: suspend () -> Unit = {
        val q = clean
        m.wide.load(app) {
            // Старый сервер так искать не умеет
            try { it.get("/api/discover", "q" to q) } catch (e: ApiError) { if (e.isNotFound) DiscoverResult() else throw e }
        }
    }
    LaunchedEffect(clean) {
        if (clean.isEmpty() || clean == m.asked) return@LaunchedEffect
        // Короткая пауза, чтобы не спрашивать сервер на каждую букву
        delay(250)
        m.wide = Loader()
        ask()
        // Описания ищет чужой сервис: ждём, пока закончат печатать
        delay(350)
        askWide()
        m.asked = clean
    }
    Fresh(app.revision) { m.genres.load(app) { it.get("/api/genres") } }
    // Листают — клавиатура больше не нужна
    LaunchedEffect(state.isScrollInProgress) { if (state.isScrollInProgress && !Metrics.tv) focus.clearFocus() }
    val field = @Composable {
        InputField(m.text, { m.text = it }, L("Поиск"), hint = L("Фильм, сериал, актёр"), icon = Ic.search, action = ImeAction.Search, onDone = { focus.clearFocus() }, trailing = if (m.text.isEmpty()) null else ({ SignButton(Ic.close, L("Сбросить"), { m.text = "" }, size = 16.dp, side = 32.dp, color = Color.text2) }))
    }
    val space = LocalSpace.current
    val genres = gridColumns(150.dp)
    Box(Modifier.fillMaxSize()) {
        Screen("", bar = false, state = state) {
            if (Metrics.tv) item("field") { Box(Modifier.padding(horizontal = Metrics.pad).padding(bottom = 22.dp).widthIn(max = 520.dp)) { field() } } else item("top") { Spacer(Modifier.height(64.dp)) }
            val r = m.here.value
            if (clean.isEmpty()) {
                val g = m.genres.value.orEmpty().distinctBy { it.name }
                if (g.isNotEmpty()) item("genres") { Box(Modifier.padding(bottom = 10.dp)) { ShelfHeader(L("Жанры")) } }
                posters(g, genres, { it.name }, Metrics.gap) { x, w -> GenreCell(x, w) }
            } else if (r != null) {
                results(app, r)
                val w = m.wide.value; val e = m.wide.error
                if (w == null || w.items.isNotEmpty()) item("wide") {
                    if (e != null) Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        ShelfHeader(L("Не в\u00A0библиотеке"))
                        Row(Modifier.padding(horizontal = Metrics.pad), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) { Txt(e, 14, modifier = Modifier.weight(1f, fill = false), color = Color.text3); GhostButton(L("Повторить"), { app.go { askWide() } }, compact = true) }
                    } else if (w == null) Box(Modifier.fillMaxWidth().height(if (r.isEmpty) 300.dp else 120.dp), Alignment.Center) { Spin(28.dp) }
                    else Shelf(L("Не в\u00A0библиотеке"), if (r.isEmpty) L("На\u00A0сервере ничего не\u00A0нашлось") else null) { cards(w.items, { it.key }) { DiscoverCard(it) } }
                } else if (r.isEmpty) item("none") { MessageView(Ic.search, L("Ничего не нашлось"), L("Проверьте название или попробуйте оригинальное")) }
            } else item("wait") { m.here.error?.let { MessageView(Ic.noConnection, L("Поиск не ответил"), it, action = L("Повторить")) { app.go { ask() } } } ?: LoadingView() }
        }
        // Поле не уезжает: поправить запрос можно, не листая наверх
        if (!Metrics.tv) Box(Modifier.fillMaxWidth().background(Color.base).statusBarsPadding().padding(horizontal = Metrics.pad, vertical = 8.dp)) { Box(Modifier.widthIn(max = if (space.compact) Dp.Unspecified else 560.dp)) { field() } }
    }
}

private fun LazyListScope.results(app: AppModel, r: SearchResult) {
    fun block(key: String, content: @Composable () -> Unit) = item(key) { Box(Modifier.padding(bottom = if (Metrics.tv) 18.dp else 28.dp)) { content() } }
    if (r.titles.isNotEmpty()) block("titles") { Shelf(L("Фильмы и сериалы")) { cards(r.titles, { it.id }) { PosterCard(it) } } }
    if (r.episodes.isNotEmpty()) block("episodes") {
        Shelf(L("Серии")) {
            cards(r.episodes, { it.id }) { f ->
                val e = f.episode
                MediaCard(e.still, Metrics.still, 16f / 9, app.safe(e).title ?: L("%@ серия", e.number), L("%@ · %@ сезон, %@ серия", f.titleName, e.season, e.number), { app.play(PlaybackRequest(titleId = f.titleId, episodeId = e.id)) }, veiled = app.hides(e)) { PlayMark(null) }
            }
        }
    }
    if (r.people.isNotEmpty()) block("people") { Shelf(L("Люди")) { cards(r.people, { it.id }) { PersonView(it) } } }
}

@Composable
private fun GenreCell(g: Genre, width: Dp) {
    val open = LocalOpen.current
    Press({ open(Route.List(g.name, CatalogFilter.text(mapOf("genre" to g.name)) + "&sort=rating&order=desc")) }, Modifier.width(width), label = "${g.name}, ${Format.titles(g.count)}", lit = Lit.Ring) { focused ->
        CompositionLocalProvider(LocalInk provides if (focused) Color.Black else Color.text1) {
            Row(Modifier.fillMaxWidth().background(if (focused) Color.text1 else Color.fill1).heightIn(min = 50.dp).padding(horizontal = 16.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) { Txt(g.name, 15, Medium, Modifier.weight(1f), lines = 1); Txt("${g.count}", 14, alpha = 0.56f, digits = true) }
        }
    }
}
