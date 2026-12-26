package rest.daly.cinema.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.Loadable
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Studio
import rest.daly.cinema.core.body

private class StudiosModel {
    val all = Loader<List<Studio>>()

    suspend fun load(app: AppModel) = all.load(app) { it.get("/api/studios") }
    fun mine(app: AppModel) = app.me?.settings?.audioStudios.orEmpty()
    fun toggle(app: AppModel, id: String) {
        val now = mine(app)
        app.updateSettings(body("audioStudios" to if (id in now) now - id else now + id))
    }
}

/** Любимые студии по порядку: первая есть — её и включит плеер */
@Composable
fun StudiosScreen() {
    val app = LocalApp.current
    val model = keep { StudiosModel() }
    LaunchedEffect(Unit) { model.load(app) }
    val list = model.all.value
    val mine = model.mine(app)
    Screen(L("Любимая озвучка"), column = Metrics.column) {
        if (list == null) item { Loadable(model.all, { app.go { model.load(app) } }) {} }
        else if (list.isEmpty()) item { MessageView(Ic.mic, L("Студий пока нет"), L("Они появятся, когда на\u00A0сервере найдутся озвучки"), Modifier.fillParentMaxHeight(0.8f)) }
        else {
            item { Txt(L("Первую отмеченную плеер включит раньше остальных"), 13, modifier = Modifier.padding(horizontal = if (Metrics.tv) 16.dp else 0.dp).padding(bottom = 8.dp), color = Color.text3) }
            items(list, { it.id }) { s ->
                val at = mine.indexOf(s.id)
                val order = if (at < 0) "" else L("%@-я по порядку", at + 1)
                Column {
                    Press({ model.toggle(app, s.id) }, Modifier.fillMaxWidth().semantics { stateDescription = order }, selected = at >= 0) { focused ->
                        Row(Modifier.fillMaxWidth().heightIn(min = 54.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                            Txt(s.name, 16, modifier = Modifier.weight(1f))
                            if (at >= 0) {
                                if (mine.size > 1) Txt("${at + 1}", 14, alpha = 0.6f, digits = true)
                                Sign(Ic.check, 18.dp, color = if (focused) Color.Black else Color.amber)
                            }
                        }
                    }
                    if (!Metrics.tv) Hair()
                }
            }
        }
    }
}
