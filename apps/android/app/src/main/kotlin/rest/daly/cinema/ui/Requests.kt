package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.TitleModel
import rest.daly.cinema.app.approve
import rest.daly.cinema.app.ask
import rest.daly.cinema.app.cancel
import rest.daly.cinema.app.decline
import rest.daly.cinema.app.follow
import rest.daly.cinema.app.searchNow
import rest.daly.cinema.app.toggleWait
import rest.daly.cinema.app.unfollow
import rest.daly.cinema.app.waiting
import rest.daly.cinema.core.FollowAction
import rest.daly.cinema.core.FollowMode
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.Kind
import rest.daly.cinema.core.L
import rest.daly.cinema.core.RequestState
import rest.daly.cinema.core.TitleRequest

/** Слова и действия рядом, пока словам хватает места; иначе действия — строкой ниже с отступом `inset`. `least` — сколько словам надо; без него они встают ровно по себе; `under` — поле под действиями, вставшими ниже */
@Composable
fun Beside(modifier: Modifier = Modifier, gap: Dp, inset: Dp, least: Dp? = null, under: Dp = 0.dp, words: @Composable () -> Unit, actions: @Composable () -> Unit) = Layout({
    Box { words() }
    Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) { actions() }
}, modifier) { (words, actions), space ->
    val all = space.maxWidth
    val a = actions.measure(space.copy(minWidth = 0, minHeight = 0))
    val between = if (a.width > 0) gap.roundToPx() else 0
    val need = least?.roundToPx() ?: words.maxIntrinsicWidth(space.maxHeight)
    val room = all - a.width - between
    if (need <= room) {
        val w = words.measure(space.copy(minWidth = if (least != null) room else 0, maxWidth = room, minHeight = 0))
        val h = maxOf(w.height, a.height)
        layout(if (least != null) all else w.width + between + a.width, h) { w.placeRelative(0, (h - w.height) / 2); a.placeRelative(w.width + between, (h - a.height) / 2) }
    } else {
        val w = words.measure(space.copy(minWidth = 0, minHeight = 0))
        layout(all, w.height + a.height + under.roundToPx()) { w.placeRelative(0, 0); a.placeRelative(minOf(inset.roundToPx(), maxOf(0, all - a.width)), w.height) }
    }
}

/** Одно дело за раз. Кнопки при этом не гаснут: погасшая теряет фокус пульта */
private class Turn(private val app: AppModel) {
    var busy by mutableStateOf(false)
        private set
    fun go(work: suspend () -> Unit) {
        if (busy) return
        busy = true
        app.go { try { work() } finally { busy = false } }
    }
}

// На странице тайтла

enum class StatusPlace { Top, Episodes }
/** Слежение загрузчика, чужая заявка или своя. В шапке — то, что ждёт решения, слежение за сериалом — в разделе «Серии» */
@Composable
fun TitleStatus(model: TitleModel, place: StatusPlace = StatusPlace.Top) {
    val app = LocalApp.current
    val turn = remember { Turn(app) }
    val search = remember { Turn(app) }
    val d = model.value ?: return
    val follow = d.follow?.takeIf { (place == StatusPlace.Episodes) == (d.card.kind == Kind.series && d.rest.seasons.isNotEmpty()) }
    val top = place == StatusPlace.Top
    val request = d.request?.takeIf { top && it.state != RequestState.available && !(d.card.kind == Kind.movie && d.available) }
    val decides = app.me?.canApprove == true && request?.state == RequestState.pending
    val premiere = d.premiere?.takeIf { top }
    if (follow == null && request == null && premiere == null) return
    Column {
        if (follow != null) StatusLine(Ic.binoculars, Format.follow(follow, d.card.kind)) {
            // На телевизоре кнопка остаётся на месте: иначе фокус уйдёт с неё в начало страницы
            if (search.busy && !Metrics.tv) Box(Modifier.size(48.dp), Alignment.CenterStart) { Spin(20.dp) }
            else if (follow.missing > 0) TextButton(L("Искать сейчас"), { search.go { app.searchNow(d.id) } })
            TextButton(L("Изменить"), { model.wantsFollow = true }, Modifier.semantics { contentDescription = L("Изменить слежение") }, quiet = true)
        }
        if (request != null && decides) StatusLine(Ic.hand, listOfNotNull(L("%@ просит", request.user.name), Format.seasons(request.seasons), request.note?.let { L("«%@»", it) }).joinToString(" · ")) {
            TextButton(L("Одобрить"), { turn.go { app.approve(request) } })
            TextButton(L("Отклонить"), { turn.go { app.decline(request) } }, quiet = true)
        } else if (request != null && d.follow == null) {
            val said = when (request.state) { RequestState.pending -> L("Вы попросили, ждём ответа"); RequestState.approved -> L("Заявку одобрили, ищем раздачу"); else -> L("Заявку отклонили") }
            val sign = when (request.state) { RequestState.declined -> Ic.block; RequestState.approved -> Ic.checkCircle; else -> Ic.hourglass }
            StatusLine(sign, listOfNotNull(said, Format.seasons(request.seasons), request.reason?.takeIf { request.state == RequestState.declined }).joinToString(" · ")) {
                if (request.state == RequestState.pending) TextButton(L("Отменить заявку"), { turn.go { app.cancel(request) } }, quiet = true)
                if (request.state == RequestState.declined) TextButton(L("Попросить ещё раз"), { model.ask(app) })
            }
        }
        if (premiere != null) StatusLine(Ic.film, premiere.line()) {
            // Одобренная заявка и так сообщит, когда фильм появится
            if (d.request?.state != RequestState.approved) {
                val on = app.waiting(d.id, premiere)
                TextButton(if (on) L("Сообщим, когда выйдет") else L("Сообщить, когда выйдет"), { turn.go { app.toggleWait(d.id, premiere) } }, Modifier.semantics { selected = on }, icon = if (on) Ic.bellFill else Ic.bell)
            }
        }
    }
}
@Composable
private fun StatusLine(icon: Int, text: String, buttons: @Composable () -> Unit) = Beside(gap = 18.dp, inset = if (Metrics.tv) 14.dp else 28.dp, words = {
    Row(Modifier.padding(vertical = 4.dp), Arrangement.spacedBy(10.dp)) { Sign(icon, 18.dp, color = Color.text3); Txt(text, 14, color = Color.text2) }
}, actions = buttons)

/** Окна заявки и слежения страницы тайтла: model.wantsAsk и model.wantsFollow */
@Composable
fun TitleAsks(model: TitleModel) {
    if (model.value == null) return
    if (model.wantsAsk) AskSheet(model) { model.wantsAsk = false }
    if (model.wantsFollow) FollowSheet(model) { model.wantsFollow = false }
}

/** Какие сезоны добавить */
@Composable
private fun AskSheet(model: TitleModel, onClose: () -> Unit) = Panel(L("Попросить"), onClose, full = true) {
    val app = LocalApp.current
    val turn = remember { Turn(app) }
    val seasons = model.value?.rest?.seasons.orEmpty()
    // Спецвыпуски просят только нарочно
    val all = remember(seasons) { seasons.map { it.number }.filter { it > 0 }.toSet() }
    var picked by remember { mutableStateOf(model.season?.takeIf { model.value?.available == true }?.let(::setOf) ?: all) }
    var note by remember { mutableStateOf("") }
    val whole = picked.containsAll(all)
    Column(verticalArrangement = Arrangement.spacedBy(22.dp)) {
        if (seasons.size > 1) Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            FieldLabel(L("Какие сезоны"))
            val chips = listOf(Triple(L("Все сезоны"), whole) { picked = if (whole) emptySet() else all }) + seasons.map { s -> Triple(Format.season(s), s.number in picked) { picked = if (s.number in picked) picked - s.number else picked + s.number } }
            BoxWithConstraints {
                val n = maxOf(2, ((maxWidth + 8.dp) / 148.dp).toInt())
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (row in chips.chunked(n)) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        for ((text, on, run) in row) Chip(text, on, Modifier.weight(1f), run)
                        repeat(n - row.size) { Box(Modifier.weight(1f)) }
                    }
                }
            }
        }
        if (!Metrics.tv) Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            FieldLabel(L("Пожелание"))
            InputField(note, { note = it }, L("Пожелание"), hint = L("Например, какая нужна озвучка"), limit = 300)
        }
        PlayButton(L("Попросить"), { turn.go { if (app.ask(model.id, if (whole) emptyList() else picked.sorted(), note.trim())) onClose() } }, wide = !Metrics.tv, enabled = picked.isNotEmpty() || all.isEmpty(), busy = turn.busy)
    }
}
@Composable
private fun Chip(text: String, on: Boolean, modifier: Modifier, run: () -> Unit) = Press(run, modifier, selected = on, lit = Lit.Row, align = Alignment.Center) { focused ->
    Row(Modifier.fillMaxWidth().then(if (focused) Modifier else Modifier.background(if (on) Color.fill3 else Color.fill1)).heightIn(min = 48.dp).padding(horizontal = 12.dp), Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally), Alignment.CenterVertically) {
        if (on) Sign(Ic.check, 16.dp)
        Txt(text, 14, Semi, alpha = if (on) 1f else 0.72f, lines = 1)
    }
}

/** За чем следить и что делать с найденным. Профиль качества выбирают на сайте */
@Composable
private fun FollowSheet(model: TitleModel, onClose: () -> Unit) = Panel(L("Следить"), onClose, full = true) {
    val app = LocalApp.current
    val turn = remember { Turn(app) }
    val follow = model.value?.follow
    val seasons = model.value?.rest?.seasons.orEmpty()
    val series = model.value?.card?.kind == Kind.series
    var mode by remember { mutableStateOf(follow?.mode ?: FollowMode.all) }
    var action by remember { mutableStateOf(follow?.action ?: FollowAction.download) }
    var season by remember { mutableStateOf(follow?.season ?: model.season ?: seasons.lastOrNull()?.number) }
    fun go(work: suspend () -> Boolean) = turn.go { if (work()) onClose() }
    Column(verticalArrangement = Arrangement.spacedBy(24.dp)) {
        if (series) Column {
            FieldLabel(L("Что искать"))
            Choice(L("Всё"), L("Вышедшее сейчас и\u00A0новые серии, как только появятся"), mode == FollowMode.all) { mode = FollowMode.all }
            Choice(L("Только новое"), L("То, что выйдет с\u00A0этого дня"), mode == FollowMode.future) { mode = FollowMode.future }
            Choice(L("Только недостающее"), L("Заполним пропуски и\u00A0остановимся"), mode == FollowMode.missing) { mode = FollowMode.missing }
            if (seasons.isNotEmpty()) Choice(L("Один сезон"), L("Остальные сезоны не\u00A0трогаем"), mode == FollowMode.season) { mode = FollowMode.season }
            if (mode == FollowMode.season) {
                Pick(L("Сезон"), season, seasons.map { it.number to Format.season(it) }) { season = it }
                follow?.seasons?.filter { it != season }?.takeIf { it.isNotEmpty() }?.let {
                    Txt(L("Сейчас ищем ещё сезоны из\u00A0заявок: %@. Останется только выбранный.", Format.ranges(it)), 13, modifier = Modifier.padding(top = 8.dp), color = Color.text3)
                }
            }
        }
        Column {
            FieldLabel(L("Что делать с\u00A0найденным"))
            Choice(L("Скачивать"), L("Останется в\u00A0медиатеке"), action == FollowAction.download) { action = FollowAction.download }
            Choice(L("Только смотреть"), L("Место займёт только просмотренное"), action == FollowAction.watch) { action = FollowAction.watch }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(18.dp), verticalAlignment = Alignment.CenterVertically) {
            PlayButton(if (follow == null) L("Следить") else L("Сохранить"), { go { app.follow(model.id, if (series) mode else FollowMode.all, season, action, follow?.profileId) } }, busy = turn.busy)
            if (follow != null) TextButton(L("Больше не\u00A0следить"), { go { app.unfollow(model.id) } }, quiet = true)
        }
    }
}
/** Один из нескольких с пояснением: выбранный отмечен галочкой */
@Composable
private fun Choice(name: String, sub: String, on: Boolean, pick: () -> Unit) = Column {
    Press(pick, Modifier.fillMaxWidth(), selected = on, role = androidx.compose.ui.semantics.Role.RadioButton) { focused ->
        Row(Modifier.fillMaxWidth().heightIn(min = 54.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) { Txt(name, 16); Txt(sub, 13, alpha = 0.6f) }
            if (on) Sign(Ic.check, 20.dp, color = if (focused) Color.Black else Color.amber)
        }
    }
    if (!Metrics.tv) Hair()
}

// Все заявки

@Composable
fun RequestsScreen() {
    val app = LocalApp.current
    val loader = keep { Loader<List<TitleRequest>>() }
    var refusing by remember { mutableStateOf<TitleRequest?>(null) }
    val decides = app.me?.canApprove == true
    suspend fun load() = loader.load(app) { it.get("/api/requests") }
    LaunchedEffect(app.revision) { load() }

    val all = loader.value
    Screen(L("Заявки"), column = 720.dp, refresh = { load() }) {
        if (all == null) return@Screen item { loader.error?.let { FailView(it) { app.go { load() } } } ?: LoadingView() }
        if (all.isEmpty()) return@Screen item { MessageView(Ic.hand, L("Заявок нет"), if (decides) L("Здесь появится то, что попросят добавить зрители") else L("Найдите фильм или сериал и\u00A0нажмите «Попросить»")) }
        val (waits, rest) = all.partition { it.state == RequestState.pending }
        group(L("Ждут ответа"), waits, decides) { refusing = it }
        group(L("Разобранные"), rest, decides) { refusing = it }
    }
    refusing?.let { RefuseSheet(it) { refusing = null } }
}
private fun LazyListScope.group(title: String, list: List<TitleRequest>, decides: Boolean, refuse: (TitleRequest) -> Unit) {
    if (list.isEmpty()) return
    item(title) { Txt(title, 20, Semi, Modifier.padding(top = 12.dp, bottom = 12.dp).semantics { heading() }, color = Color.text1) }
    items(list, { it.id }) { r -> Column(Modifier.animateItem()) { if (!Metrics.tv) Hair(); RequestRow(r, decides) { refuse(r) } } }
    item("$title/end") { Box(Modifier.padding(bottom = 20.dp)) }
}

/** Отказ с причиной: её увидит тот, кто просил */
@Composable
private fun RefuseSheet(r: TitleRequest, onClose: () -> Unit) = Panel(L("Отклонить"), onClose, full = true) {
    val app = LocalApp.current
    var why by remember { mutableStateOf("") }
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Txt(r.title.title, 19, Semi, color = Color.text1)
        InputField(why, { why = it }, L("Причина, её увидит автор заявки"), limit = 300)
        GhostButton(L("Отклонить"), { onClose(); app.go { app.decline(r, why.trim()) } }, wide = !Metrics.tv, danger = true)
    }
}

@Composable
private fun RequestRow(r: TitleRequest, decides: Boolean, refuse: () -> Unit) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val turn = remember { Turn(app) }
    val about = @Composable {
        Press({ open(Route.Title(r.title.id, r.title)) }, Modifier.fillMaxWidth()) {
            Row(Modifier.fillMaxWidth().padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 12.dp), Arrangement.spacedBy(14.dp)) {
                Picture(r.title.poster ?: r.title.backdrop, 48.dp, Modifier.size(48.dp, 72.dp).clip(RoundedCornerShape(4.dp)))
                Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
                    Txt(r.title.title, 16, Semi, lines = 2)
                    val what = if (r.title.kind == Kind.movie) Format.kind(Kind.movie, r.title.anime) else Format.seasons(r.seasons) ?: L("Все сезоны")
                    Txt(listOfNotNull(what, r.user.name.takeIf { decides }, Format.ago(r.createdAt)).joinToString(" · "), 13, alpha = 0.56f)
                    r.note?.let { Txt(L("«%@»", it), 13, alpha = 0.72f) }
                    val state = when (r.state) { RequestState.approved -> L("Одобрена, ищем"); RequestState.declined -> L("Отклонена"); RequestState.available -> L("Уже на\u00A0сервере"); RequestState.pending, RequestState.unknown -> null }
                    if (state != null) Txt(listOfNotNull(state, r.reason).joinToString(" · "), 13, alpha = 0.72f)
                }
            }
        }
    }
    if (r.state != RequestState.pending) return about()
    Beside(gap = 20.dp, inset = 62.dp, least = 300.dp, under = 10.dp, words = about) {
        if (decides) {
            GhostButton(L("Одобрить"), { turn.go { app.approve(r) } }, compact = true)
            TextButton(L("Отклонить"), { turn.go { app.decline(r) } }, quiet = true)
            Box {
                var more by remember { mutableStateOf(false) }
                SignButton(Ic.more, L("Ещё: %@", r.title.title), { more = true }, side = 48.dp)
                Menu(more, { more = false }, listOf(
                    Item(L("Одобрить без скачивания"), Ic.playLine) { turn.go { app.approve(r, FollowAction.watch) } },
                    Item(L("Отклонить с\u00A0причиной…"), Ic.chatText, run = refuse),
                ), r.title.title)
            }
        } else TextButton(L("Отменить заявку"), { turn.go { app.cancel(r) } }, quiet = true)
    }
}
