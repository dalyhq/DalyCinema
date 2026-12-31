package rest.daly.cinema.ui

import android.content.Context
import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.TitleModel
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Complaint
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.FoundPerson
import rest.daly.cinema.core.Friend
import rest.daly.cinema.core.FriendAnswer
import rest.daly.cinema.core.FriendBrief
import rest.daly.cinema.core.FriendList
import rest.daly.cinema.core.FriendPage
import rest.daly.cinema.core.FriendRelation
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Score
import rest.daly.cinema.core.SharedFriends
import rest.daly.cinema.core.TitleCard
import rest.daly.cinema.core.TitleFriend
import rest.daly.cinema.core.body

/** Лицо друга; точка — он сейчас в сети */
@Composable
fun FriendFace(name: String, url: String?, online: Boolean = false, size: Dp = 40.dp) = Box {
    Avatar(name, url, size)
    if (online) Box(Modifier.align(Alignment.BottomEnd).size(size * 0.3f).background(Color.Black, CircleShape).padding(2.dp).background(Color.online, CircleShape))
}

/** Человек строкой: лицо, имя, чем занят и что можно сделать. `least` — место, без которого имя уступает кнопкам и они встают ниже */
@Composable
fun PersonRow(
    name: String, url: String?, modifier: Modifier = Modifier, online: Boolean = false, note: String? = null, bright: Boolean = false, least: Dp = 120.dp, label: String? = null,
    onClick: (() -> Unit)? = null, actions: (@Composable () -> Unit)? = null,
) {
    val about = @Composable {
        Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            FriendFace(name, url, online)
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                Txt(name, 16, Medium, lines = 1)
                if (note != null) Txt(note, 13, alpha = if (bright) 0.72f else 0.56f, lines = 2)
            }
        }
    }
    val words = @Composable { if (onClick != null) Press(onClick, Modifier.fillMaxWidth(), label = label) { about() } else about() }
    if (actions == null) Box(modifier.fillMaxWidth()) { words() } else Beside(modifier, gap = 8.dp, inset = if (Metrics.tv) 70.dp else 54.dp, least = least, under = 10.dp, words = words, actions = actions)
}

/** Группа людей: заголовок, пояснение, строки через черту */
private fun <T> LazyListScope.people(name: String, list: List<T>, key: (T) -> String, title: String? = null, note: String? = null, top: Dp = 32.dp, row: @Composable (T) -> Unit) {
    if (list.isEmpty()) return
    item("$name/head") {
        Column(Modifier.padding(top = if (title == null) 8.dp else top, bottom = if (title == null) 0.dp else 10.dp), Arrangement.spacedBy(2.dp)) {
            if (title != null) Txt(title, 19, Semi, Modifier.semantics { heading() }, color = Color.text1)
            if (note != null) Txt(note, 13, color = Color.text3)
        }
    }
    items(list, { "$name/${key(it)}" }) { x -> Column(Modifier.animateItem()) { if (!Metrics.tv) Hair(); row(x) } }
}

/** Действия с друзьями: одно за раз, после него список приходит заново */
private class FriendsModel {
    val list = Loader<FriendList>()
    private var busy = false
    suspend fun load(app: AppModel) = list.load(app) { it.get("/api/friends") }
    fun accept(app: AppModel, p: FriendBrief) = run(app) {
        it.send<FriendAnswer>("PUT", "/api/friends/${p.id}", body())
        app.say(L("Теперь вы\u00A0друзья: %@", p.name))
    }
    fun drop(app: AppModel, id: String) = run(app) { it.call("DELETE", "/api/friends/$id") }
    private fun run(app: AppModel, work: suspend (Api) -> Unit) {
        val api = app.api ?: return
        if (busy) return
        busy = true
        app.go { try { work(api); load(app) } catch (e: ApiError) { app.handle(e) } finally { busy = false } }
    }
}

@Composable
fun FriendsScreen() {
    val app = LocalApp.current
    val open = LocalOpen.current
    val model = keep { FriendsModel() }
    var adding by remember { mutableStateOf(false) }
    var parting by remember { mutableStateOf<FriendBrief?>(null) }
    val owner = LocalLifecycleOwner.current
    // Кто что смотрит, меняется само
    LaunchedEffect(app.revision) { owner.repeatOnLifecycle(Lifecycle.State.RESUMED) { while (true) { model.load(app); delay(30_000) } } }

    val v = model.list.value
    Screen(L("Друзья"), column = Metrics.column, actions = { SignButton(Ic.personAdd, L("Добавить друга"), { adding = true }, side = 48.dp) }, refresh = { model.load(app) }) {
        if (v == null) return@Screen item { model.list.error?.let { FailView(it) { app.go { model.load(app) } } } ?: LoadingView() }
        if (Metrics.tv && !v.isEmpty) item("add") { GhostButton(L("Добавить друга"), { adding = true }, icon = Ic.personAdd, compact = true) }
        note(v)?.let { item("note") { Txt(it, 14, modifier = Modifier.padding(top = 8.dp, bottom = 24.dp), color = Color.text2) } }
        people("in", v.incoming, { it.id }, L("Хотят дружить"), top = if (Metrics.tv) 24.dp else 8.dp) { p ->
            PersonRow(p.name, p.avatarUrl, note = Format.ago(p.since)) {
                PlayButton(L("Принять"), { model.accept(app, p) }, compact = true)
                TextButton(L("Отклонить"), { model.drop(app, p.id) }, quiet = true)
            }
        }
        if (v.isEmpty) item("empty") { MessageView(Ic.people, L("Пока нет друзей"), L("Друзья видят, кто что смотрит, советуют кино и\u00A0зовут посмотреть вместе."), action = L("Добавить друга")) { adding = true } }
        people("friends", v.sorted, { it.id }) { f -> FriendRow(f) { open(Route.Friend(f.id, f.name)) } }
        people("away", v.away, { it.id }, L("Не на\u00A0этом сервере"), v.provider?.let { L("Дружите через %@, но\u00A0этот кинотеатр им не\u00A0открыт.", it) }) { p ->
            PersonRow(p.name, p.avatarUrl) { TextButton(L("Убрать"), { parting = p }, quiet = true) }
        }
        people("out", v.outgoing, { it.id }, L("Ждём ответа")) { p ->
            PersonRow(p.name, p.avatarUrl, note = Format.ago(p.since)) { TextButton(L("Отозвать"), { model.drop(app, p.id) }, quiet = true) }
        }
        app.me?.let { me ->
            item("see") {
                Box(Modifier.padding(top = 32.dp)) {
                    Toggle(L("Друзья видят, что я\u00A0смотрю"), me.settings.friendsSee ?: true, L("Что я\u00A0в\u00A0сети, что смотрю сейчас, мои просмотры и\u00A0что мне нравится.")) { on -> app.updateSettings(body("friendsSee" to on)) }
                }
            }
            // Старый сервер о ней не знает: включать нечего
            me.settings.privateSession?.let { on ->
                item("private") {
                    Toggle(L("Приватная сессия"), on, L("Пока включена, друзья не\u00A0видят, что вы\u00A0смотрите. История и\u00A0«Продолжить» остаются.")) { app.updateSettings(body("privateSession" to it)) }
                }
            }
        }
    }
    if (adding) AddFriend(v?.link, v?.provider) { adding = false; app.go { model.load(app) } }
    parting?.let { p -> PartAsk(p.name, v?.shared, { parting = null }) { model.drop(app, p.id) } }
}

private fun note(v: FriendList): String? {
    val name = v.provider ?: L("провайдер входа")
    return when (v.shared) {
        SharedFriends.login -> L("Чтобы друзья были общими с\u00A0другими приложениями, войдите через %@ на\u00A0сайте кинотеатра ещё раз и\u00A0разрешите доступ к\u00A0списку.", name)
        SharedFriends.down -> L("%@ не\u00A0отвечает, показываем последнее, что знаем.", name)
        SharedFriends.on, SharedFriends.off -> null
    }
}

@Composable
private fun FriendRow(f: Friend, onClick: () -> Unit) {
    val app = LocalApp.current
    val room = f.watching?.roomId
    PersonRow(
        f.name, f.avatarUrl, online = f.online, note = f.status, bright = f.watching != null, onClick = onClick,
        actions = room?.let { { GhostButton(L("Присоединиться"), { app.go { app.join(it) } }, Modifier.semantics { contentDescription = L("Присоединиться: %@", f.name) }, compact = true) } },
    )
}

@Composable
private fun PartAsk(name: String, shared: SharedFriends?, onClose: () -> Unit, part: () -> Unit) = Ask(
    L("Убрать из друзей: %@?", name), onClose, (if (shared == SharedFriends.on) L("Дружба закончится и\u00A0в\u00A0других приложениях. ") else "") + L("Уведомление об\u00A0этом не\u00A0придёт."),
    listOf(Item(L("Убрать"), danger = true, run = part)),
)

@Composable
fun FriendScreen(id: String, name: String) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val back = LocalBack.current
    val page = keep { Loader<FriendPage>() }
    var parting by remember { mutableStateOf(false) }
    var more by remember { mutableStateOf(false) }
    var asked by remember { mutableStateOf<Complaint?>(null) }
    suspend fun load() = page.load(app) { it.get("/api/friends/$id") }
    LaunchedEffect(app.revision) { load() }

    val v = page.value
    val part = Item(L("Убрать из\u00A0друзей"), Ic.minusCircle) { parting = true }
    val menu = @Composable {
        Box {
            SignButton(Ic.more, L("Ещё"), { more = true }, side = 48.dp)
            // На телевизоре «Убрать» стоит кнопкой рядом
            Menu(more, { more = false }, (if (Metrics.tv) emptyList() else listOf(part)) + complaintItems(app, Complaint(id, v?.friend?.name ?: name)) { asked = it }, v?.friend?.name ?: name)
        }
    }
    // Имя крупно стоит на самой странице: в шапке оно появляется, когда страницу прокрутили
    Screen(v?.friend?.name ?: name, under = v != null, gap = 32.dp, actions = { if (v != null) menu() }, refresh = { load() }) {
        if (v == null) return@Screen item { page.error?.let { FailView(it) { app.go { load() } } } ?: LoadingView() }
        item("who") {
            Column(Modifier.padding(horizontal = Metrics.pad).padding(top = if (Metrics.tv) 32.dp else barTop() + 8.dp), Arrangement.spacedBy(18.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(18.dp), verticalAlignment = Alignment.CenterVertically) {
                    FriendFace(v.friend.name, v.friend.avatarUrl, v.friend.online, 72.dp)
                    Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
                        Txt(v.friend.name, 26, Bold, Modifier.semantics { heading() }, color = Color.text1, lines = 2)
                        v.friend.status?.let { Txt(it, 14, color = Color.text2) }
                    }
                }
                val w = v.friend.watching
                if (w != null || Metrics.tv) Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (w?.roomId != null) PlayButton(L("Присоединиться"), { app.go { app.join(w.roomId!!) } }, icon = Ic.people)
                    else if (w != null) GhostButton(L("Что это"), { open(Route.Title(w.title.id, w.title)) })
                    if (Metrics.tv) { TextButton(part.text, part.run, quiet = true); if (app.me?.safety == true) menu() }
                }
            }
        }
        if (v.loved.isEmpty() && v.recent.isEmpty()) item("empty") { MessageView(Ic.film, if (v.open) L("Здесь появится то, что посмотрит друг") else L("Просмотры скрыты")) }
        for ((title, list) in listOf(L("Понравилось") to v.loved, L("Недавние просмотры") to v.recent)) if (list.isNotEmpty()) item(title) { Shelf(title) { items(list, { it.id }) { PosterCard(it) } } }
    }
    asked?.let { c -> ComplaintSheet(c, { asked = null }) { if (c.act == Complaint.Act.block) { app.touch(); back?.invoke() } } }
    if (parting) PartAsk(v?.friend?.name ?: name, null, { parting = false }) {
        app.go { try { app.api?.call("DELETE", "/api/friends/$id"); back?.invoke() } catch (e: ApiError) { app.handle(e) } }
    }
}

/** Добавить друга: человек с этого сервера — по имени, любой другой — по ссылке */
@Composable
private fun AddFriend(link: String?, provider: String?, onClose: () -> Unit) = Panel(L("Добавить друга"), onClose, full = true) {
    val app = LocalApp.current
    val context = LocalContext.current
    var q by remember { mutableStateOf("") }
    var found by remember { mutableStateOf<List<FoundPerson>?>(null) }
    var busy by remember { mutableStateOf(false) }
    suspend fun find() { val text = q.trim(); if (text.length > 1) try { found = app.api?.get("/api/friends/search", "q" to text) } catch (e: ApiError) { app.handle(e) } }
    LaunchedEffect(q) { if (q.trim().length > 1) { delay(250); find() } else found = null }
    fun ask(p: FoundPerson) {
        if (busy) return
        busy = true
        app.go {
            try {
                val r: FriendAnswer? = app.api?.send("PUT", "/api/friends/${p.id}", body())
                app.say(if (r?.relation == FriendRelation.friend) L("Теперь вы\u00A0друзья: %@", p.name) else L("Запрос отправлен: %@", p.name))
                find()
            } catch (e: ApiError) { app.handle(e) } finally { busy = false }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        FieldLabel(L("Имя человека на\u00A0этом сервере"))
        InputField(q, { q = it }, L("Имя"), capital = KeyboardCapitalization.Words)
        found?.let { list ->
            if (list.isEmpty()) Txt(L("Никого с\u00A0таким именем нет"), 14, color = Color.text3)
            Column {
                for (p in list) PersonRow(p.name, p.avatarUrl) {
                    when (p.relation) {
                        FriendRelation.friend -> Txt(L("Уже друзья"), 13, color = Color.text3)
                        FriendRelation.outgoing -> Txt(L("Ждём ответа"), 13, color = Color.text3)
                        FriendRelation.incoming -> GhostButton(L("Принять"), { ask(p) }, compact = true)
                        FriendRelation.none -> GhostButton(L("Дружить"), { ask(p) }, compact = true)
                    }
                }
            }
        }
        if (link != null) Column(Modifier.padding(top = 14.dp), Arrangement.spacedBy(10.dp)) {
            FieldLabel(L("Кого здесь нет"))
            if (Metrics.tv) Txt(L("Отправьте личную ссылку со\u00A0страницы друзей на\u00A0сайте или в\u00A0телефоне."), 14, color = Color.text2)
            else {
                Txt(L("Отправьте ссылку: человек войдёт через %@ и\u00A0станет вашим другом сразу во\u00A0всех приложениях.", provider ?: L("сайт")), 14, color = Color.text2)
                GhostButton(L("Отправить ссылку"), { shareLink(context, link) }, icon = Ic.share)
            }
        }
    }
}

private fun shareLink(c: Context, link: String) = c.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, link), null))

/** «Посоветовать другу»: кому и пара слов */
@Composable
fun AdviseSheet(card: TitleCard, onClose: () -> Unit) = Panel(L("Посоветовать другу"), onClose, full = true) {
    val app = LocalApp.current
    val list = remember { Loader<FriendList>() }
    var note by remember { mutableStateOf("") }
    val sent = remember { mutableStateListOf<String>() }
    var busy by remember { mutableStateOf(false) }
    val start = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        list.load(app) { it.get("/api/friends") }
        // Пульту — сразу к людям: записка необязательна
        if (Metrics.tv) { delay(80); runCatching { start.requestFocus() } }
    }
    fun send(f: Friend) {
        if (busy || f.id in sent) return
        busy = true
        app.go {
            try {
                app.api?.call("POST", "/api/friends/${f.id}/advice", body(*listOfNotNull("titleId" to card.id, note.trim().ifEmpty { null }?.let { "note" to it }).toTypedArray()))
                sent += f.id
            } catch (e: ApiError) { app.handle(e) } finally { busy = false }
        }
    }
    val friends = list.value?.friends?.filter { it.here }
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Txt(card.title, 19, Semi, color = Color.text1)
        if (friends == null) { list.error?.let { Txt(it, 15, color = Color.text3) } ?: Box(Modifier.fillMaxWidth().padding(24.dp), Alignment.Center) { Spin() } }
        else if (friends.isEmpty()) Txt(L("Пока некому советовать: добавьте друзей в\u00A0настройках."), 14, color = Color.text2)
        else {
            InputField(note, { note = it }, L("Записка"), hint = L("Пара слов, если хочется"), limit = 200)
            Column {
                for ((i, f) in friends.withIndex()) {
                    val done = f.id in sent
                    PersonRow(f.name, f.avatarUrl, online = f.online) {
                        // Одна и та же кнопка: замени её словом — и пульт потерял бы место
                        GhostButton(if (done) L("Отправлено") else L("Отправить"), { send(f) }, if (i == 0) Modifier.focusRequester(start) else Modifier, icon = if (done) Ic.check else null, compact = true)
                    }
                }
            }
        }
    }
}

/** Кто из друзей смотрел: одна тихая строка на странице тайтла */
@Composable
fun TitleFriends(model: TitleModel) {
    val list = model.friends
    if (list.isEmpty()) return
    val open = LocalOpen.current
    val label = TitleFriend.line(list)
    var shown by remember { mutableStateOf(false) }
    val line = @Composable {
        Row(Modifier.heightIn(min = if (Metrics.tv) 28.dp else 48.dp).clearAndSetSemantics { contentDescription = label }, Arrangement.spacedBy(7.dp), Alignment.CenterVertically) {
            Row(horizontalArrangement = Arrangement.spacedBy((-7).dp)) { for (f in list.take(3)) Avatar(f.name, f.avatarUrl, 23.dp, Modifier.background(Color.Black, CircleShape).padding(1.5.dp)) }
            val score = Score.friends(list)
            if (score == null) Txt(TitleFriend.brief(list), 15, color = Color.text2, lines = 1)
            else androidx.compose.foundation.text.BasicText(
                buildAnnotatedString { withStyle(SpanStyle(Color.text1, fontWeight = Semi)) { append(Format.rating(score.value)) }; append(" ${score.name ?: L("друзья")}") },
                style = onest(15).copy(color = Color.text2), maxLines = 1,
            )
        }
    }
    if (Metrics.tv) return line()
    Box {
        Press({ shown = true }, label = label) { line() }
        Menu(shown, { shown = false }, list.map { f ->
            Item(listOfNotNull("${f.name}: ${f.status}", f.score?.let { L("оценка %@", it) }).joinToString(", "), sign(f)) { open(Route.Friend(f.id, f.name)) }
        })
    }
}
private fun sign(f: TitleFriend) = if (f.liked > 0) Ic.like else if (f.liked < 0) Ic.dislike else when (f.state) {
    TitleFriend.State.planned -> Ic.bookmark; TitleFriend.State.watched -> Ic.checkCircle; TitleFriend.State.watching -> Ic.playCircle
}
