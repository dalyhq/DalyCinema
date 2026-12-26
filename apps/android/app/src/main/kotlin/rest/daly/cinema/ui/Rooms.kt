package rest.daly.cinema.ui

import android.content.ClipData
import android.content.Context
import android.content.Intent
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Complaint
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.Friend
import rest.daly.cinema.core.FriendList
import rest.daly.cinema.core.Invite
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Room
import rest.daly.cinema.core.RoomPerson
import rest.daly.cinema.core.body
import rest.daly.cinema.player.PlayerModel
import rest.daly.cinema.player.Together

/** «Смотрят вместе»: открытые комнаты. На телевизоре это единственный вход, ссылку там не открыть */
@Composable
fun RoomShelf(onFocus: BackdropFocus? = null) {
    val app = LocalApp.current
    if (app.rooms.isEmpty()) return
    Shelf(L("Смотрят вместе")) {
        items(app.rooms, { it.id }) { r ->
            val sub = listOfNotNull(r.host.name, Format.people(r.people.size), r.episode?.let { Format.episode(app.safe(it)) }).joinToString(" · ")
            val still = r.episode?.takeIf { !app.hides(it) }?.still
            MediaCard(still ?: r.title.backdrop ?: r.title.poster, Metrics.still, 16f / 9, r.title.title, sub, { app.go { app.join(r.id) } }, label = L("Присоединиться: %@, %@", r.title.title, sub), onFocus = onFocus?.let { { it(r.title.backdrop) } }) {
                Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.25f)))
                Sign(Ic.people, 28.dp, Modifier.align(Alignment.Center), Color.White)
            }
        }
    }
}

/** На странице тайтла: кто-то уже смотрит его и зовёт */
@Composable
fun JoinRoom(titleId: String, wide: Boolean = false) {
    val app = LocalApp.current
    val r = app.rooms.firstOrNull { it.title.id == titleId } ?: return
    GhostButton(L("Присоединиться: %@", r.host.name), { app.go { app.join(r.id) } }, icon = Ic.people, wide = wide)
}

/** Пока экран открыт, знаем, кто сейчас смотрит вместе */
@Composable
fun WatchRooms() {
    val app = LocalApp.current
    val owner = LocalLifecycleOwner.current
    if (!app.playerVisible) LaunchedEffect(app.me?.id) { owner.repeatOnLifecycle(Lifecycle.State.RESUMED) { while (true) { app.refreshRooms(); delay(15_000) } } }
}

/** Строка поверх видео: кого ждём или что связь прервалась */
@Composable
fun RoomNote(t: Together) {
    if (t.room == null) return
    val text = if (!t.linked) L("Связь прервалась, подключаемся…") else if (t.waits.isEmpty()) return else L("Ждём: %@", t.waits.joinToString(", "))
    Row(Modifier.background(Color.Black.copy(alpha = 0.72f), RoundedCornerShape(10.dp)).heightIn(min = 40.dp).padding(horizontal = 14.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Spin(18.dp, Color.White)
        Txt(text, 14, fixed = true, lines = 1)
    }
}

/** Кто в комнате, приглашение, чат и выход */
@Composable
fun RoomPanel(model: PlayerModel, modifier: Modifier = Modifier, first: FocusRequester? = null) {
    val app = LocalApp.current
    var busy by remember { mutableStateOf(false) }
    var closing by remember { mutableStateOf(false) }
    var asked by remember { mutableStateOf<Complaint?>(null) }
    val t = model.together
    val r = t?.room
    val start = if (first != null) Modifier.focusRequester(first) else Modifier
    when {
        t == null -> Column(modifier.widthIn(max = 420.dp), Arrangement.spacedBy(18.dp)) {
            Txt(L("По\u00A0ссылке откроется то же место. Пауза, перемотка и\u00A0скорость — общие для всех."), 14, color = Color.text2)
            PlayButton(L("Смотреть вместе"), { busy = true; app.go { model.startRoom(); busy = false } }, start, Ic.people, wide = !Metrics.tv, busy = busy)
        }
        r == null -> Box(modifier.fillMaxWidth().padding(vertical = 40.dp), Alignment.Center) { Spin(28.dp) }
        // Панель низкая и широкая, а писать с пульта неудобно: здесь люди, реакции и выход
        Metrics.tv -> Row(modifier.fillMaxWidth(), Arrangement.spacedBy(56.dp)) {
            Column(Modifier.widthIn(min = 200.dp, max = 300.dp).focusGroup(), Arrangement.spacedBy(4.dp)) { for (p in r.people) Member(p, r, true) { asked = it } }
            Column(Modifier.weight(1f), Arrangement.spacedBy(8.dp)) {
                Reactions(t, start)
                Row(Modifier.focusGroup(), Arrangement.spacedBy(6.dp)) {
                    TextButton(L("Смотреть отдельно"), model::leaveRoom)
                    if (t.isHost) TextButton(L("Закрыть для всех"), { closing = true }, enabled = !busy)
                }
                Row(Modifier.focusGroup(), Arrangement.spacedBy(6.dp)) {
                    TextButton(if (model.stickers.on) L("Стикеры: да") else L("Стикеры: нет"), { model.stickers.on = !model.stickers.on }, quiet = true)
                    TextButton(if (model.chatOver.on) L("Чат поверх видео: да") else L("Чат поверх видео: нет"), { model.chatOver.on = !model.chatOver.on }, quiet = true)
                }
            }
        }
        else -> Column(modifier, Arrangement.spacedBy(8.dp)) {
            // Только что открыли: следующее дело — позвать остальных
            var inviting by remember { mutableStateOf(r.people.size < 2 && t.isHost) }
            val several = r.people.size > 1
            LaunchedEffect(several) { if (several) inviting = false }
            var menu by remember { mutableStateOf(false) }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f).horizontalScroll(rememberScrollState()), Arrangement.spacedBy(14.dp)) { for (p in r.people) Member(p, r, r.people.size < 3) { asked = it } }
                SignButton(Ic.personAdd, L("Позвать"), { inviting = !inviting }, side = 48.dp, color = if (inviting) Color.amber else Color.text1)
                Box {
                    SignButton(Ic.more, L("Комната"), { menu = true }, side = 48.dp)
                    Menu(menu, { menu = false }, listOfNotNull(
                        Item(L("Чат поверх видео"), on = model.chatOver.on) { model.chatOver.on = !model.chatOver.on },
                        Item(L("Стикеры на экране"), on = model.stickers.on) { model.stickers.on = !model.stickers.on },
                        Item(L("Звук стикеров"), on = model.stickerSound.on) { model.stickerSound.on = !model.stickerSound.on },
                        Item(L("Смотреть отдельно"), Ic.exit) { model.leaveRoom() },
                        if (t.isHost) Item(L("Закрыть для всех"), Ic.xCircle, danger = true) { closing = true } else null,
                    ))
                }
            }
            if (inviting) InviteBlock(model, r)
            if (!t.linked) Txt(L("Связь прервалась, подключаемся…"), 13, color = Color.text2)
            ChatView(model, t, Modifier.weight(1f)) { asked = it }
        }
    }
    asked?.let { c -> ComplaintSheet(c, { asked = null }) { model.together?.drop(c.userId) } }
    if (closing) Ask(L("Закрыть комнату для всех?"), { closing = false }, answers = listOf(Item(L("Закрыть для всех"), danger = true) { busy = true; app.go { model.closeRoom(); busy = false } }))
}

/** Пожаловаться и заблокировать; пусто — на себя или там, где жалоб нет */
@Composable
internal fun complaints(about: Complaint, ask: (Complaint) -> Unit): List<Item> {
    val me = LocalApp.current.me
    if (me?.safety != true || about.userId == me.id) return emptyList()
    return listOf(Item(L("Пожаловаться…"), Ic.report) { ask(about) }, Item(L("Заблокировать…"), Ic.block, danger = true) { ask(about.copy(act = Complaint.Act.block)) })
}

/** Нажатие на человека — единственный путь пожаловаться с телевизора: ленты сообщений там нет */
@Composable
private fun Member(p: RoomPerson, r: Room, named: Boolean, ask: (Complaint) -> Unit) {
    val items = complaints(Complaint(p.id, p.name, r.id), ask)
    val mine = p.id == LocalApp.current.me?.id
    val face = @Composable { m: Modifier ->
        Row(m.heightIn(min = 48.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Avatar(p.name, p.avatarUrl, 28.dp, Modifier.alpha(if (p.ready) 1f else 0.5f))
            if (named) Txt(p.name, 13, Medium, Modifier.widthIn(max = 160.dp), alpha = if (p.ready) 0.72f else 0.56f, lines = 1)
            if (!p.ready) Spin(16.dp)
        }
    }
    val label = if (mine) L("%@, это вы", p.name) else p.name
    val how = if (p.ready) L("на\u00A0месте") else L("загружается")
    if (items.isEmpty()) return face(Modifier.padding(horizontal = if (Metrics.tv) 10.dp else 0.dp).clearAndSetSemantics { contentDescription = label; stateDescription = how })
    var open by remember { mutableStateOf(false) }
    Box { Press({ open = true }, label = "$label, $how") { face(Modifier.padding(horizontal = if (Metrics.tv) 10.dp else 0.dp).clearAndSetSemantics {}) }; Menu(open, { open = false }, items, p.name) }
}

@Composable
private fun InviteBlock(model: PlayerModel, r: Room) {
    val app = LocalApp.current
    val context = LocalContext.current
    val clip = LocalClipboard.current
    val scope = rememberCoroutineScope()
    var friends by remember { mutableStateOf<List<Friend>>(emptyList()) }
    var called by remember { mutableStateOf<Set<String>>(emptySet()) }
    var busy by remember { mutableStateOf(false) }
    var copied by remember { mutableStateOf(false) }
    // Друзей может не быть, а ссылка есть всегда
    LaunchedEffect(Unit) { try { friends = app.api?.get<FriendList>("/api/friends")?.sorted.orEmpty().filter { it.here }.sortedBy { !it.online } } catch (_: ApiError) {} }
    Column(Modifier.padding(bottom = 4.dp), Arrangement.spacedBy(8.dp)) {
        val free = friends.filter { f -> r.people.none { it.id == f.id } }
        if (free.isNotEmpty()) Column(Modifier.heightIn(max = 168.dp).verticalScroll(rememberScrollState())) {
            for (f in free) Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                FriendFace(f.name, f.avatarUrl, f.online, 30.dp)
                Txt(f.name, 15, Medium, Modifier.weight(1f), lines = 1)
                if (f.id in called) { Sign(Ic.check, 16.dp, color = Color.text2); Txt(L("Позвали"), 13, color = Color.text2) }
                else TextButton(L("Позвать"), { busy = true; app.go { try { app.api?.call("POST", "/api/rooms/${r.id}/invite", body("userId" to f.id)); called = called + f.id } catch (e: ApiError) { model.problem(e) }; busy = false } }, enabled = !busy)
            }
        }
        val link = app.api?.base?.let { Invite.link(r, it) }?.toString()
        if (link != null) Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            // Из кинозала чужое окно не открыть: там остаётся скопировать
            if (LocalStage.current == null) GhostButton(L("Отправить ссылку"), { model.stepsOut = true; share(context, r.title.title, L("Смотрим вместе: %@", r.title.title) + "\n" + link) }, icon = Ic.share, compact = true)
            SignButton(if (copied) Ic.check else Ic.link, if (copied) L("Ссылка скопирована") else L("Скопировать ссылку"), { scope.launch { clip.setClipEntry(ClipData.newPlainText(r.title.title, link).toClipEntry()); copied = true; delay(2000); copied = false } }, side = 48.dp, fill = Color.fill2)
        }
        Hair()
    }
}
private fun share(c: Context, subject: String, text: String) =
    c.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_SUBJECT, subject).putExtra(Intent.EXTRA_TEXT, text), null))
