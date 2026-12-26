package rest.daly.cinema.player

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.Episode
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.SavedVideo
import rest.daly.cinema.core.isLocal
import rest.daly.cinema.ui.*

/** Строка выбора: название, подробности, янтарная галочка */
@Composable
internal fun OptionLine(name: String, meta: String? = null, on: Boolean, modifier: Modifier = Modifier, pick: () -> Unit) = Column(modifier) {
    if (!Metrics.tv) Hair()
    Press(pick, Modifier.fillMaxWidth(), selected = on) { focused ->
        Row(Modifier.fillMaxWidth().heightIn(min = if (Metrics.tv) 44.dp else 56.dp).padding(horizontal = if (Metrics.tv) 14.dp else 0.dp, vertical = 6.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                Txt(name, 15, Medium, alpha = if (on) 1f else 0.72f)
                if (!meta.isNullOrEmpty()) Txt(meta, 13, alpha = 0.56f)
            }
            if (on) Sign(Ic.check, 18.dp, color = if (focused) Color.Black else Color.amber)
        }
    }
}

@Composable
internal fun GroupHead(text: String) = Txt(text, 15, Semi, Modifier.padding(bottom = 8.dp).semantics { heading() }, color = Color.text1)

@Composable
internal fun AudioChoice(model: PlayerModel, modifier: Modifier = Modifier, first: FocusRequester? = null) = Column(modifier) {
    val all = model.session?.version?.audio.orEmpty()
    GroupHead(L("Озвучка"))
    for (a in all) OptionLine(Format.audioName(a), Format.audioMeta(a), a.id == model.audioId, if (a.id == model.audioId && first != null) Modifier.focusRequester(first) else Modifier) { model.choose(a) }
    // Выбранная рукой уже основная; подобранную сервером можно закрепить
    if (all.size > 1) when (model.audioKept) {
        true -> Row(Modifier.padding(top = 14.dp, start = if (Metrics.tv) 14.dp else 0.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) { Sign(Ic.check, 16.dp, color = Color.amber); Txt(L("Основная для всех серий"), 13, Medium, color = Color.text2) }
        false -> GhostButton(L("Сделать основной для всех серий"), model::keepAudio, Modifier.padding(top = 14.dp), Ic.pin, compact = true)
        null -> {}
    }
}

@Composable
internal fun SubtitleSelect(model: PlayerModel, modifier: Modifier = Modifier) = Column(modifier) {
    GroupHead(L("Субтитры"))
    OptionLine(L("Выключены"), on = model.subtitleId == null) { model.choose(null) }
    for (s in model.session?.subtitles.orEmpty()) OptionLine(Format.subtitleName(s), Format.subtitleMeta(s), s.id == model.subtitleId) { model.choose(s) }
    if (model.canShiftSubtitles) OffsetLine(model.subtitleOffset, model::shiftSubtitles)
}

/** Сдвиг субтитров: шаг 50 мс, удержание шагает дальше */
@Composable
private fun OffsetLine(ms: Int, set: (Int) -> Unit) = Column(Modifier.padding(top = 14.dp, start = if (Metrics.tv) 14.dp else 0.dp), Arrangement.spacedBy(4.dp)) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        Txt(L("Сдвиг"), 15, Medium, Modifier.weight(1f), color = Color.text2)
        Step(Ic.minus, L("Субтитры раньше на 50 мс")) { set(ms - 50) }
        Txt(Format.offset(ms), 15, Medium, Modifier.widthIn(min = 76.dp).semantics { contentDescription = L("Сдвиг субтитров"); stateDescription = Format.offset(ms) }, digits = true, align = TextAlign.Center)
        Step(Ic.plus, L("Субтитры позже на 50 мс")) { set(ms + 50) }
    }
    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Txt(L("Плюс — позже, минус — раньше. Только для\u00A0вас."), 13, modifier = Modifier.weight(1f), color = Color.text3)
        if (ms != 0) TextButton(L("Сбросить"), { set(0) }, quiet = true)
    }
}
/** Держат — шагаем дальше сами */
@Composable
private fun Step(icon: Int, label: String, run: () -> Unit) {
    val now by rememberUpdatedState(run)
    val scope = rememberCoroutineScope()
    SignButton(icon, label, run, Modifier.pointerInput(Unit) {
        awaitEachGesture {
            awaitFirstDown(false, PointerEventPass.Initial)
            val more = scope.launch { delay(450); while (true) { now(); delay(90) } }
            do { val e = awaitPointerEvent(PointerEventPass.Initial) } while (e.changes.any { it.pressed })
            more.cancel()
        }
    }, 18.dp, 48.dp, fill = Color.fill2)
}

// Серии

/** Серии этого сезона; без сервера — те, что скачаны */
@Composable
internal fun seasonOf(model: PlayerModel): Loader<List<Episode>> {
    val app = LocalApp.current
    val loader = remember { Loader<List<Episode>>() }
    val season = model.session?.episode?.season
    LaunchedEffect(season) { if (app.me != null && season != null) loader.load(app) { it.get("/api/titles/${model.session?.title?.id}/episodes", "season" to season) } }
    return loader
}
private fun saved(app: AppModel, model: PlayerModel): List<Episode>? {
    val s = model.session?.takeIf { it.isLocal } ?: return null
    return app.downloads.items.filter { it.state == SavedVideo.State.done && it.card.id == s.title.id }.mapNotNull { it.episode }.filter { it.season == s.episode?.season }.sortedBy { it.number }
}

/** Что показать в списке серий: `list == null` — ждём или ошибка */
internal class Season(val list: List<Episode>?, val error: String?)
@Composable
internal fun episodesNow(model: PlayerModel): Season {
    val app = LocalApp.current
    val loader = seasonOf(model)
    return Season(loader.value ?: if (app.me == null || loader.error != null) saved(app, model) else null, loader.error)
}
internal fun LazyListScope.episodes(app: AppModel, model: PlayerModel, s: Season) {
    val now = model.session?.episode?.id
    if (s.list == null) item("wait") { Box(Modifier.fillMaxWidth().padding(vertical = 30.dp), Alignment.Center) { if (s.error != null) Txt(s.error, 14, color = Color.text3, align = TextAlign.Center) else Spin(28.dp) } }
    else items(s.list, { it.id }) { e -> EpisodeLine(app, e, e.id == now) { app.go { model.play(e) } } }
}
@Composable
internal fun EpisodesPanel(model: PlayerModel, modifier: Modifier = Modifier, pad: PaddingValues = PaddingValues()) {
    val app = LocalApp.current
    val s = episodesNow(model)
    val at = s.list?.indexOfFirst { it.id == model.session?.episode?.id } ?: 0
    key(s.list == null) { LazyColumn(modifier, rememberLazyListState(maxOf(0, at - 1)), pad) { episodes(app, model, s) } }
}
@Composable
private fun EpisodeLine(app: AppModel, e: Episode, now: Boolean, run: () -> Unit) = Column {
    Hair()
    Press(run, Modifier.fillMaxWidth().alpha(if (e.available) 1f else 0.5f), enabled = e.available, selected = now) {
        Row(Modifier.fillMaxWidth().padding(vertical = 12.dp), Arrangement.spacedBy(12.dp)) {
            Box(Modifier.size(136.dp, 76.5.dp).clip(RoundedCornerShape(Metrics.radius))) {
                Picture(e.still, 136.dp, Modifier.fillMaxSize(), veiled = app.hides(e))
                if (e.watched) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.45f)))
                if (now) Sign(Ic.play, 24.dp, Modifier.align(Alignment.Center), Color.White)
                if (e.watched) CornerMark(Ic.checkCircleFill)
                if (e.progress > 0) ProgressLine(e.progress, Modifier.align(Alignment.BottomCenter).padding(8.dp))
            }
            Column(Modifier.weight(1f), Arrangement.spacedBy(5.dp)) {
                Txt(Format.heading(app.safe(e)), 15, Semi, alpha = if (e.watched) 0.72f else 1f, lines = 2)
                Txt(listOfNotNull(e.durationMs?.let(Format::runtime), note(e)).joinToString(" · "), 12, color = if (now) Color.amber else Color.text3)
            }
        }
    }
}
internal fun note(e: Episode): String? = when {
    !e.available -> L("ещё нет на сервере")
    e.watched -> L("просмотрено")
    !e.hasDub && e.hasSubs -> L("субтитры")
    else -> null
}
