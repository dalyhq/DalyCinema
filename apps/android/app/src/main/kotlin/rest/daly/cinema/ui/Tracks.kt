package rest.daly.cinema.ui

import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.TitleModel
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L

/** Озвучка, субтитры, версия до запуска; выбор помнится для всего тайтла */
@Composable
fun TrackSheet(model: TitleModel, onClose: () -> Unit) = Panel(L("Озвучка и\u00A0субтитры"), onClose, full = true) {
    val several = model.value?.rest?.versions.orEmpty().size > 1
    if (Metrics.tv) Column {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(20.dp)) {
            Column(Modifier.weight(1f).focusGroup()) { AudioRows(model) }
            Column(Modifier.weight(1f).focusGroup()) { SubtitleRows(model) }
            if (several) Column(Modifier.weight(1f).focusGroup()) { VersionRows(model) }
        }
        Keep(model)
    } else Column(verticalArrangement = Arrangement.spacedBy(28.dp)) {
        Column { AudioRows(model) }
        Column { SubtitleRows(model) }
        if (several) Column { VersionRows(model) }
    }
}

@Composable
private fun AudioRows(model: TitleModel) {
    val app = LocalApp.current
    val all = model.version?.audio.orEmpty()
    Head(L("Озвучка"))
    for (a in all) OptionRow(Format.audioName(a), Format.audioMeta(a), a.id == model.audio?.id, Modifier.takesFocus(a.id == model.audio?.id, key = Unit)) { app.go { model.choose(app, a) } }
    // На телевизоре столбец узкий: там это под столбцами
    if (!Metrics.tv) Keep(model)
}

/** Озвучка для всех серий: выбранная рукой уже основная, подобранную сервером можно закрепить */
@Composable
private fun Keep(model: TitleModel) {
    val app = LocalApp.current
    if (model.version?.audio.orEmpty().size > 1) when (model.audioKept) {
        true -> Row(Modifier.padding(top = 14.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp).semantics(mergeDescendants = true) {}, Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Sign(Ic.pin, 16.dp, color = Color.text3)
            Txt(L("Основная для всех серий"), 13, Medium, color = Color.text2)
        }
        false -> GhostButton(L("Сделать основной для всех серий"), { model.keepAudio(app) }, Modifier.padding(top = 14.dp), icon = Ic.pin, compact = true)
        null -> {}
    }
}

@Composable
private fun SubtitleRows(model: TitleModel) {
    val app = LocalApp.current
    Head(L("Субтитры"))
    OptionRow(L("Выключены"), null, model.subtitle == null) { app.go { model.chooseSubtitle(app, null) } }
    for (s in model.version?.subtitles.orEmpty()) OptionRow(Format.subtitleName(s), Format.subtitleMeta(s), s.id == model.subtitle?.id) { app.go { model.chooseSubtitle(app, s) } }
}

@Composable
private fun VersionRows(model: TitleModel) {
    val app = LocalApp.current
    Head(L("Версия"))
    for (v in model.value?.rest?.versions.orEmpty()) OptionRow(v.label, Format.versionMeta(v), v.id == model.version?.id) { app.go { model.choose(app, v) } }
}

@Composable
private fun Head(text: String) = Txt(text, 15, Semi, Modifier.padding(start = if (Metrics.tv) 16.dp else 0.dp, bottom = 8.dp).semantics { heading() }, color = Color.text1)

/** Строка выбора: название, подробности, янтарная галочка */
@Composable
private fun OptionRow(name: String, meta: String?, on: Boolean, modifier: Modifier = Modifier, pick: () -> Unit) = Column {
    if (!Metrics.tv) Hair()
    Press(pick, modifier.fillMaxWidth(), selected = on) { focused ->
        Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                Txt(name, 15, Medium, alpha = if (on || focused) 1f else 0.72f)
                if (!meta.isNullOrEmpty()) Txt(meta, 13, alpha = 0.56f)
            }
            if (on) Sign(Ic.check, 18.dp, color = if (focused) Color.Black else Color.amber)
        }
    }
}
