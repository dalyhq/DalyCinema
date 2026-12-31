package rest.daly.cinema.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.withResumed
import kotlinx.coroutines.delay
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.Features
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Scope
import rest.daly.cinema.core.Steps
import rest.daly.cinema.player.PlayerScreen

enum class Tab(val word: String, val icon: Int, val iconOn: Int) {
    Home("Главная", Ic.home, Ic.homeFill), Library("Каталог", Ic.grid, Ic.gridFill), Movies("Фильмы", Ic.film, Ic.filmFill), Series("Сериалы", Ic.tv, Ic.tvFill), Anime("Аниме", Ic.sparkle, Ic.sparkleFill),
    List("Мой список", Ic.bookmark, Ic.bookmarkFill), Downloads("Загрузки", Ic.download, Ic.downloadFill), Search("Поиск", Ic.search, Ic.searchFill),
    Friends("Друзья", Ic.people, Ic.peopleFill), Requests("Заявки", Ic.hand, Ic.handFill), Settings("Настройки", Ic.gear, Ic.gearFill),
}

/** `start` — для проверок: сразу нужная вкладка и экран */
@Composable
fun Root(app: AppModel, tab: Tab? = null, start: Route? = null) = CompositionLocalProvider(LocalApp provides app) {
    Theme {
        BoxWithConstraints(Modifier.fillMaxSize().background(Color.base)) {
            Metrics.wide = maxWidth >= 600.dp
            CompositionLocalProvider(LocalSpace provides Space(maxWidth, maxHeight)) {
                // Сменился язык — всё строится заново
                key(app.lang) { if (app.me != null) Tabs(tab, start) else Gate() }
                val p = app.player
                AnimatedVisibility(app.playerVisible && p != null && !app.hall, enter = fadeIn(), exit = fadeOut()) { if (p != null) PlayerScreen(p) }
                Sheets()
                ToastLine(Modifier.align(Alignment.BottomCenter))
            }
        }
    }
    val owner = LocalLifecycleOwner.current
    val here = LocalContext.current
    LaunchedEffect(app.updates.ask, app.playerVisible) { if (app.updates.ask != null && !app.playerVisible) { owner.lifecycle.withResumed {}; app.updates.confirm(here) } }
    LaunchedEffect(app.me?.id) {
        if (app.me == null) return@LaunchedEffect
        app.push.start()
        owner.repeatOnLifecycle(Lifecycle.State.RESUMED) { while (true) { app.go { app.updates.check() }; app.inbox.refresh(app); delay(60_000) } }
    }
}

@Composable
private fun Sheets() {
    val app = LocalApp.current
    if (app.me == null) return
    app.glancing?.let { g -> CompositionLocalProvider(LocalOpen provides g.open) { GlanceSheet(g) { app.glancing = null } } }
    app.downloads.asking?.let { DownloadSheet(it) { app.downloads.asking = null } }
    app.collecting?.let { CollectSheet(it) { app.collecting = null } }
    app.advising?.let { AdviseSheet(it) { app.advising = null } }
    app.recalling?.let { RecallSheet(it) { app.recalling = null } }
    app.recapping?.let { RecapScreen(it) { app.recapping = null } }
}

@Composable
private fun ToastLine(modifier: Modifier) {
    val t = LocalApp.current.toast
    AnimatedVisibility(t != null, modifier.navigationBarsPadding().padding(bottom = if (Metrics.tv) 40.dp else 80.dp, start = 16.dp, end = 16.dp), enter = fadeIn() + slideInVertically { it / 2 }, exit = fadeOut()) {
        val text = remember { t?.text ?: "" }
        Txt(t?.text ?: text, 14, Medium, Modifier.background(Color.Black, RoundedCornerShape(10.dp)).border(1.dp, Color.line, RoundedCornerShape(10.dp)).padding(horizontal = 18.dp, vertical = 12.dp), color = Color.text1)
    }
}

/** Телефон — четыре вкладки внизу, планшет и телевизор — разделы сбоку */
@Composable
private fun Tabs(first: Tab?, start: Route?) {
    val app = LocalApp.current
    val space = LocalSpace.current
    // На боку телефон низкий: строка вкладок снизу съела бы пятую часть экрана
    val rail = !space.compact || Metrics.tv
    val stacks = remember { Tab.entries.associateWith { Stack() } }
    var now by remember { mutableStateOf(first ?: Tab.Home) }
    LaunchedEffect(now) { Steps.screen(Steps.word(now.name)) }
    val states = rememberSaveableStateHolder()
    val me = app.me ?: return
    val all = buildList {
        add(Tab.Home)
        if (rail) { add(Tab.Movies); add(Tab.Series); if (me.has(Features::anime)) add(Tab.Anime) } else add(Tab.Library)
        add(Tab.List)
        // Пока ничего не скачано, лишней вкладки нет: на экран ведут и настройки
        if (!Metrics.tv && app.downloads.items.isNotEmpty()) add(Tab.Downloads)
        if (rail) { add(Tab.Friends); if (me.usesRequests) add(Tab.Requests) }
        add(Tab.Search)
        if (rail) add(Tab.Settings)
    }
    // Окно могут сузить: у скрытой вкладки есть замена
    val shown = if (now in all) now else if (rail) Tab.Movies.takeIf { now == Tab.Library } ?: Tab.Home else if (now in listOf(Tab.Movies, Tab.Series, Tab.Anime)) Tab.Library else Tab.Home
    LaunchedEffect(Unit) { if (start != null) stacks.getValue(shown).open(start) }
    LaunchedEffect(app.jump) { app.jump?.let { now = Tab.Home; stacks.getValue(Tab.Home).run { home(); open(it) }; app.jump = null } }
    val pick = { t: Tab -> if (t == shown) stacks.getValue(t).home() else now = t }
    val doors = remember { Doors() }
    BackHandler(shown != Tab.Home && stacks.getValue(shown).places.size == 1) { now = Tab.Home }

    val body = @androidx.compose.runtime.Composable {
        BoxWithConstraints(Modifier.fillMaxSize()) {
            CompositionLocalProvider(LocalSpace provides Space(maxWidth, maxHeight)) {
                key(shown) { states.SaveableStateProvider(shown.name) { StackView(stacks.getValue(shown)) { Section(shown) } } }
            }
        }
    }
    if (Metrics.tv) Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().padding(start = 56.dp)) { CompositionLocalProvider(LocalDoors provides doors) { body() } }
        TvRail(all, shown, pick, doors)
    } else if (rail) Row(Modifier.fillMaxSize()) { Rail(all, shown, pick); Box(Modifier.weight(1f)) { body() } }
    else Column(Modifier.fillMaxSize()) { Box(Modifier.weight(1f)) { body() }; BottomBar(all, shown, pick) }
}

@Composable
private fun Section(t: Tab) = when (t) {
    Tab.Home -> HomeScreen()
    Tab.Library -> LibraryScreen()
    Tab.Movies -> SectionScreen(Scope.movies)
    Tab.Series -> SectionScreen(Scope.series)
    Tab.Anime -> SectionScreen(Scope.anime)
    Tab.List -> MyListScreen()
    Tab.Downloads -> DownloadsScreen()
    Tab.Search -> SearchScreen()
    Tab.Friends -> FriendsScreen()
    Tab.Requests -> RequestsScreen()
    Tab.Settings -> SettingsScreen()
}

@Composable
private fun BottomBar(all: List<Tab>, now: Tab, pick: (Tab) -> Unit) = Column(Modifier.background(Color.base)) {
    Hair()
    Row(Modifier.fillMaxWidth().navigationBarsPadding().height(58.dp).padding(horizontal = 4.dp)) {
        for (t in all) Press({ pick(t) }, Modifier.weight(1f), selected = t == now, role = Role.Tab, align = Alignment.Center) { focused ->
            Column(Modifier.fillMaxWidth().height(58.dp), Arrangement.spacedBy(3.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                val c = if (focused) LocalInk.current else if (t == now) Color.text1 else Color.text3
                Sign(if (t == now) t.iconOn else t.icon, 24.dp, color = c)
                Txt(L(t.word), 11, Medium, color = c, lines = 1, fixed = true)
            }
        }
    }
}

/** Планшет: узкая полоса со значками и подписями; на широком экране — с именами в строку */
@Composable
private fun Rail(all: List<Tab>, now: Tab, pick: (Tab) -> Unit) {
    val app = LocalApp.current
    val space = LocalSpace.current
    val wide = space.width >= if (Metrics.quest) 900.dp else 1100.dp
    val cut = WindowInsets.displayCutout.asPaddingValues().calculateStartPadding(LocalLayoutDirection.current)
    Column(
        Modifier.fillMaxHeight().background(Color.ink1).padding(start = cut).width(if (wide) 212.dp else 84.dp).statusBarsPadding().navigationBarsPadding().verticalScroll(rememberScrollState()).padding(horizontal = 10.dp, vertical = 12.dp),
        Arrangement.spacedBy(if (space.low) 0.dp else 2.dp), if (wide) Alignment.Start else Alignment.CenterHorizontally,
    ) {
        if (!space.low) Box(Modifier.padding(start = if (wide) 10.dp else 0.dp, bottom = 14.dp).height(40.dp), Alignment.Center) { if (wide) Logo(16) else Glyph(30.dp) }
        for (t in all) Press({ pick(t) }, Modifier.fillMaxWidth(), selected = t == now, role = Role.Tab, align = if (wide) Alignment.CenterStart else Alignment.Center) { focused ->
            val c = if (focused) Color.Black else if (t == now) Color.text1 else Color.text2
            val fill = if (t == now && !focused) Modifier.background(Color.fill2, RoundedCornerShape(10.dp)) else Modifier
            val badge = badge(t)
            if (wide) Row(fill.fillMaxWidth().heightIn(min = if (Metrics.quest) 60.dp else 46.dp).padding(horizontal = 12.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                Sign(if (t == now) t.iconOn else t.icon, 21.dp, color = c)
                Txt(L(t.word), 15, Medium, Modifier.weight(1f), color = c, lines = 1)
                if (dot(t)) Dot(if (focused) c else Color.amber)
                if (badge > 0) Txt("$badge", 13, Semi, color = if (focused) c else Color.amber, digits = true)
            } else Column(fill.fillMaxWidth().heightIn(min = if (space.low) 44.dp else if (Metrics.quest) 64.dp else 56.dp).padding(vertical = 6.dp), Arrangement.spacedBy(4.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
                Box { Sign(if (t == now) t.iconOn else t.icon, 22.dp, color = c); if (badge > 0 || dot(t)) Dot(modifier = Modifier.align(Alignment.TopEnd)) }
                if (!space.low) Txt(L(t.word), 11, Medium, color = c, lines = 1, fixed = true)
            }
        }
        Spacer(Modifier.height(4.dp))
    }
}
@Composable
private fun badge(t: Tab) = if (t == Tab.Requests) LocalApp.current.inbox.pending else 0
/** Вышла новая версия приложения */
@Composable
private fun dot(t: Tab) = t == Tab.Settings && LocalApp.current.updates.found != null
@Composable
fun Dot(color: Color = Color.amber, modifier: Modifier = Modifier) = Box(modifier.size(7.dp).background(color, CircleShape))

/** Телевизор: полоса значков у левого края; пришёл фокус — раскрывается с именами поверх экрана */
@Composable
private fun TvRail(all: List<Tab>, now: Tab, pick: (Tab) -> Unit, doors: Doors) {
    var open by remember { mutableStateOf(false) }
    Column(
        Modifier.fillMaxHeight().background(if (open) Color.Black.copy(alpha = 0.92f) else Color.Transparent).animateContentSize().width(if (open) 220.dp else 56.dp).padding(horizontal = 6.dp, vertical = 20.dp)
            .onFocusChanged { open = it.hasFocus }
            // Сюда приходят, только нажав «влево», и сразу на свой раздел. Исчезла нажатая кнопка — фокус остаётся на экране
            .focusProperties { onEnter = { runCatching { (if (requestedFocusDirection == FocusDirection.Left) doors.menu else doors.screen).requestFocus() } } }.focusGroup().semantics { contentDescription = "DalyCinema" },
        Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        for (t in all) Press({ pick(t); runCatching { doors.screen.requestFocus() } }, Modifier.fillMaxWidth().then(if (t == now) Modifier.focusRequester(doors.menu) else Modifier), selected = t == now, label = L(t.word), role = Role.Tab) { focused ->
            Row(Modifier.fillMaxWidth().height(42.dp).padding(horizontal = 11.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
                val c = if (focused) Color.Black else if (t == now) Color.amber else Color.text2
                Box { Sign(if (t == now) t.iconOn else t.icon, 21.dp, color = c); if (dot(t)) Dot(if (focused) c else Color.amber, Modifier.align(Alignment.TopEnd)) }
                if (open) Txt(L(t.word), 15, Medium, color = c, lines = 1)
            }
        }
    }
}
