package rest.daly.cinema.ui

import android.os.SystemClock
import android.provider.Settings
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.*
import rest.daly.cinema.core.Role

/** Загрузить при открытии и после перемен. Вернулись на экран — всё на месте, и так скоро второй раз не спрашиваем */
@Composable
fun Fresh(vararg keys: Any?, name: String = "", work: suspend () -> Unit) {
    val last = keep("fresh/$name") { arrayOfNulls<Any>(2) }
    LaunchedEffect(*keys) {
        val now = keys.toList(); val at = last[1] as Long?
        if (last[0] == now && at != null && SystemClock.elapsedRealtime() - at < 300_000) return@LaunchedEffect
        work()
        last[0] = now; last[1] = SystemClock.elapsedRealtime()
    }
}

/** Главная из двух половин: всё кино и своё */
class HomeModel {
    private val home = Loader<Home>()
    private val explore = Loader<Explore>()
    private val own = Loader<List<OwnRow>>()
    private var late by mutableStateOf(false)

    /** Половины появляются вместе, но отставшую долго не ждём: одна не должна прятать другую */
    val ready get() = home.settled && explore.settled && own.settled || late && (home.value != null || explore.value != null)
    val slides by derivedStateOf { Slide.all(explore.value, home.value).distinctBy { it.id } }
    val rows by derivedStateOf { HomeRow.mix(explore.value, home.value, own.value) }
    val error get() = home.error
    val recap get() = home.value?.recap
    /** Без ключа TMDB витрина неполная */
    val closed get() = explore.value?.enabled == false

    suspend fun load(app: AppModel) = coroutineScope {
        val timer = launch { delay(2500); late = true }
        listOf(launch { home.load(app) { it.get("/api/home") } }, launch { explore.load(app) { fetch(it, Scope.all) } }, launch { own.load(app) { OwnRow.fetch(it, "home") } }).joinAll()
        timer.cancel()
    }

    companion object {
        suspend fun fetch(api: Api, scope: Scope): Explore = try { api.get("/api/explore", "section" to scope.name) } catch (e: ApiError) {
            // Старый сервер показывает только своё
            if (e.isNotFound) Explore() else throw e
        }
    }
}

@Composable
fun HomeScreen() {
    val app = LocalApp.current
    val model = keep { HomeModel() }
    Fresh(app.revision) { model.load(app) }
    WatchRooms()
    if (Metrics.tv) TvHome(model) else HandHome(model)
}

@Composable
private fun HandHome(model: HomeModel) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val space = LocalSpace.current
    val state = rememberLazyListState()
    val slides = model.slides
    val gap = if (space.compact) 32.dp else 40.dp
    val height = if (space.compact) minOf(space.height * 0.66f, space.width * 1.5f) else minOf(space.height, maxOf(460.dp, space.height * 0.74f))
    val seen by remember { derivedStateOf { state.firstVisibleItemIndex == 0 && state.firstVisibleItemScrollOffset <= (state.layoutInfo.visibleItemsInfo.firstOrNull()?.size ?: 0) / 2 } }
    Screen(
        // Сбоку знак уже есть
        if (space.compact) "" else L("Главная"), under = slides.isNotEmpty(), state = state, refresh = { model.load(app) }, lead = if (space.compact) ({ Logo(17) }) else null,
        actions = {
            NoticeBell()
            // Сбоку точка уже стоит у «Настроек»
            val fresh = app.updates.found.takeIf { space.compact }
            Press({ open(Route.Settings) }, label = listOfNotNull(L("Настройки и\u00A0аккаунт"), fresh?.let { L("Вышла версия %@", it.version) }).joinToString(". "), shape = CircleShape, lit = Lit.Ring, align = Alignment.Center) { Box(Modifier.size(48.dp), Alignment.Center) { Avatar(app.me?.name.orEmpty(), app.me?.avatarUrl, 30.dp); if (fresh != null) Dot(modifier = Modifier.align(Alignment.TopEnd).padding(top = 8.dp, end = 8.dp)) } }
        },
    ) {
        if (!model.ready) item { LoadingView(Modifier.height(space.height * 0.8f)) }
        else if (slides.isEmpty() && model.rows.isEmpty()) item { HomeState(model, space.height * 0.8f) }
        else {
            if (slides.isNotEmpty()) item("billboard") { Box(Modifier.padding(bottom = gap - 20.dp)) { Billboard(slides, height, seen) } }
            feed(model, app, gap)
        }
    }
}

/** Всё под витриной */
private fun LazyListScope.feed(model: HomeModel, app: AppModel, gap: Dp, onFocus: BackdropFocus? = null) {
    val compact: @Composable () -> Boolean = { LocalSpace.current.compact }
    model.recap?.takeIf { it.year !in app.recapped }?.let { r -> item("recap") { Box(Modifier.padding(bottom = gap).animateItem()) { RecapInviteCard(r, compact(), onFocus) } } }
    if (app.rooms.isNotEmpty()) item("rooms") { Box(Modifier.padding(bottom = gap).animateItem()) { RoomShelf(onFocus) } }
    rows(model.rows, Scope.all, gap, onFocus)
    if (model.closed && app.addsKey) item("note") { ExploreNote() }
}

/** Пусто или не загрузилось */
@Composable
private fun HomeState(model: HomeModel, height: Dp) {
    val app = LocalApp.current
    val e = model.error
    Column(Modifier.fillMaxWidth().heightIn(min = height), Arrangement.Center) {
        if (e != null) FailView(e) { app.go { model.load(app) } } else {
            MessageView(Ic.films, L("В зале пока пусто"), L("Добавьте папку с видео в настройках сервера на сайте — после сканирования всё появится здесь"))
            if (model.closed && app.addsKey) ExploreNote()
        }
    }
}

/** Витрина во весь экран, под ней полки; фон — кадр витрины или той карточки, на которой остановился фокус */
@Composable
private fun TvHome(model: HomeModel) {
    val app = LocalApp.current
    val space = LocalSpace.current
    val state = rememberLazyListState()
    val slides = model.slides
    var at by rememberSaveable { mutableStateOf<String?>(null) }
    // Листали сами: витрина остаётся на выбранном кадре
    var picked by rememberSaveable { mutableStateOf(false) }
    var hero by remember { mutableStateOf(false) }
    // Фокус на полках, а не на витрине
    var below by rememberSaveable { mutableStateOf(false) }
    var focused by rememberSaveable { mutableStateOf<String?>(null) }
    // Фон меняется не на каждый шаг фокуса, а когда на карточке остановились
    var shown by rememberSaveable { mutableStateOf<String?>(null) }
    val index = slides.indexOfFirst { it.id == at }.coerceAtLeast(0)
    val slide = slides.getOrNull(index)
    // Под пальцем кадр не меняется: листается сама, только пока фокус в меню
    val rolling = slides.size > 1 && !picked && !below && !hero && !app.playerVisible && !stillMotion()
    fun go(n: Int) { at = slides[(n + slides.size) % slides.size].id }
    LaunchedEffect(focused) { delay(280); shown = focused }
    LaunchedEffect(slide?.id, rolling) { if (rolling) { delay(9000); go(index + 1) } }
    LaunchedEffect(hero) { if (hero) { below = false; focused = null; state.animateScrollToItem(0) } }
    val onFocus: BackdropFocus = { below = true; focused = it }
    Box(Modifier.fillMaxSize()) {
        Backdrop((if (below) shown else null) ?: slide?.card?.backdrop, if (below) 0.5f else 0f)
        if (!model.ready) LoadingView(Modifier.fillMaxSize()) else if (slides.isEmpty() && model.rows.isEmpty()) HomeState(model, space.height)
        else LazyColumn(Modifier.fillMaxSize(), state, PaddingValues(top = if (slides.isEmpty()) 32.dp else 0.dp, bottom = 40.dp)) {
            if (slide != null) item("spot") {
                Column(Modifier.height(space.height * 0.72f).padding(horizontal = Metrics.pad).padding(bottom = 20.dp).onFocusChanged { hero = it.hasFocus }, Arrangement.Bottom) {
                    Crossfade(slide, Modifier.widthIn(max = 560.dp), tween(300), label = "") { s -> Column(verticalArrangement = Arrangement.spacedBy(10.dp)) { SlideText(s, 38, logoSpace(space)) } }
                    SlideActions(slide, Modifier.padding(top = 18.dp).focusRestorer().focusGroup()) {
                        if (slides.size > 1) {
                            Spacer(Modifier.weight(1f))
                            SignButton(Ic.left, L("Предыдущий кадр"), { picked = true; go(index - 1) }, size = 18.dp, color = Color.text2)
                            SlideDots(slides.size, index)
                            SignButton(Ic.right, L("Следующий кадр"), { picked = true; go(index + 1) }, size = 18.dp, color = Color.text2)
                        }
                    }
                }
            }
            feed(model, app, 18.dp, onFocus)
        }
    }
}

/** Сказать о ключе есть смысл только тому, кто может его добавить */
val AppModel.addsKey: Boolean get() = me?.let { Role.admin in it.roles && it.has(Features::catalogs) } == true
@Composable
fun ExploreNote() {
    val app = LocalApp.current
    val uri = LocalUriHandler.current
    Column(Modifier.padding(horizontal = Metrics.pad)) {
        Txt(L("Без ключа TMDB здесь видно не\u00A0всё кино."), 14, color = Color.text3)
        if (Metrics.tv) Txt(L("Добавьте его в\u00A0админке на\u00A0сайте"), 14, color = Color.text3)
        else app.api?.resolve("/admin/system")?.let { TextButton(L("Добавить ключ"), { runCatching { uri.openUri(it.toString()) } }) }
    }
}
