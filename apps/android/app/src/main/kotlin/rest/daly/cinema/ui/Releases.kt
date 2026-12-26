package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.takeWhile
import kotlinx.serialization.Serializable
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.TitleModel
import rest.daly.cinema.app.words
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.LiveEvent
import rest.daly.cinema.core.Lossy
import rest.daly.cinema.core.ReleaseList
import rest.daly.cinema.core.Role
import rest.daly.cinema.core.TitleRelease
import rest.daly.cinema.core.Wire
import rest.daly.cinema.core.sentence

/** Видео на сервере нет: кто выбирает сам — тому поиск раздачи, остальным — просьба. О поданной заявке говорит строка ниже */
@Composable
fun MissingVideo(model: TitleModel, wide: Boolean = false, modifier: Modifier = Modifier) {
    val app = LocalApp.current
    when {
        model.download != null -> Row(modifier.heightIn(min = 50.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) { Spin(20.dp); Txt(L("Загрузка началась, скоро можно будет смотреть"), 15, Medium, color = Color.text2) }
        // Тайтл ещё заводится: раздачи откроются, когда он будет готов
        app.me?.canFind == true -> PlayButton(L("Найти раздачу"), { model.openReleases() }, modifier, icon = Ic.search, wide = wide, busy = model.wantsReleases && model.value == null)
        model.canAsk(app) -> PlayButton(L("Попросить"), { model.ask(app) }, modifier, icon = Ic.hand, wide = wide, busy = model.asking || model.wantsAsk && model.value == null)
        else -> Row(modifier.heightIn(min = 50.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) { Sign(Ic.clock, 18.dp, color = Color.text2); Txt(L("Видео пока нет на\u00A0сервере"), 15, Medium, color = Color.text2) }
    }
}

/** Лист раздач тайтла и ожидание начатой отсюда загрузки */
@Composable
fun Releases(model: TitleModel) {
    val app = LocalApp.current
    LaunchedEffect(model.download) { model.followDownload(app) }
    if (model.wantsReleases && model.value != null) ReleasesSheet(model)
}

/** Источник поиска и что он сказал */
@Serializable private data class Source(val id: String, val name: String, val state: String = "search") {
    /** Ответа нет и уже не будет */
    val silent get() = state == "failed" || state == "resting" || state == "offline"
    /** Дело за человеком: нужен его аккаунт */
    val mine get() = state == "account"
}
@Serializable private data class Started(val sources: Lossy<Source> = emptyList())
@Serializable private data class Said(val id: String, val state: String)

/** Один поиск: сезон и серия. Новый сезон — новый поиск: прежний ответ и начатое ожидание сбрасываются */
private class Hunt(val model: TitleModel, val season: Int?, val episode: Int?) {
    data class Start(val release: TitleRelease, val keep: Boolean)

    var rows by mutableStateOf<List<TitleRelease>>(emptyList())
        private set
    var sources by mutableStateOf<List<Source>>(emptyList())
        private set
    var busy by mutableStateOf(true)
        private set
    var error by mutableStateOf<String?>(null)
        private set
    /** Источников нет совсем: искать некому */
    var nowhere by mutableStateOf(false)
        private set
    /** Осмотр: сколько раздач сервер уже открыл */
    var look by mutableStateOf<LiveEvent.Look?>(null)
        private set
    /** Порядок сервера. Пока человек выбирает, список под рукой не двигаем */
    var better by mutableStateOf<LiveEvent.End?>(null)
        private set
    var touched by mutableStateOf(false)
    /** Который раз ищем: «Повторить» прибавляет */
    var round by mutableIntStateOf(0)
    var selected by mutableStateOf<String?>(null)
    var start by mutableStateOf<Start?>(null)
    var problem by mutableStateOf<String?>(null)
        private set
    /** Раздача не открылась, потому что нужен свой аккаунт в плагине */
    var needsAccount by mutableStateOf(false)
        private set

    private val path = "/api/titles/${model.id}/releases"
    private val part = arrayOf<Pair<String, Any?>>("season" to season, "episode" to episode)

    /** Строки появляются, как только источник ответил; лучшая известна, когда ответили все */
    suspend fun search(app: AppModel) {
        val api = app.api ?: return
        rows = emptyList(); sources = emptyList(); better = null; selected = null; error = null; nowhere = false; touched = false; busy = true
        try {
            var end: LiveEvent.End? = null
            api.events("$path/live", *part).collect { (name, data) ->
                when (name) {
                    "start" -> { sources = read<Started>(data).sources; nowhere = sources.isEmpty() }
                    "source" -> { val s = read<Said>(data); sources = sources.map { if (it.id == s.id) it.copy(state = s.state) else it } }
                    else -> when (val e = LiveEvent.of(name, data, TitleRelease.serializer())) {
                        is LiveEvent.Items -> rows = merged(e.items.map { it.copy(recommended = false) }, add = true)
                        is LiveEvent.End -> end = e
                        else -> {}
                    }
                }
            }
            hush()
            better = end ?: LiveEvent.End()
        } catch (e: ApiError.Unauthorized) { app.handle(e) } catch (e: ApiError) {
            // Сервер старше приложения ищет одним ответом, а отказал по делу — скажет чем
            if (rows.isEmpty() && sources.isEmpty() && e is ApiError.BadResponse) whole(app, api) else { hush(); if (rows.isEmpty()) error = e.words else better = LiveEvent.End() }
        } finally { busy = false }
        if (!touched) rank()
    }
    private suspend fun whole(app: AppModel, api: Api) = try {
        val list: ReleaseList = api.get(path, *part, timeout = Api.PATIENT)
        rows = list.items
        sources = list.failed.mapIndexed { i, f -> Source("$i", f.indexer, if (f.mine) "account" else "failed") }
        nowhere = list.indexers == 0
        better = LiveEvent.End(list.items.firstOrNull { it.recommended }?.id)
    } catch (e: ApiError.Unauthorized) { app.handle(e) } catch (e: ApiError) { error = e.words }

    /** Поток кончился, а источник так и не ответил */
    private fun hush() { sources = sources.map { if (it.state == "search" || it.state == "slow") it.copy(state = "failed") else it } }
    private inline fun <reified T> read(data: String): T = try { Wire.json.decodeFromString<T>(data) } catch (_: IllegalArgumentException) { throw ApiError.BadResponse() }
    /** Повтор — на своё место: строки под пальцем не ездят */
    private fun merged(new: List<TitleRelease>, add: Boolean): List<TitleRelease> {
        val fresh = new.associateBy { it.id }
        val known = rows.map { r -> fresh[r.id]?.copy(recommended = r.recommended) ?: r }
        return if (add) known + new.filter { n -> rows.none { it.id == n.id } }.distinctBy { it.id } else known
    }

    /** Сервер заглядывает внутрь лучших: строки уточняются на своих местах. Не вышло — остаётся то, что было */
    suspend fun inspect(app: AppModel) {
        val api = app.api ?: return
        if (rows.isEmpty()) return
        try {
            var changed = false
            // Выбор сделан: скорость нужнее просмотру
            api.events("$path/look", *part).takeWhile { start == null }.collect { (name, data) ->
                when (val e = LiveEvent.of(name, data, TitleRelease.serializer())) {
                    is LiveEvent.Look -> look = e.takeIf { it.done < it.total }
                    is LiveEvent.Items -> { changed = true; rows = merged(e.items, add = false) }
                    is LiveEvent.End -> if (changed) { better = e; if (!touched && !Metrics.tv) rank() }
                    null -> {}
                }
            }
        } catch (_: ApiError) { /* осмотр — не обязанность */ } finally { look = null }
    }
    /** Лучшие вперёд; негодные, о которых рассказал осмотр, уходят */
    fun rank() {
        val end = better ?: return
        better = null
        val place = end.order.orEmpty().withIndex().associate { (i, id) -> id to i }
        rows = rows.filter { it.rejected == null }.sortedBy { if (it.id == end.best) -1 else place[it.id] ?: Int.MAX_VALUE }.map { it.copy(recommended = it.id == end.best) }
        if (!touched || rows.none { it.id == selected }) selected = rows.firstOrNull()?.id
        touched = false
    }

    /** Открывает выбранную; true — можно смотреть */
    suspend fun run(app: AppModel, s: Start): Boolean {
        problem = null; needsAccount = false
        try { model.open(app, s.release, season, episode, s.keep); return true } catch (e: CancellationException) { throw e } catch (e: ApiError.Unauthorized) { app.handle(e) } catch (e: ApiError) {
            problem = e.words; needsAccount = e.isPluginAccount
        }
        start = null
        return false
    }

    val failures: String? get() = sources.filter { it.silent }.joinToString(", ") { it.name }.ifEmpty { null }?.let { L("Не\u00A0ответили: ") + it }
    val waiting: String? get() = sources.filter { it.mine }.joinToString(", ") { it.name }.ifEmpty { null }?.let { L("Нужен ваш аккаунт: %@", it) }
}

@Composable
private fun ReleasesSheet(model: TitleModel) = Panel(L("Раздачи"), { model.closeReleases() }, full = true) {
    val app = LocalApp.current
    var season by rememberSaveable { mutableStateOf(model.season) }
    val episode = model.wantsEpisode
    val seasons = model.value?.rest?.seasons.orEmpty()
    val episodes = model.episodes[season].orEmpty().filter { it.available || it.aired() }
    val hunt = remember(season, episode) { Hunt(model, season, episode) }
    // Выбранное качество и озвучка переживают смену серии: ищут обычно одно и то же
    var quality by rememberSaveable { mutableStateOf<String?>(null) }
    var voice by rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(season) { model.loadEpisodes(app, season) }
    LaunchedEffect(hunt, hunt.round) { hunt.search(app); hunt.inspect(app) }
    LaunchedEffect(hunt, hunt.start) {
        val s = hunt.start ?: return@LaunchedEffect
        if (!hunt.run(app, s)) return@LaunchedEffect
        model.closeReleases()
        if (s.keep) app.say(L("Скачивается на\u00A0сервер")) else model.playSought(app)
    }

    val all = hunt.rows
    val fits = { r: TitleRelease, q: String?, v: String? -> (q == null || r.quality == q) && (v == null || v in r.voices) }
    Row(Modifier.padding(bottom = 8.dp).horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
        if (seasons.size > 1) Drop(seasons.firstOrNull { it.number == season }?.let(Format::season) ?: L("Сезон"), L("Сезон"), seasons.map { s -> Item(Format.season(s), on = s.number == season) { if (s.number != season) { model.openReleases(); season = s.number } } })
        if (episodes.size > 1) Drop(episode?.let { L("Серия %@", it) } ?: L("Весь сезон"), L("Серия"), listOf(Item(L("Весь сезон"), on = episode == null) { model.openReleases() }) +
            episodes.map { e -> Item(Format.heading(app.safe(e)), on = e.number == episode) { model.openReleases(e.number) } })
        if (all.size > 3 || quality != null || voice != null) {
            val sizes = QUALITIES.filter { q -> q == quality || all.any { fits(it, null, voice) && it.quality == q } }
            if (sizes.size > 1 || quality != null) Drop(quality?.let(::qualityName) ?: L("Качество"), L("Качество"), listOf(Item(L("Любое качество"), on = quality == null) { quality = null }) +
                sizes.map { q -> Item(qualityName(q), on = q == quality) { quality = q } }, active = quality != null)
            val voices = (all.filter { fits(it, quality, null) }.flatMap { it.voices } + listOfNotNull(voice)).distinct().sortedBy { if (it.startsWith("k:")) 0 else if (it == ORIGINAL) 1 else 2 }
            if (voices.size > 1 || voice != null) Drop(voice?.let(::voiceName) ?: L("Озвучка"), L("Озвучка"), listOf(Item(L("Любая озвучка"), on = voice == null) { voice = null }) +
                voices.map { v -> Item(voiceName(v), on = v == voice) { voice = v } }, active = voice != null)
        }
    }
    val shown = all.filter { fits(it, quality, voice) }
    key(hunt) {
        when {
            hunt.nowhere -> NoSources()
            shown.isNotEmpty() -> Rows(hunt, shown)
            all.isNotEmpty() -> Column(Modifier.padding(vertical = 16.dp)) {
                Txt(L("Таких раздач нет"), 15, color = Color.text2)
                TextButton(L("Сбросить"), { quality = null; voice = null })
            }
            hunt.busy -> Column(Modifier.fillMaxWidth().padding(vertical = 48.dp), Arrangement.spacedBy(14.dp), Alignment.CenterHorizontally) {
                Spin()
                Txt(L("Ищем раздачи…"), 16, Semi, color = Color.text1)
                Txt(L("Источники отвечают не\u00A0сразу, иногда до\u00A040\u00A0секунд"), 14, color = Color.text3, align = TextAlign.Center)
            }
            else -> Nothing(hunt)
        }
    }
}

// Список

@Composable
private fun Rows(hunt: Hunt, shown: List<TitleRelease>) {
    // Взялись за список — пальцем или пультом — порядок больше не меняем сами
    val hold = Modifier
        .onPreviewKeyEvent { if (it.type == KeyEventType.KeyDown && it.key != Key.Back) hunt.touched = true; false }
        .pointerInput(hunt) { awaitEachGesture { awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial); hunt.touched = true } }
    val look = hunt.look
    if (hunt.busy) Status(L("Ищем раздачи…"))
    else if (look != null) Status(L("Заглядываем внутрь: %@ из\u00A0%@", look.done, look.total))
    else if (hunt.better != null) TextButton(L("Лучшие вперёд"), { hunt.rank() }, quiet = true)
    // Выбранную скрыл отбор — выбрана первая из видимых
    val at = if (hunt.selected == null) null else (shown.firstOrNull { it.id == hunt.selected } ?: shown.first()).id
    Column(hold) {
        for ((i, r) in shown.withIndex()) key(r.id) {
            if (!Metrics.tv) Hair()
            Line(hunt, r, r.id == at, first = i == 0 && hunt.busy && !hunt.touched)
            if (r.id == at) Choice(hunt, r)
        }
    }
    Silent(hunt)
}

@Composable
private fun Status(text: String) = Row(Modifier.heightIn(min = 44.dp).padding(start = if (Metrics.tv) 16.dp else 0.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) { Spin(16.dp); Txt(text, 13, color = Color.text3) }

@Composable
private fun Line(hunt: Hunt, r: TitleRelease, on: Boolean, first: Boolean) = Press(
    { hunt.touched = true; hunt.selected = r.id }, Modifier.fillMaxWidth().takesFocus(first), enabled = hunt.start == null, selected = on,
) {
    Column(Modifier.fillMaxWidth().padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 12.dp), Arrangement.spacedBy(4.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            Txt(Format.releaseQuality(r).ifEmpty { L("Качество не\u00A0указано") }, 16, Semi)
            if (r.recommended) Txt(L("Лучшая"), 13, alpha = 0.56f)
        }
        val about = listOfNotNull(Format.releaseScope(r), Format.releaseVoices(r)).joinToString(" · ")
        if (about.isNotEmpty()) Txt(about, 14, alpha = 0.72f)
        Txt(Format.releaseMeta(r) + if (r.inside?.state == "checked") " · " + L("Проверено").lowercase() else "", 13, alpha = 0.56f)
        (r.rejected ?: if (r.inside?.state == "silent") L("Никто из\u00A0раздающих не\u00A0отвечает") else null)?.let { Txt(it.sentence, 13, alpha = 0.72f) }
        if (Metrics.tv && on) Contents(r)
    }
}

/** Что внутри: файл, все его дорожки и имя раздачи */
@Composable
private fun Contents(r: TitleRelease) = Column(Modifier.padding(vertical = 6.dp).semantics(mergeDescendants = true) {}, Arrangement.spacedBy(4.dp)) {
    val i = r.inside
    if (i?.state == "checked") {
        Format.insideFile(i).takeIf { it.isNotEmpty() }?.let { Txt(it, 13, alpha = 0.56f) }
        for (a in i.audio) Txt(Format.insideSound(a), 13, alpha = 0.72f)
        Format.insideSubs(i)?.let { Txt(it, 13, alpha = 0.56f) }
    }
    Txt(r.title, 13, alpha = 0.56f, lines = 3)
}

/** Что сделать с выбранной: смотреть сразу или оставить на сервере */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Choice(hunt: Hunt, r: TitleRelease) = Column(Modifier.padding(start = if (Metrics.tv) 16.dp else 0.dp, bottom = 12.dp), Arrangement.spacedBy(6.dp)) {
    val app = LocalApp.current
    var opened by remember { mutableStateOf(false) }
    val start = hunt.start
    if (start != null) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Spin(20.dp)
        Txt(if (start.keep) L("Добавляем…") else L("Открываем раздачу…"), 14, Medium, Modifier.weight(1f), color = Color.text2)
        GhostButton(L("Отмена"), { hunt.start = null }, Modifier.takesFocus(), compact = true)
    } else FlowRow(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        PlayButton(hunt.episode?.let { L("Серия %@", it) } ?: L("Смотреть"), { hunt.start = Hunt.Start(r, keep = false) }, Modifier.takesFocus(), icon = Ic.play, compact = true)
        if (app.me?.canDownload == true) GhostButton(L("Скачать"), { hunt.start = Hunt.Start(r, keep = true) }, icon = Ic.download, compact = true)
    }
    hunt.problem?.let { Txt(it, 14, color = Color.text2) }
    if (hunt.needsAccount) Accounts(hunt.model)
    if (!Metrics.tv) {
        Press({ opened = !opened }) { Row(Modifier.heightIn(min = 48.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) { Txt(L("Что внутри"), 14, alpha = 0.72f); Sign(if (opened) Ic.up else Ic.down, 12.dp, alpha = 0.56f) } }
        if (opened) Contents(r)
    }
}

// Пусто

/** Кто не ответил и кому нужен аккаунт самого человека */
@Composable
private fun Silent(hunt: Hunt) = Column(Modifier.padding(top = 12.dp, start = if (Metrics.tv) 16.dp else 0.dp)) {
    if (!hunt.busy) hunt.failures?.let { Txt(it, 13, color = Color.text3) }
    hunt.waiting?.let { t -> Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) { Txt(t, 13, modifier = Modifier.weight(1f), color = Color.text3); Accounts(hunt.model) } }
}

/** Лист уходит, под ним открываются плагины человека */
@Composable
private fun Accounts(model: TitleModel) {
    val open = LocalOpen.current
    TextButton(L("Подключить"), { model.closeReleases(); open(Route.Plugins) })
}

@Composable
private fun Nothing(hunt: Hunt) {
    val open = LocalOpen.current
    val again: () -> Unit = { hunt.round++ }
    val e = hunt.error; val waiting = hunt.waiting
    when {
        e != null -> MessageView(Ic.noConnection, L("Поиск не\u00A0ответил"), e, action = L("Повторить"), run = again)
        waiting != null -> MessageView(Ic.personAsk, L("Раздач не\u00A0нашлось"), listOfNotNull(waiting, hunt.failures).joinToString("\n"), action = L("Подключить")) { hunt.model.closeReleases(); open(Route.Plugins) }
        else -> MessageView(Ic.search, L("Раздач не\u00A0нашлось"), hunt.failures ?: if (hunt.season == null) L("Возможно, они появятся позже") else L("Попробуйте другой сезон или зайдите позже"), action = L("Повторить"), run = again)
    }
}

@Composable
private fun NoSources() {
    val app = LocalApp.current
    val context = LocalContext.current
    val admin = app.me?.roles?.contains(Role.admin) == true
    val page = if (admin && !Metrics.tv) app.api?.resolve("/admin/sources")?.toString() else null
    MessageView(
        Ic.tray, L("Источники не\u00A0настроены"), if (admin) L("Добавьте их в\u00A0админке на\u00A0сайте, в\u00A0разделе «Источники»") else L("Их включает администратор сервера"),
        action = page?.let { L("Открыть источники") }, run = { page?.let { openPage(context, it) } },
    )
}

// Отбор: ступени и подписи — как на сайте (`utils/release.ts`)

private val QUALITIES = listOf("4K", "1080p", "720p", "SD", "?")
private const val ORIGINAL = "original"
private val TitleRelease.quality: String get() = height?.let { if (it >= 1300) "4K" else if (it > 800) "1080p" else if (it >= 700) "720p" else "SD" } ?: if (sd == true) "SD" else "?"
/** «k:dub» — вид перевода, «s:Имя» — студия, original — есть звук оригинала */
private val TitleRelease.voices: List<String> get() {
    val heard = inside?.audio.orEmpty().flatMap { a -> listOfNotNull(if (a.voice == ORIGINAL) ORIGINAL else a.voice?.let { "k:$it" }, a.studio?.let { "s:$it" }) }
    return (listOfNotNull(voice?.let { if (it == ORIGINAL) it else "k:$it" }, ORIGINAL.takeIf { original == true }) + studios.map { "s:$it" } + heard).distinct().filter { !it.startsWith("k:") || Format.dubKind(it.drop(2)) != null }
}
private fun qualityName(q: String) = if (q == "?") L("Качество не\u00A0указано") else q
private fun voiceName(v: String) = if (v == ORIGINAL) L("Оригинал") else if (v.startsWith("k:")) Format.dubKind(v.drop(2)) ?: v else v.drop(2)

/** Выбор над списком: нажали — меню. `active` — отбор сужен */
@Composable
private fun Drop(text: String, title: String, items: List<Item>, active: Boolean = false) = Box {
    var open by remember { mutableStateOf(false) }
    Press({ open = true }, label = "$title: $text", shape = CircleShape, align = Alignment.Center) { focused ->
        Box(Modifier.heightIn(min = if (Metrics.tv) 40.dp else 48.dp), Alignment.Center) {
            Row(Modifier.then(if (focused) Modifier else Modifier.background(if (active) Color.text1 else Color.fill1, CircleShape)).heightIn(min = 38.dp).padding(horizontal = 14.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
                val ink = if (focused || active) Color.Black else Color.text1
                Txt(text, 14, Medium, color = ink, lines = 1)
                Sign(Ic.down, 12.dp, color = ink, alpha = 0.5f)
            }
        }
    }
    Menu(open, { open = false }, items, title)
}
