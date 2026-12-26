package rest.daly.cinema.ui

import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Loader
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Blocked
import rest.daly.cinema.core.Complaint
import rest.daly.cinema.core.L

/** Два пункта меню у чужого сообщения и у человека; выбранное показывает `ComplaintSheet`. Старый сервер такого не умеет — их нет */
fun complaintItems(app: AppModel, about: Complaint, ask: (Complaint) -> Unit): List<Item> = if (app.me?.safety != true || about.userId == app.me?.id) emptyList() else listOf(
    Item(L("Пожаловаться…"), Ic.report) { ask(about.copy(act = Complaint.Act.report)) },
    Item(L("Заблокировать…"), Ic.block, danger = true) { ask(about.copy(act = Complaint.Act.block)) },
)

/** Вопрос после выбора в меню: за что жалуются или точно ли блокируют — решает `what.act`. onDone — сервер принял: заблокированного пора убрать с экрана */
@Composable
fun ComplaintSheet(what: Complaint, onClose: () -> Unit, onDone: () -> Unit = {}) {
    val app = LocalApp.current
    fun send(done: String, work: suspend () -> Unit) { app.go { try { work(); app.say(done); onDone() } catch (e: ApiError) { app.handle(e) } } }
    if (what.act == Complaint.Act.report) Ask(L("Пожаловаться: %@", what.name), onClose, L("Жалобу увидит администратор сервера."), Complaint.Reason.entries.map { r ->
        Item(r.title) { send(L("Жалоба отправлена администратору")) { app.api?.call("POST", "/api/reports", what.body(r)) } }
    }) else Ask(
        L("Заблокировать: %@?", what.name), onClose, L("Вы\u00A0не\u00A0увидите его сообщений, а\u00A0он не\u00A0сможет дружить и\u00A0звать вас. Вернуть можно в\u00A0настройках аккаунта."),
        listOf(Item(L("Заблокировать"), danger = true) { send(L("Заблокировано: %@", what.name)) { app.api?.call("PUT", "/api/blocks/${what.userId}") } }),
    )
}

/** Настройки → Аккаунт → «Заблокированные» */
@Composable
fun BlockedScreen() {
    val app = LocalApp.current
    val list = keep { Loader<List<Blocked>>() }
    suspend fun load() = list.load(app) { it.get("/api/blocks") }
    LaunchedEffect(app.revision) { load() }
    fun restore(p: Blocked) { app.go { try { app.api?.call("DELETE", "/api/blocks/${p.id}"); list.mutate { all -> all.filter { it.id != p.id } } } catch (e: ApiError) { app.handle(e) } } }

    val people = list.value
    Screen(L("Заблокированные"), column = Metrics.column, refresh = { load() }) {
        if (people == null) return@Screen item { list.error?.let { FailView(it) { app.go { load() } } } ?: LoadingView() }
        if (people.isEmpty()) return@Screen item { MessageView(Ic.block, L("Вы\u00A0никого не\u00A0заблокировали")) }
        items(people, { it.id }) { p ->
            val label = L("Вернуть: %@", p.name)
            // На телевизоре нажимается вся строка: действие у неё одно
            if (Metrics.tv) PersonRow(p.name, p.avatarUrl, note = L("Вернуть"), label = label, onClick = { restore(p) })
            else androidx.compose.foundation.layout.Column(Modifier.animateItem()) {
                PersonRow(p.name, p.avatarUrl) { TextButton(L("Вернуть"), { restore(p) }, Modifier.semantics { contentDescription = label }.padding(start = 8.dp), quiet = true) }
                Hair()
            }
        }
    }
}
