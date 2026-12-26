package rest.daly.cinema.ui

import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.Loadable
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.OwnAgents
import rest.daly.cinema.core.body

private class ComputersModel {
    val state = Loader<OwnAgents>()
    suspend fun load(app: AppModel) = state.load(app) { it.get("/api/me/agents") }
}

/** Настройки → «Мои компьютеры»: через них плагины ходят от имени человека. Включается на компьютере, здесь — что с ними */
@Composable
fun ComputersScreen() {
    val app = LocalApp.current
    val model = keep { ComputersModel() }
    LaunchedEffect(Unit) { while (true) { model.load(app); delay(10_000) } }
    val s = model.state.value
    val only = app.me?.settings?.onlyOwnAgent == true
    Screen(L("Мои компьютеры"), column = Metrics.column) {
        if (s == null) return@Screen item { Loadable(model.state, { app.go { model.load(app) } }) {} }
        items(s.computers, { it.id }) { c ->
            FactRow(c.name, if (c.main && s.computers.size > 1) L("Основной, %@", status(c).replaceFirstChar { it.lowercase() }) else status(c), icon = Ic.computer, faint = !c.online)
        }
        if (s.computers.isEmpty()) item { FactRow(L("Пока ни одного")) }
        item { Txt(L("Подключают в\u00A0приложении для Mac или на\u00A0сайте"), 13, modifier = Modifier.padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 12.dp), color = Color.text3) }
        if (s.computers.isNotEmpty() || only) item {
            Toggle(L("Только через мой компьютер"), only, L("Не на\u00A0связи — плагины подождут")) { app.updateSettings(body("onlyOwnAgent" to it)) }
        }
        s.shared?.let { shared ->
            item { FactRow(L("Общий компьютер сервера"), if (shared.online) L("На\u00A0связи. Работает за\u00A0тех, у\u00A0кого нет своего") else L("Не на\u00A0связи"), icon = Ic.computer, faint = !shared.online) }
        }
    }
}
private fun status(c: OwnAgents.Computer): String =
    if (c.online) L("На\u00A0связи") else c.lastSeenAt?.let { L("Был на\u00A0связи %@", Format.ago(it)) } ?: L("Ещё не\u00A0подключался")
