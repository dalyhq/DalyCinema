package rest.daly.cinema.ui

import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.navigation3.runtime.NavEntry
import androidx.navigation3.runtime.rememberSaveableStateHolderNavEntryDecorator
import androidx.navigation3.ui.NavDisplay
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.delay
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.DiscoverItem
import rest.daly.cinema.core.TitleCard
import rest.daly.cinema.core.Steps

/** Место в стеке экранов. То, что экран загрузил, живёт здесь: вернулись назад — всё на месте */
class Place(val route: Route?) {
    val id = next.incrementAndGet()
    val kept = HashMap<String, Any>()
    val trail = Trail()
    private companion object { val next = AtomicInteger() }
}
/** Раздел со своим стеком экранов; внизу — корень */
class Stack { val places = mutableStateListOf(Place(null))
    fun open(r: Route) { places += Place(r) }
    fun back() { if (places.size > 1) places.removeAt(places.lastIndex) }
    fun home() { while (places.size > 1) places.removeAt(places.lastIndex) }
}

val LocalPlace = staticCompositionLocalOf { Place(null) }
/** Стрелка назад; null — экран корневой */
val LocalBack = compositionLocalOf<(() -> Unit)?> { null }

/** Открыть маршрут в текущем разделе: `val open = LocalOpen.current; open(Route.Friends)` */
class Open(private val run: (Route) -> Unit) {
    operator fun invoke(r: Route) = run(r)
    /** Есть что смотреть — обычная страница, нет — та же страница, пока сервер заводит тайтл */
    operator fun invoke(d: DiscoverItem, releases: Boolean = false) {
        val id = d.titleId
        run(if (d.available && id != null) Route.Title(id, TitleCard(d)) else Route.Missing(d, releases))
    }
}
val LocalOpen = staticCompositionLocalOf { Open {} }

/** Модель экрана: одна, пока экран есть в стеке. `val model = keep { HomeModel() }` */
@Composable
inline fun <reified T : Any> keep(key: String = "", make: () -> T): T = LocalPlace.current.kept.getOrPut("${T::class.java.name}/$key", make) as T

/** Телевизор: куда просить фокус. `screen` стоит на верхнем экране стека, `menu` — на выбранном разделе */
class Doors { val screen = FocusRequester(); val menu = FocusRequester() }
val LocalDoors = staticCompositionLocalOf<Doors?> { null }

/** Телевизор: на чём стоял фокус экрана. Живёт в стеке, поэтому после «назад» та же карточка узнаёт себя и забирает фокус обратно */
class Trail {
    private var last: Any? = null
    private var spot: FocusRequester? = null
    /** Кого ждём после возвращения */
    var wanted: Any? = null
        private set
    fun stood(key: Any, at: FocusRequester) { last = key; spot = at; wanted = null }
    fun recall() { wanted = last }
    /** Вернуться туда же, пока экран не меняли */
    fun back(): Boolean = spot?.let { runCatching { it.requestFocus() }.getOrDefault(false) } ?: false
}
val LocalTrail = staticCompositionLocalOf<Trail?> { null }

/** Телевизор: открывшийся экран забирает фокус себе, а при возврате фокус встаёт туда, откуда ушли */
@Composable
private fun Entrance(place: Place, top: Boolean, content: @Composable () -> Unit) {
    val doors = LocalDoors.current ?: return content()
    var inside by remember { mutableStateOf(false) }
    remember { place.trail.recall() }
    Box(
        Modifier.fillMaxSize().onFocusChanged { inside = it.hasFocus }.then(if (top) Modifier.focusRequester(doors.screen) else Modifier)
            .focusProperties { onEnter = { place.trail.back() } }.focusGroup(),
    ) { CompositionLocalProvider(LocalTrail provides place.trail, content = content) }
    if (top) LaunchedEffect(Unit) {
        // Ждём, пока появится что нажать. Экран мог и сам выбрать, что у него главное.
        // Переход между экранами переставляет содержимое и роняет фокус — поэтому смотрим, пока он не устоится
        var calm = 0
        repeat(20) { n ->
            if (inside) { if (++calm > 4) return@LaunchedEffect }
            else { calm = 0; if (place.trail.wanted == null || n > 3) runCatching { doors.screen.requestFocus() } }
            delay(100)
        }
        if (!inside) runCatching { doors.menu.requestFocus() }
    }
}

/** Стек экранов раздела с жестом «назад» */
@Composable
fun StackView(stack: Stack, root: @Composable () -> Unit) {
    val open = Open(stack::open)
    val states = rememberSaveableStateHolder()
    NavDisplay(
        stack.places, onBack = stack::back, entryDecorators = listOf(rememberSaveableStateHolderNavEntryDecorator(states)),
        transitionSpec = { (slideInHorizontally(tween(260)) { it / 6 } + fadeIn(tween(200))) togetherWith fadeOut(tween(160)) },
        popTransitionSpec = { fadeIn(tween(200)) togetherWith (slideOutHorizontally(tween(220)) { it / 6 } + fadeOut(tween(180))) },
        predictivePopTransitionSpec = { fadeIn(tween(200)) togetherWith (slideOutHorizontally(tween(220)) { it / 6 } + fadeOut(tween(180))) },
    ) { place ->
        NavEntry(place, contentKey = place.id) {
            LaunchedEffect(place) { place.route?.let { Steps.screen(it.kind) } }
            CompositionLocalProvider(LocalPlace provides place, LocalOpen provides open, LocalBack provides if (place.route == null) null else stack::back) {
                Entrance(place, place === stack.places.last()) { if (place.route == null) root() else ScreenOf(place.route) }
            }
        }
    }
}

@Composable
private fun ScreenOf(r: Route) = when (r) {
    is Route.Title -> TitleScreen(r.id, r.card)
    is Route.Missing -> TitleScreen(r.item, r.releases)
    is Route.Explore -> ExploreScreen(r.id, r.title, r.scope)
    is Route.Person -> PersonScreen(r.id, r.name)
    is Route.List -> ListScreen(r.title, r.query)
    Route.Settings -> SettingsScreen()
    is Route.Part -> SettingsPartScreen(r.part)
    Route.Blocked -> BlockedScreen()
    Route.Problem -> ProblemScreen()
    Route.Studios -> StudiosScreen()
    is Route.Own -> OwnShelfScreen(r.shelf)
    Route.Shelves -> ShelvesScreen()
    is Route.Collection -> CollectionScreen(r.id, r.title)
    is Route.Saga -> SagaScreen(r.id, r.name)
    Route.Requests -> RequestsScreen()
    Route.Notices -> NoticesScreen()
    Route.Friends -> FriendsScreen()
    is Route.Friend -> FriendScreen(r.id, r.name)
    is Route.Plugin -> PluginPageScreen(r.id, r.title, r.path)
    Route.Plugins -> MyPluginsScreen()
    is Route.Account -> MyPluginScreen(r.id, r.name)
    Route.PluginCatalog -> PluginCatalogScreen()
    Route.Computers -> ComputersScreen()
    Route.Push -> PushScreen()
    Route.Downloads -> DownloadsScreen()
    Route.Lists -> ListsScreen()
}
