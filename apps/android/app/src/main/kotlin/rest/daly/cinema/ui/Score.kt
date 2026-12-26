package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.TitleModel
import rest.daly.cinema.core.Kind
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Score
import rest.daly.cinema.core.ScoreFrom
import rest.daly.cinema.core.TitleCard
import rest.daly.cinema.core.WatchStatus

/** Оценки одной мелкой строкой: службы, в конце — друзья. Своя ставится кнопкой в ряду действий */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ScoreRow(model: TitleModel, card: TitleCard) {
    // Прежний сервер отдельных оценок не присылает: остаётся общая с карточки
    val from = model.value?.rest?.ratings.orEmpty().ifEmpty { listOfNotNull(card.rating?.takeIf { it > 0 }?.let { ScoreFrom("", L("рейтинг"), it, 10.0) }) }
    if (from.isEmpty() && model.friends.isEmpty()) return
    FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), itemVerticalAlignment = Alignment.CenterVertically) {
        for (r in from) Row(Modifier.heightIn(min = 28.dp).semantics(mergeDescendants = true) {}, Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
            Txt(Score.text(r), 14, Semi, color = Color.text1, digits = true, lines = 1)
            Txt(r.name, 14, color = Color.text2, lines = 1)
        }
        TitleFriends(model)
    }
}

/** «Досмотрели? Как вам?» — под кнопками страницы, когда титры прошли. Один раз на тайтл: поверх видео ничего не всплывает */
@Composable
fun ScoreAsk(model: TitleModel, modifier: Modifier = Modifier, done: () -> Unit = {}) {
    val app = LocalApp.current
    var asking by rememberSaveable { mutableStateOf(false) }
    val c = model.value?.card
    LaunchedEffect(app.finished, c?.id, c?.myStatus) {
        if (c == null || app.finished != c.id || c.kind == Kind.series && c.myStatus != WatchStatus.completed) return@LaunchedEffect
        app.finished = null
        val asked = app.prefs.getString("scoreAsked", "").orEmpty().split(',').filter { it.isNotEmpty() }
        if (model.score != null || model.liked != 0 || c.id in asked) return@LaunchedEffect
        app.prefs.edit { putString("scoreAsked", (asked.takeLast(199) + c.id).joinToString(",")) }
        asking = true
    }
    if (asking) Column(modifier.widthIn(max = 480.dp), Arrangement.spacedBy(6.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Txt(L("Досмотрели? Как вам?"), 16, Semi, Modifier.weight(1f), color = Color.text1)
            TextButton(L("Не\u00A0сейчас"), { asking = false; done() }, quiet = true)
        }
        ScoreScale(null) { n -> asking = false; done(); app.go { model.setScore(app, n) } }
    }
}

/** Своя оценка. На телевизоре — кнопка со словом: одна звезда ничего не говорит */
@Composable
fun RowScope.ScoreButton(model: TitleModel, title: String, compact: Boolean = false) {
    val app = LocalApp.current
    var open by remember { mutableStateOf(false) }
    val mine = model.score
    val icon = if (mine != null) Ic.starFill else if (model.liked > 0) Ic.likeFill else if (model.liked < 0) Ic.dislikeFill else Ic.star
    if (Metrics.tv) GhostButton(mine?.toString() ?: L("Оценить"), { open = true }, icon = icon, enabled = model.value != null)
    else RowAction(
        icon, if (mine != null) L("%@ из\u00A010", mine) else if (model.liked > 0) L("Нравится") else if (model.liked < 0) L("Не\u00A0нравится") else L("Оценить"),
        on = mine != null || model.liked != 0, compact = compact, enabled = model.value != null,
    ) { open = true }
    if (open) Panel(title, { open = false }) {
        val pick = { n: Int? -> open = false; app.go { model.setScore(app, n) }; Unit }
        ScoreScale(mine, first = true, pick)
        if (mine != null || model.liked != 0) TextButton(L("Убрать оценку"), { pick(null) }, Modifier.padding(top = 12.dp), icon = Ic.close, quiet = true)
    }
}

/** Шкала 1…10: одно касание — оценка. `first` — пульт сразу встаёт на неё */
@Composable
fun ScoreScale(score: Int?, first: Boolean = false, pick: (Int) -> Unit) = Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
    var over by remember { mutableStateOf<Int?>(null) }
    val shown = over ?: score
    Row(Modifier.heightIn(min = 32.dp).clearAndSetSemantics {}, Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        if (shown != null) Txt("$shown", 24, Semi, color = Color.text1, digits = true)
        Txt(shown?.let(Score::word) ?: L("Выберите от\u00A01 до\u00A010"), 15, color = Color.text2)
    }
    // Десять в ряд узки для пальца: на телефоне две строки по пять
    val narrow = LocalSpace.current.compact && !Metrics.tv
    val gap = if (narrow) 6.dp else 4.dp
    Column(verticalArrangement = Arrangement.spacedBy(gap)) {
        for (part in if (narrow) listOf(1..5, 6..10) else listOf(Score.all)) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(gap)) {
            for (n in part) Press(
                { pick(n) }, Modifier.weight(1f).takesFocus(first && n == (score ?: 7)), label = "$n, ${Score.word(n)}", selected = n == score, lit = Lit.Ring, shape = RoundedCornerShape(8.dp),
                align = Alignment.Center, onFocus = { over = n },
            ) {
                val fill = if (n == shown) Color.amber else if ((shown ?: 0) > n) Color.fill3 else Color.fill2
                Box(Modifier.fillMaxWidth().height(if (narrow) 52.dp else 48.dp).background(fill), Alignment.Center) {
                    Txt("$n", if (narrow) 18 else 15, Semi, color = if (n == shown) Color.onAmber else if ((shown ?: 0) > n) Color.text1 else Color.text2, digits = true, fixed = true)
                }
            }
        }
    }
}
