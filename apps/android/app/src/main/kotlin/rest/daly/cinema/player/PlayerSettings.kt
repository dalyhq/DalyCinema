package rest.daly.cinema.player

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import rest.daly.cinema.core.Enhance
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.ui.*

/**
 * Шестерёнка плеера: то, что меняют редко. Строка говорит, что выбрано сейчас, варианты — на шаг глубже.
 * `lock` — не принимать касания: только лёжа, где телефон держат в руках или отдают ребёнку.
 */
@Composable
internal fun PlayerSettings(model: PlayerModel, inset: Dp = 12.dp, lock: (() -> Unit)? = null) = CompositionLocalProvider(LocalInset provides inset) {
    var page by remember { mutableStateOf<Page?>(null) }
    AnimatedContent(page, transitionSpec = { fadeIn() togetherWith fadeOut() }, label = "") { p ->
        Column(Modifier.fillMaxWidth()) {
            if (p == null) {
                if (model.pictures.isNotEmpty()) Leaf(L("Качество"), model.picture) { page = Page.Picture }
                if (model.enhancer.suits && LocalStage.current == null) Leaf(L("Улучшение"), Format.enhance(model.enhancer.choice), model.enhancer.why) { page = Page.Upscale }
                Leaf(L("Скорость"), speed(model.rate)) { page = Page.Speed }
                if (model.together == null) Leaf(L("Таймер сна"), model.sleepLeftMs?.let(Format::clock) ?: Format.sleep(model.sleep)) { page = Page.Sleep }
                if (LocalStage.current == null) Switch(L("Заполнить экран"), model.filled) { model.filled = it }
                Switch(L("Статистика"), model.showStats) { model.showStats = it }
                if (lock != null) Line(lock) { Txt(L("Защита от касаний"), 14, Medium, Modifier.weight(1f)); Sign(Ic.lock, 18.dp, alpha = 0.56f) }
            } else {
                Line({ page = null }, L("Назад к\u00A0настройкам")) { Sign(Ic.left, 16.dp); Txt(L(p.word), 14, Semi) }
                when (p) {
                    Page.Picture -> {
                        val (squeezed, files) = model.pictures.partition { it.squeezed }
                        for (c in files) Choice(c.name, c.meta, c.on, c.pick)
                        if (squeezed.isNotEmpty()) Note(L("Для\u00A0слабой сети"))
                        for (c in squeezed) Choice(c.name, null, c.on, c.pick)
                    }
                    Page.Upscale -> {
                        val e = model.enhancer
                        for (c in Enhance.entries) Choice(Format.enhance(c), e.net(c), c == e.choice) { e.choose(c) }
                        if (e.cleans) Switch(L("Убирать шум и\u00A0размытие"), e.clean, L("Для\u00A0старых и\u00A0сильно сжатых серий"), e::chooseClean)
                        Note(e.why ?: L("Дорисовывает кадр на\u00A0этом устройстве. Тратит больше заряда"))
                    }
                    Page.Speed -> {
                        if (model.together?.room != null) Note(L("В\u00A0комнате скорость общая"))
                        for (r in PlayerModel.speeds) Choice(speed(r), null, r == model.rate) { model.changeRate(r) }
                    }
                    Page.Sleep -> for (t in model.sleepChoices) Choice(Format.sleep(t), null, t == model.sleep) { model.changeSleep(t) }
                }
            }
        }
    }
}
/** Поле строк: в карточке своё, под кадром на телефоне поля даёт сам экран */
internal val LocalInset = compositionLocalOf { 12.dp }
private enum class Page(val word: String) { Picture("Качество"), Upscale("Улучшение"), Speed("Скорость"), Sleep("Таймер сна") }
internal fun speed(r: Float): String = if (r == 1f) L("Обычная") else Format.speed(r)

@Composable
internal fun Line(run: () -> Unit, label: String? = null, modifier: Modifier = Modifier, selected: Boolean? = null, content: @Composable RowScope.() -> Unit) = Press(run, modifier.fillMaxWidth(), label = label, selected = selected) {
    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = LocalInset.current, vertical = 6.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically, content)
}
@Composable
internal fun Leaf(name: String, value: String, note: String? = null, open: () -> Unit) = Line(open) {
    val wide = Modifier.weight(1f)
    Column(if (note != null) wide else Modifier) { Txt(name, 14, Medium); if (note != null) Txt(note, 12, color = Color.text3) }
    Txt(value, 14, Medium, if (note == null) wide else Modifier, alpha = 0.56f, digits = true, lines = 1, align = androidx.compose.ui.text.style.TextAlign.End)
    Sign(Ic.right, 14.dp, alpha = 0.34f)
}
@Composable
internal fun Switch(name: String, on: Boolean, note: String? = null, set: (Boolean) -> Unit) = Line({ set(!on) }, modifier = Modifier.semantics { toggleableState = ToggleableState(on) }) {
    Column(Modifier.weight(1f)) { Txt(name, 14, Medium); if (note != null) Txt(note, 12, color = Color.text3) }
    Knob(on)
}
@Composable
internal fun Choice(name: String, meta: String?, on: Boolean, pick: () -> Unit) = Line(pick, selected = on) {
    Box(Modifier.size(16.dp)) { if (on) Sign(Ic.check, 16.dp, color = Color.amber) }
    Txt(name, 14, Medium, Modifier.weight(1f), alpha = if (on) 1f else 0.72f, lines = 1)
    if (!meta.isNullOrEmpty()) Txt(meta, 13, color = Color.text3, lines = 1)
}
@Composable
internal fun Note(s: String) = Txt(s, 12, modifier = Modifier.padding(horizontal = LocalInset.current).padding(top = 10.dp, bottom = 4.dp), color = Color.text3)

/** Сведения поверх кадра: что играет, кто пережимает и хватает ли сети */
@Composable
internal fun StatsBox(model: PlayerModel, modifier: Modifier = Modifier) {
    var tick by remember { mutableIntStateOf(0) }
    LaunchedEffect(Unit) { while (true) { delay(1000); tick++ } }
    val rows = remember(tick, model.session) { model.stats }
    Row(modifier.background(Color.Black.copy(alpha = 0.78f), RoundedCornerShape(8.dp)).padding(10.dp).semantics(true) {}, Arrangement.spacedBy(12.dp)) {
        Column(verticalArrangement = Arrangement.spacedBy(3.dp)) { for ((n, _) in rows) Txt(n, 11, color = Color.text3, fixed = true, lines = 1) }
        Column(Modifier.widthIn(max = 420.dp), Arrangement.spacedBy(3.dp)) { for ((_, v) in rows) Txt(v, 11, fixed = true, digits = true, lines = 1) }
    }
}
