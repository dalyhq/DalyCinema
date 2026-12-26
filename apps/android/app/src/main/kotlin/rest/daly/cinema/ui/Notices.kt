package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Notice
import rest.daly.cinema.core.NoticeKind

/** Колокольчик в шапке: точка — есть непрочитанное */
@Composable
fun NoticeBell() {
    val open = LocalOpen.current
    val unread = LocalApp.current.inbox.unread
    Box {
        SignButton(Ic.bell, L("Уведомления"), { open(Route.Notices) }, Modifier.semantics { if (unread > 0) stateDescription = L("%@ новых", unread) }, side = 48.dp)
        if (unread > 0) Box(Modifier.align(Alignment.Center).offset(8.dp, (-9).dp).size(8.dp).background(Color.amber, CircleShape))
    }
}

@Composable
fun NoticesScreen() {
    val app = LocalApp.current
    val open = LocalOpen.current
    val context = LocalContext.current
    val inbox = app.inbox
    LaunchedEffect(Unit) { inbox.refresh(app) }
    val readAll = { app.go { inbox.read(app) }; Unit }
    fun go(n: Notice) {
        app.go { inbox.read(app, listOf(n.id)) }
        val r = app.route(n.href, n.kind)
        if (r != null) return open(r)
        if (n.kind == NoticeKind.invite) return
        if (Metrics.tv) return app.say(L("Это настраивают на\u00A0сайте"))
        // Чужой адрес с сервера никуда не ведёт
        if (n.href.startsWith("/") && !n.href.startsWith("//")) app.api?.resolve(n.href)?.let { openPage(context, it.toString()) }
    }
    val list = inbox.items
    val fresh = inbox.unread > 0
    Screen(L("Уведомления"), column = Metrics.column, actions = { if (fresh) TextButton(L("Прочитать все"), readAll, Modifier.padding(end = 10.dp), quiet = true) }, refresh = { inbox.refresh(app) }) {
        if (list == null) return@Screen item { inbox.error?.let { FailView(it) { app.go { inbox.refresh(app) } } } ?: LoadingView() }
        if (list.isEmpty()) return@Screen item { MessageView(Ic.bell, L("Новостей пока нет")) }
        if (Metrics.tv && fresh) item("all") { GhostButton(L("Прочитать все"), readAll, Modifier.padding(bottom = 12.dp), compact = true) }
        items(list, { it.id }) { NoticeRow(it) { go(it) } }
    }
}

@Composable
private fun NoticeRow(n: Notice, onClick: () -> Unit) = Column {
    Press(onClick, Modifier.fillMaxWidth().semantics { if (!n.read) stateDescription = L("новое") }) { focused ->
        Row(Modifier.fillMaxWidth().padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 12.dp), Arrangement.spacedBy(14.dp)) {
            Box(Modifier.size(44.dp, 62.dp).clip(RoundedCornerShape(4.dp)).background(Color.ink2), Alignment.Center) {
                if (n.image != null) Picture(n.image, 44.dp, Modifier.fillMaxSize()) else Sign(sign(n.kind), 22.dp, color = Color.text2)
            }
            Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
                Txt(n.title, 15, Semi, alpha = if (n.read) 0.72f else 1f)
                Txt(n.text, 14, alpha = 0.72f)
                Txt(Format.ago(n.at), 12, alpha = 0.56f)
            }
            if (!n.read) Box(Modifier.padding(top = 6.dp).size(8.dp).background(if (focused) Color.Black else Color.amber, CircleShape))
        }
    }
    if (!Metrics.tv) Hair()
}
private fun sign(k: NoticeKind) = when (k) {
    NoticeKind.episode -> Ic.playCircle
    NoticeKind.available -> Ic.checkCircle
    NoticeKind.request -> Ic.hand
    NoticeKind.approved -> Ic.like
    NoticeKind.declined -> Ic.xCircle
    NoticeKind.problem -> Ic.alert
    NoticeKind.friend -> Ic.personAdd
    NoticeKind.invite -> Ic.people
    NoticeKind.advice -> Ic.send
    NoticeKind.released -> Ic.film
    NoticeKind.unknown -> Ic.bell
}
