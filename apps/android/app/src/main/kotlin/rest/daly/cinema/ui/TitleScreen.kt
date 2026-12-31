package rest.daly.cinema.ui

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.relocation.BringIntoViewResponder
import androidx.compose.foundation.relocation.bringIntoViewResponder
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import rest.daly.cinema.app.Loadable
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.RecallAsk
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.TitleModel
import rest.daly.cinema.core.DiscoverItem
import rest.daly.cinema.core.Episode
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Lang
import rest.daly.cinema.core.Person
import rest.daly.cinema.core.PlayState
import rest.daly.cinema.core.Soundtrack
import rest.daly.cinema.core.TitleCard
import rest.daly.cinema.core.TitleDetail

@Composable
fun TitleScreen(id: String, card: TitleCard?) = TitlePage(keep { TitleModel(id) }, card)

/** Тайтл витрины, которого на сервере нет: видно сразу, заводится тем временем */
@Composable
fun TitleScreen(item: DiscoverItem, releases: Boolean) =
    TitlePage(keep { TitleModel(item.titleId ?: "", item).apply { if (releases) openReleases() } }, remember(item) { TitleCard(item) })

@Composable
private fun TitlePage(model: TitleModel, card: TitleCard?) {
    val app = LocalApp.current
    val plugins = keep { PluginActions() }
    var tracks by remember { mutableStateOf(false) }
    LaunchedEffect(app.revision, app.turns[model.id]) { model.refresh(app) }
    val c = model.value?.card ?: card
    if (c == null || model.detail.error != null) Screen(c?.title ?: "") {
        item { Box(Modifier.fillParentMaxHeight(0.8f).fillMaxWidth(), Alignment.Center) { Loadable(model.detail, { app.go { model.load(app) } }) {} } }
    } else if (Metrics.tv) TvTitle(model, c, plugins) { tracks = true } else HandTitle(model, c, plugins) { tracks = true }
    if (tracks) TrackSheet(model) { tracks = false }
    Releases(model)
    TitleAsks(model)
    PluginAsks(plugins, model)
    WatchRooms()
}

// Телефон и планшет

@Composable
private fun HandTitle(model: TitleModel, c: TitleCard, plugins: PluginActions, tracks: () -> Unit) {
    val app = LocalApp.current
    val space = LocalSpace.current
    val low = space.low
    val d = model.value
    LaunchedEffect(d?.id) { model.loadSoundtrack(app) }
    Screen(c.title, under = true, refresh = { model.load(app) }) {
        item("top") {
            if (space.compact) Column {
                Hero(c, minOf(space.height * 0.56f, space.width * 1.2f), gap = 0.dp) { Name(model, c, 36, DpSize(space.width * 0.68f, 96.dp)) }
                Actions(model, c, plugins, tracks)
            } else Hero(c, if (low) space.height else maxOf(560.dp, space.height * 0.84f), inner = 760.dp, gap = 0.dp) {
                Name(model, c, if (low) 38 else 58, if (low) DpSize(320.dp, 84.dp) else DpSize(480.dp, 150.dp))
                Actions(model, c, plugins, tracks)
            }
        }
        if (d == null) item("wait") { LoadingView() } else {
            if (d.rest.seasons.isNotEmpty()) episodes(model, d, plugins)
            shelves(model, d)
            item("details") { Details(model, d, Modifier.padding(top = SECTION)) }
        }
    }
}

private val SECTION = 40.dp

@Composable
private fun Name(model: TitleModel, c: TitleCard, size: Int, logo: DpSize) = Column(Modifier.widthIn(max = 760.dp), Arrangement.spacedBy(10.dp)) {
    TitleHeading(c, size, logo)
    Facts(c)
    ScoreRow(model, c)
}

/** Вид, год, длина, жанры. Не помещается в строку — жанров меньше */
@Composable
private fun Facts(c: TitleCard) = BoxWithConstraints {
    val measurer = rememberTextMeasurer()
    val text = remember(c, maxWidth, measurer) {
        val all = (2 downTo 0).map { n -> listOfNotNull(Format.kind(c.kind, c.anime), Format.meta(c, n).ifEmpty { null }, if ((c.height ?: 0) >= 2160) "4K" else null).joinToString(" · ") }
        all.firstOrNull { measurer.measure(it, onest(14), maxLines = 1, softWrap = false).size.width <= constraints.maxWidth } ?: all.last()
    }
    Txt(text, 14, color = Color.text2, lines = 1)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Actions(model: TitleModel, c: TitleCard, plugins: PluginActions, tracks: () -> Unit) {
    val space = LocalSpace.current
    val compact = space.compact; val low = space.low
    val overview = @Composable { size: Int, lines: Int -> c.overview?.takeIf { it.isNotBlank() }?.let { Overview(it, size, lines, Modifier.widthIn(max = 620.dp)) }; Unit }
    Column(
        if (compact) Modifier.padding(start = Metrics.pad, end = Metrics.pad, top = 4.dp) else Modifier.padding(top = 12.dp).widthIn(max = 720.dp),
        Arrangement.spacedBy(if (compact) 10.dp else 16.dp),
    ) {
        if (compact) {
            Watch(model, wide = true)
            Row(Modifier.fillMaxWidth()) { RowActions(model, c, plugins, true) }
            overview(14, 3)
        } else {
            // Телефон на боку: кнопка раньше описания, иначе она уходит под нижний край
            if (!low) overview(16, 3)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) { Watch(model); RowActions(model, c, plugins, false) }
            if (low) overview(14, 2)
        }
        if (model.value?.available == true) JoinRoom(model.id, wide = compact)
        TitleStatus(model)
        Column {
            ScoreAsk(model)
            model.value?.rest?.target?.let { NowLine(it, c.title) }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(28.dp)) {
                Sound(model, tracks)
                model.soundtrack?.takeIf { it.app != null || it.web != null }?.let { SoundtrackLine(it) }
            }
        }
    }
}

/** Главное действие: смотреть или найти, где взять */
@Composable
private fun Watch(model: TitleModel, modifier: Modifier = Modifier, wide: Boolean = false) {
    val app = LocalApp.current
    if (model.missing) return MissingVideo(model, wide, modifier)
    val t = model.value?.rest?.target
    PlayButton(
        t?.let(Format::play) ?: L("Смотреть"), { model.play(app) }, modifier, icon = Ic.play, note = if (t?.state == PlayState.resume) Format.left(t.leftMs) else null, wide = wide,
        // Одна кнопка до и после ответа сервера: фокус пульта остаётся на ней, меняется только подпись
        enabled = model.value != null || Metrics.tv,
    )
}

@Composable
private fun RowScope.RowActions(model: TitleModel, c: TitleCard, plugins: PluginActions, compact: Boolean) {
    val app = LocalApp.current
    RowAction(if (model.inList) Ic.check else Ic.plus, if (model.inList) L("В списке") else L("В список"), on = model.inList, compact = compact) { app.go { model.toggleList(app) } }
    RowAction(if (c.watched) Ic.checkCircleFill else Ic.checkCircle, L("Просмотрено"), on = c.watched, compact = compact) { app.go { model.toggleWatched(app) } }
    if (app.me?.offline == true && model.value?.available == true) DownloadAction(model, c, compact)
    ScoreButton(model, c.title, compact)
    More(model, c, plugins, compact)
}

/** Остальное — под «Ещё»: на странице только частое */
@Composable
private fun RowScope.More(model: TitleModel, c: TitleCard, plugins: PluginActions, compact: Boolean) {
    val app = LocalApp.current
    var open by remember { mutableStateOf(false) }
    Box(if (compact) Modifier.weight(actionShare(L("Ещё"))) else Modifier) {
        Row { RowAction(Ic.more, L("Ещё"), compact = compact, enabled = model.value != null) { open = true } }
        Menu(open, { open = false }, listOfNotNull(
            if (model.value?.available == true) Item(L("Смотреть вместе"), Ic.people) { app.go { app.openRoom(model.id, model.value?.rest?.target?.episodeId) } } else null,
            Item(L("Посоветовать другу…"), Ic.send) { app.advising = c },
            Item(L("В\u00A0подборку…"), Ic.addTo) { app.collecting = c },
            if (app.me?.canDownload == true) Item(if (model.value?.follow == null) L("Следить…") else L("Слежение…"), Ic.binoculars) { model.wantsFollow = true } else null,
        ) + plugins.items(), c.title)
    }
}

/** Язык посреди фразы: по-английски он и там с большой буквы */
private val String.inside: String get() = if (Lang.locale.language == "en") this else lowercase(Lang.locale)

/** Озвучка, субтитры и версия: одна строка без рамки */
@Composable
private fun Sound(model: TitleModel, tracks: () -> Unit) {
    val v = model.version ?: return
    if (v.audio.isEmpty()) return
    val parts = listOf(model.audio?.let(Format::audioName) ?: L("Озвучка"), model.subtitle?.let { L("субтитры: %@", Format.subtitleName(it).inside) } ?: L("без субтитров"), v.label)
    if (Metrics.tv) return GhostButton(parts.joinToString(" · "), tracks, icon = Ic.captions, compact = true)
    Press(tracks, label = L("Озвучка и\u00A0субтитры") + ": " + parts.joinToString(", ")) {
        Row(Modifier.heightIn(min = 48.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Sign(Ic.captions, 18.dp, alpha = 0.56f)
            Txt(parts.joinToString(" · "), 14, modifier = Modifier.weight(1f, fill = false), alpha = 0.72f, lines = 1)
            Sign(Ic.down, 12.dp, alpha = 0.56f)
        }
    }
}

/** Саундтрек в DalyWave: такая же тихая строка. На телевизоре её нет: ни DalyWave, ни браузера там не открыть */
@Composable
private fun SoundtrackLine(s: Soundtrack) {
    val context = LocalContext.current
    Press({ listen(context, s) }, label = L("Саундтрек в\u00A0DalyWave") + ": " + s.name) {
        Row(Modifier.heightIn(min = 48.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Sign(Ic.music, 18.dp, alpha = 0.56f)
            Txt(L("Саундтрек в\u00A0DalyWave"), 14, alpha = 0.72f, lines = 1)
            Sign(Ic.external, 14.dp, alpha = 0.56f)
        }
    }
}
/** Приложение DalyWave, а если его нет — страница в браузере */
private fun listen(context: Context, s: Soundtrack) {
    val opened = s.app != null && try {
        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(s.app)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        true
    } catch (_: ActivityNotFoundException) { false }
    if (!opened) s.web?.let { openPage(context, it) }
}

// Серии

private fun LazyListScope.episodes(model: TitleModel, d: TitleDetail, plugins: PluginActions) {
    item("episodes") { EpisodesHead(model, d) }
    val list = model.episodes[model.season]
    if (list != null) {
        items(list, key = { "e/${it.id}" }, contentType = { "episode" }) { EpisodeRow(model, it, d, plugins) }
        item("lacks") { Lacks(model, Modifier.padding(start = Metrics.pad)) }
    } else item("wait") { model.episodesError?.let { Txt(it, 14, modifier = Modifier.padding(Metrics.pad), color = Color.text3) } ?: LoadingView() }
}

@Composable
private fun EpisodesHead(model: TitleModel, d: TitleDetail) = Column(Modifier.padding(start = Metrics.pad, end = Metrics.pad, top = SECTION, bottom = 10.dp), Arrangement.spacedBy(4.dp)) {
    val app = LocalApp.current
    val s = d.rest.seasons.firstOrNull { it.number == model.season }
    LaunchedEffect(model.season) { model.loadEpisodes(app) }
    if (d.rest.seasons.size > 1) Box {
        var open by remember { mutableStateOf(false) }
        Press({ open = true }) {
            Row(Modifier.heightIn(min = 48.dp).semantics { heading() }, Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Txt(s?.let(Format::season) ?: L("Сезон"), 22, Semi)
                Sign(Ic.down, 16.dp, alpha = 0.56f)
            }
        }
        Menu(open, { open = false }, d.rest.seasons.map { x -> Item(Format.season(x), on = x.number == model.season) { model.season = x.number } }, L("Сезон"))
    } else Txt(L("Серии"), 22, Semi, Modifier.padding(vertical = 8.dp).semantics { heading() }, color = Color.text1)
    if (s != null) Txt(listOfNotNull(s.year?.toString(), if ((s.watchedCount ?: 0) > 0) L("просмотрено %@ из\u00A0%@", s.watchedCount, s.episodeCount) else Format.episodes(s.episodeCount)).joinToString(" · "), 14, color = Color.text3)
    DubLines(d.dubs, Modifier.padding(top = 4.dp))
    TitleStatus(model, StatusPlace.Episodes)
}

@Composable
private fun Lacks(model: TitleModel, modifier: Modifier = Modifier) {
    val app = LocalApp.current
    val finds = app.me?.canFind == true
    if (model.lacksEpisodes() && (finds || model.canAsk(app)))
        TextButton(if (finds) L("Найти недостающие") else L("Попросить недостающие"), { if (finds) model.openReleases() else model.ask(app) }, modifier, icon = if (finds) Ic.search else Ic.hand)
}

/** Что можно сделать с серией: долгое нажатие */
@Composable
private fun episodeMenu(model: TitleModel, c: TitleCard, e: Episode, plugins: PluginActions): List<Item> {
    val app = LocalApp.current
    return listOfNotNull(
        app.revealItem(e),
        Item(L("Смотреть"), Ic.playLine, enabled = model.canStart(app, e)) { model.start(app, e) },
        Item(if (e.watched) L("Снять отметку") else L("Отметить просмотренной"), Ic.checkCircle) { app.go { app.setWatched(model.id, !e.watched, episodeId = e.id) } },
        Item(L("Отметить весь сезон"), Ic.checks) { app.go { app.setWatched(model.id, true, season = e.season) } },
        if (app.me?.offline == true && e.available) downloadItem(model, c, e) else null,
        plugins.episodeItem(e),
    )
}

private fun status(e: Episode, current: Boolean, startable: Boolean): String? = when {
    !e.available -> if (startable) L("найти и\u00A0смотреть") else L("ещё нет на\u00A0сервере")
    current -> if (e.progress > 0) Format.left((e.durationMs ?: 0) - (e.positionMs ?: 0)) else L("следующая")
    e.watched -> L("просмотрено")
    else -> if (!e.hasDub && e.hasSubs) L("субтитры") else null
}

@Composable
private fun EpisodeRow(model: TitleModel, e: Episode, d: TitleDetail, plugins: PluginActions) = Box(Modifier.padding(horizontal = Metrics.pad).widthIn(max = 1040.dp)) {
    val app = LocalApp.current
    val narrow = LocalSpace.current.compact
    val hidden = app.hides(e)
    val current = e.id == d.rest.target?.episodeId
    val can = model.canStart(app, e)
    val saves = app.me?.offline == true && e.available
    val side = if (narrow) 136.dp else 220.dp
    var menu by remember { mutableStateOf(false) }
    val overview = @Composable { if (e.overview != null && !hidden) Txt(e.overview!!, if (narrow) 13 else 14, alpha = 0.72f, lines = 2) }
    Hair()
    Press({ if (can) model.start(app, e) }, Modifier.fillMaxWidth().alpha(if (can) 1f else 0.5f), onLong = { menu = true }) { focused ->
        Column(Modifier.fillMaxWidth().padding(vertical = 12.dp), Arrangement.spacedBy(8.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(if (narrow) 12.dp else 20.dp), verticalAlignment = if (narrow) Alignment.Top else Alignment.CenterVertically) {
                Box(Modifier.size(side, side * 9 / 16).clip(RoundedCornerShape(Metrics.radius))) {
                    Picture(e.still, side, Modifier.fillMaxSize(), veiled = hidden)
                    EpisodeMarks(e, current && !hidden, can)
                    if (hidden) RevealEye(e, Modifier.align(Alignment.Center))
                }
                Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
                    Txt(Format.heading(app.safe(e)), if (narrow) 15 else 16, Semi, alpha = if (e.watched) 0.72f else 1f, lines = 2)
                    val note = listOfNotNull(e.durationMs?.let(Format::runtime), status(e, current, can)).joinToString(" · ")
                    if (note.isNotEmpty()) Txt(note, 12, color = if (focused) Color.Black else if (current) Color.amber else Color.text3)
                    if (!narrow) overview()
                }
                if (saves) DownloadMark(model.id, e)
            }
            if (narrow) overview()
        }
    }
    // Меню встаёт под названием серии, а не у края экрана
    Box(Modifier.align(Alignment.CenterStart).padding(start = side)) { if (menu) Menu(true, { menu = false }, episodeMenu(model, d.card, e, plugins), Format.heading(app.safe(e))) }
}

/** Поверх кадра серии: просмотрена, играет следующей, где остановились */
@Composable
private fun BoxScope.EpisodeMarks(e: Episode, play: Boolean, can: Boolean) {
    if (e.watched || Metrics.tv && !can) Box(Modifier.matchParentSize().background(Color.Black.copy(alpha = 0.45f)))
    if (play) Sign(Ic.play, 26.dp, Modifier.align(Alignment.Center), color = Color.White)
    if (e.watched) CornerMark(Ic.checkCircleFill)
    if (e.progress > 0) ProgressLine(e.progress, Modifier.align(Alignment.BottomCenter).padding(8.dp))
}

// Ниже серий

private fun LazyListScope.shelves(model: TitleModel, d: TitleDetail, wrap: @Composable (key: String, content: @Composable () -> Unit) -> Unit = { _, body -> Box(Modifier.padding(top = SECTION)) { body() } }) {
    if (d.rest.franchise.size > 1 || d.saga != null) item("franchise") { wrap("franchise") { FranchiseShelf(d.rest.franchise, d.saga) } }
    val similar = model.similar.value.orEmpty()
    if (similar.isNotEmpty()) item("similar") { wrap("similar") { Shelf(L("Похожее")) { items(similar, key = { it.id }) { PosterCard(it) } } } }
    val people = d.rest.cast + d.rest.crew
    // Один человек бывает и актёром, и режиссёром
    if (people.isNotEmpty()) item("people") { wrap("people") { Shelf(L("Актёры и\u00A0создатели")) { itemsIndexed(people, key = { i, p -> "$i/${p.id}" }) { _, p -> PersonCell(p) } } } }
    item("plugins") { PluginSections(d.id) }
}

@Composable
private fun PersonCell(p: Person) {
    val open = LocalOpen.current
    val side = if (Metrics.tv) 72.dp else 88.dp
    Press({ open(Route.Person(p.id, p.name)) }, lit = Lit.Card, shape = RoundedCornerShape(12.dp), label = listOfNotNull(p.name, p.role ?: p.job).joinToString(", ")) {
        Column(Modifier.width(side + 8.dp).padding(vertical = 4.dp), Arrangement.spacedBy(4.dp), Alignment.CenterHorizontally) {
            Box(Modifier.padding(bottom = 4.dp).size(side).clip(CircleShape).background(Color.ink3), Alignment.Center) {
                if (p.photo != null) Picture(p.photo, side, Modifier.fillMaxSize(), symbol = false, fill = Color.ink3)
                else Txt(p.name.split(' ').filter { it.isNotEmpty() }.take(2).joinToString("") { it.take(1) }, 24, Semi, color = Color.text3, fixed = true)
            }
            Txt(p.name, 13, Medium, color = Color.text1, lines = 2, align = TextAlign.Center)
            (p.role ?: p.job)?.let { Txt(it, 12, color = Color.text3, lines = 2, align = TextAlign.Center) }
        }
    }
}

/** Сведения: название и значение столбцами, сколько поместится */
@Composable
private fun Details(model: TitleModel, d: TitleDetail, modifier: Modifier = Modifier) = Column(modifier.padding(horizontal = Metrics.pad), Arrangement.spacedBy(18.dp)) {
    val c = d.card
    val rows = buildList {
        c.originalTitle?.let { add(L("Оригинальное название") to listOfNotNull(it, d.rest.nativeTitle).joinToString("\n")) }
        if (d.rest.studios.isNotEmpty()) add(L("Студия") to d.rest.studios.joinToString(", "))
        val from = listOfNotNull(c.year?.toString()) + d.rest.countries
        if (from.isNotEmpty()) add(L("Год и\u00A0страна") to from.joinToString(", "))
        if (c.genres.isNotEmpty()) add(L("Жанры") to c.genres.joinToString(", "))
        model.version?.let { v ->
            if (v.audio.isNotEmpty()) add(L("Озвучка") to v.audio.joinToString("\n") { "${Format.audioName(it)}\u00A0— ${Format.tongue(it.lang, it.langName).inside}, ${Format.codec(it.codec)}\u00A0${Format.channels(it.channels)}" })
            add(L("Файл") to "${v.label}\u00A0— ${Format.versionMeta(v)}")
        }
    }
    if (rows.isEmpty()) return@Column
    Txt(L("Подробная информация"), 22, Semi, Modifier.semantics { heading() }, color = Color.text1)
    val n = maxOf(1, ((LocalSpace.current.width - Metrics.pad * 2 + 32.dp) / 272.dp).toInt())
    for (line in rows.chunked(n)) Row(horizontalArrangement = Arrangement.spacedBy(32.dp)) {
        for ((name, value) in line) Column(Modifier.weight(1f).semantics(mergeDescendants = true) {}, Arrangement.spacedBy(4.dp)) { Txt(name, 13, color = Color.text3); Txt(value, 14, color = Color.text1) }
        repeat(n - line.size) { Box(Modifier.weight(1f)) }
    }
}

// Телевизор

/** Где стоял пульт, когда со страницы ушли: вернулись — он там же */
private class Spot { var at = TOP }
private const val TOP = "top"

@Composable
private fun TvTitle(model: TitleModel, c: TitleCard, plugins: PluginActions, tracks: () -> Unit) {
    val spot = keep { Spot() }
    val list = rememberLazyListState()
    val below by remember { derivedStateOf { list.firstVisibleItemIndex > 0 || list.firstVisibleItemScrollOffset > 200 } }
    val dim by animateFloatAsState(if (below) 0.6f else 0f, tween(300), label = "")
    val section: @Composable (String, @Composable () -> Unit) -> Unit = { key, body -> TvSection(spot, key) { body() } }
    val d = model.value
    Box(Modifier.fillMaxSize().background(Color.base)) {
        // Кадр заходит и под полосу разделов: иначе у него был бы виден край
        Box(Modifier.fillMaxSize().offset(x = (-28).dp).requiredWidth(LocalSpace.current.width + 56.dp)) {
            Picture(c.backdrop, 960.dp, Modifier.fillMaxSize(), symbol = false, fill = Color.Black)
            Scrim()
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = dim)))
        }
        LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(bottom = 48.dp)) {
            item(TOP) { TvSection(spot, TOP, 0.dp, whole = true) { TvTop(model, c, plugins, { spot.at == TOP }, tracks) } }
            if (d == null) item("wait") { LoadingView() } else {
                if (d.rest.seasons.isNotEmpty()) item("episodes") { section("episodes") { TvEpisodes(model, d, plugins) } }
                shelves(model, d, section)
            }
        }
    }
}

/** Раздел страницы: пульт входит в него на прежнее место. `whole` — показывать раздел целиком, а не только кнопку в фокусе */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun TvSection(spot: Spot, key: String, top: Dp = 28.dp, whole: Boolean = false, content: @Composable () -> Unit) {
    val here = remember { FocusRequester() }
    LaunchedEffect(Unit) { if (spot.at == key && key != TOP) here.settle() }
    var size by remember { mutableStateOf(Size.Zero) }
    val all = remember { object : BringIntoViewResponder {
        override fun calculateRectForParent(localRect: Rect) = Rect(Offset.Zero, size)
        override suspend fun bringChildIntoView(localRect: () -> Rect?) {}
    } }
    Box(
        Modifier.fillMaxWidth().then(if (whole) Modifier.onSizeChanged { size = Size(it.width.toFloat(), it.height.toFloat()) }.bringIntoViewResponder(all) else Modifier).padding(top = top)
            .onFocusChanged { if (it.hasFocus) spot.at = key }.focusRequester(here).focusRestorer().focusGroup(),
    ) { content() }
}

/** Фокусу негде встать, пока раздел не показан: пробуем ещё немного */
private suspend fun FocusRequester.settle() { repeat(10) { if (runCatching { requestFocus() }.getOrDefault(false)) return; delay(50) } }

/** Пульт встаёт сюда, как только это появилось; на телефоне и планшете — ничего */
@Composable
internal fun Modifier.takesFocus(on: Boolean = true, key: Any? = null): Modifier {
    if (!Metrics.tv) return this
    val here = remember { FocusRequester() }
    LaunchedEffect(on, key) { if (on) here.settle() }
    return focusRequester(here)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun TvTop(model: TitleModel, c: TitleCard, plugins: PluginActions, here: () -> Boolean, tracks: () -> Unit) {
    val app = LocalApp.current
    val t = model.value?.rest?.target
    // Кнопка под пультом исчезла (вопрос закрыт, началась загрузка) — фокус возвращается на главное
    var closed by remember { mutableIntStateOf(0) }
    val key = Triple(closed, model.missing, model.download != null)
    Box(Modifier.fillMaxWidth().heightIn(min = 450.dp).padding(horizontal = Metrics.pad), Alignment.BottomStart) {
        Column(Modifier.padding(top = 32.dp), Arrangement.spacedBy(10.dp)) {
            TitleHeading(c, 44, DpSize(380.dp, 110.dp), Modifier.widthIn(max = 700.dp))
            Facts(c)
            ScoreRow(model, c)
            c.overview?.takeIf { it.isNotBlank() }?.let { Overview(it, 15, 3, Modifier.widthIn(max = 520.dp)) }
            Row(Modifier.padding(top = 6.dp).takesFocus(here(), key).focusGroup(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                Watch(model)
                GhostButton(if (model.inList) L("В списке") else L("В список"), { app.go { model.toggleList(app) } }, icon = if (model.inList) Ic.check else Ic.plus)
                ScoreButton(model, c.title)
                RowAction(if (c.watched) Ic.checkCircleFill else Ic.checkCircle, L("Просмотрено"), on = c.watched, compact = false) { app.go { model.toggleWatched(app) } }
                More(model, c, plugins, false)
                if (model.value?.available == true) JoinRoom(model.id)
            }
            TitleStatus(model)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Sound(model, tracks)
                if (t?.recall != null) GhostButton(L("Напомнить, что было"), { app.recalling = RecallAsk(t.titleId, c.title) }, compact = true)
            }
            ScoreAsk(model) { closed++ }
        }
    }
}

@Composable
private fun TvEpisodes(model: TitleModel, d: TitleDetail, plugins: PluginActions) = Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
    val app = LocalApp.current
    LaunchedEffect(model.season) { model.loadEpisodes(app) }
    if (d.rest.seasons.size > 1) LazyRow(Modifier.focusRestorer().focusGroup(), contentPadding = PaddingValues(horizontal = Metrics.pad - 14.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        items(d.rest.seasons, key = { it.id }) { s ->
            val on = s.number == model.season
            Press({ model.season = s.number }, selected = on) { focused -> Txt(Format.season(s), 17, Semi, Modifier.padding(horizontal = 14.dp, vertical = 9.dp), color = if (focused) Color.Black else if (on) Color.amber else Color.text1) }
        }
    } else ShelfHeader(L("Серии"))
    Column(Modifier.padding(horizontal = Metrics.pad), Arrangement.spacedBy(4.dp)) {
        DubLines(d.dubs)
        TitleStatus(model, StatusPlace.Episodes)
    }
    val list = model.episodes[model.season]
    if (list != null) {
        val at = list.indexOfFirst { it.id == d.rest.target?.episodeId }
        // Другой сезон — другой ряд, со своей прокруткой
        key(model.season) {
            ShelfRow(state = rememberLazyListState(maxOf(0, at))) { items(list, key = { it.id }) { e -> EpisodeCard(model, e, d, plugins) } }
        }
        Lacks(model, Modifier.padding(start = Metrics.pad - 14.dp))
    } else model.episodesError?.let { Txt(it, 15, modifier = Modifier.padding(horizontal = Metrics.pad), color = Color.text3) } ?: LoadingView()
}

@Composable
private fun EpisodeCard(model: TitleModel, e: Episode, d: TitleDetail, plugins: PluginActions) = Box {
    val app = LocalApp.current
    val hidden = app.hides(e)
    val can = model.canStart(app, e)
    var menu by remember { mutableStateOf(false) }
    val title = Format.heading(app.safe(e))
    MediaCard(
        e.still, Metrics.still, 16f / 9, title, listOfNotNull(e.durationMs?.let(Format::runtime), if (!e.available || e.watched) status(e, false, can) else null).joinToString(" · "),
        { if (can) model.start(app, e) }, veiled = hidden, onLong = { menu = true },
    ) { EpisodeMarks(e, e.id == d.rest.target?.episodeId && !hidden, can) }
    if (menu) Menu(true, { menu = false }, episodeMenu(model, d.card, e, plugins), title)
}
