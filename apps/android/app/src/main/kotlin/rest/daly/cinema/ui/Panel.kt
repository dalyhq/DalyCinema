package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.delay
import rest.daly.cinema.core.L

/**
 * Панель кинозала — вид в пространстве, а не окно: системное меню или вопрос в ней открыть нечем. Место для них она даёт сама,
 * а `Panel`, `Menu` и `Ask` рисуются в нём.
 */
class Stage { var over by mutableStateOf<(@Composable () -> Unit)?>(null) }
val LocalStage = staticCompositionLocalOf<Stage?> { null }
@Composable
private fun Stage.Show(onClose: () -> Unit, content: @Composable () -> Unit) {
    val now by rememberUpdatedState(content); val close by rememberUpdatedState(onClose)
    DisposableEffect(this) {
        val mine: @Composable () -> Unit = {
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.6f)).pointerInput(Unit) { detectTapGestures { close() } }.padding(20.dp), Alignment.Center) {
                Column(Modifier.widthIn(max = 420.dp).clip(RoundedCornerShape(16.dp)).background(Color.ink3).pointerInput(Unit) { detectTapGestures {} }) { CompositionLocalProvider(LocalInk provides Color.text1) { now() } }
            }
        }
        over = mine
        onDispose { if (over === mine) over = null }
    }
}

/**
 * Окно с одним делом поверх экрана: лист снизу на телефоне, окно посередине на планшете, весь экран на телевизоре.
 * `full` — читают целиком: на телефоне лист сразу раскрыт. `scroll = false` — внутри свой список.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Panel(title: String, onClose: () -> Unit, full: Boolean = false, scroll: Boolean = true, actions: (@Composable () -> Unit)? = null, content: @Composable ColumnScope.() -> Unit) {
    val body: @Composable ColumnScope.() -> Unit = {
        if (!Metrics.tv && title.isNotEmpty()) Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp).heightIn(min = 52.dp), verticalAlignment = Alignment.CenterVertically) {
            Txt(title, 17, Semi, Modifier.weight(1f).semantics { heading() }, lines = 1)
            actions?.invoke()
            SignButton(Ic.close, L("Закрыть"), onClose, size = 18.dp, color = Color.text2)
        }
        Column(Modifier.fillMaxWidth().weight(1f, fill = false).then(if (scroll) Modifier.verticalScroll(rememberScrollState()) else Modifier).padding(start = 20.dp, end = 20.dp, top = 4.dp, bottom = 24.dp), content = content)
    }
    val stage = LocalStage.current
    if (stage != null) stage.Show(onClose) { Column(Modifier.padding(top = 8.dp)) { body() } }
    else if (Metrics.tv) Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Column(Modifier.fillMaxSize().background(Color.ink1).padding(vertical = 40.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Column(Modifier.width(660.dp).staysFocused()) {
                if (title.isNotEmpty()) Row(Modifier.fillMaxWidth().padding(start = 20.dp, bottom = 16.dp), verticalAlignment = Alignment.CenterVertically) { Txt(title, 26, Bold, Modifier.weight(1f)); actions?.invoke() }
                CompositionLocalProvider(LocalInk provides Color.text1) { body() }
            }
        }
    } else if (LocalSpace.current.compact) ModalBottomSheet(
        onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = full), containerColor = Color.ink1, contentColor = Color.text1,
        shape = RoundedCornerShape(topStart = 16.dp, topEnd = 16.dp), scrimColor = Color.Black.copy(alpha = 0.6f), content = { CompositionLocalProvider(LocalInk provides Color.text1) { body() } },
    ) else Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Box(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding().padding(24.dp, if (LocalSpace.current.low) 8.dp else 24.dp), Alignment.Center) {
            Column(Modifier.width(560.dp).heightIn(max = 720.dp).clip(RoundedCornerShape(16.dp)).background(Color.ink1).border(1.dp, Color.hair, RoundedCornerShape(16.dp)).padding(top = 8.dp)) { body() }
        }
    }
}

/** Телевизор: в окне всегда что-то в фокусе — и сразу, и когда нажатая кнопка исчезла */
@Composable
private fun Modifier.staysFocused(): Modifier {
    if (!Metrics.tv) return this
    val first = remember { FocusRequester() }
    var inside by remember { mutableStateOf(false) }
    LaunchedEffect(inside) { if (!inside) repeat(50) { delay(100); runCatching { first.requestFocus() } } }
    return onFocusChanged { inside = it.hasFocus }.focusRequester(first).focusGroup()
}

/** Пункт меню. `on` — выбран, `head` — подпись над следующими, нажать её нельзя */
class Item(val text: String, val icon: Int? = null, val on: Boolean = false, val danger: Boolean = false, val enabled: Boolean = true, val note: String? = null, val head: Boolean = false, val run: () -> Unit = {})

/** Меню у того, во что нажали: ставится внутри того же Box. На телевизоре — отдельным окном: так пульт не теряет место. `stay` — можно отметить несколько */
@Composable
fun Menu(open: Boolean, onClose: () -> Unit, items: List<Item>, title: String = "", stay: Boolean = false) {
    if (!open) return
    val done = if (stay) ({}) else onClose
    val stage = LocalStage.current
    if (stage != null) stage.Show(onClose) { Column(Modifier.verticalScroll(rememberScrollState()).padding(vertical = 6.dp)) { Items(items, done) } }
    else if (Metrics.tv) Panel(title, onClose) { Items(items, done, first = true) }
    else DropdownMenu(true, onClose, containerColor = Color.ink3, shape = RoundedCornerShape(12.dp)) { Column(Modifier.widthIn(min = 220.dp, max = 340.dp)) { Items(items, done) } }
}

/** Те же пункты строками внутри листа */
@Composable
fun Items(items: List<Item>, onClose: () -> Unit, first: Boolean = false) {
    val start = remember { FocusRequester() }
    val at = if (first) items.indexOfFirst { it.on }.takeIf { it >= 0 } ?: items.indexOfFirst { !it.head && it.enabled } else -1
    if (at >= 0) LaunchedEffect(Unit) { runCatching { start.requestFocus() } }
    for ((i, x) in items.withIndex()) {
        if (x.head) { Txt(x.text, 13, modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp), color = Color.text3); continue }
        Press({ onClose(); x.run() }, Modifier.fillMaxWidth().alpha(if (x.enabled) 1f else 0.4f).then(if (i == at) Modifier.focusRequester(start) else Modifier), enabled = x.enabled, selected = x.on) { focused ->
            CompositionLocalProvider(LocalInk provides if (x.danger && !focused) Color.danger else LocalInk.current) {
                Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 16.dp, vertical = 8.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                    if (x.icon != null) Sign(x.icon, 20.dp, alpha = 0.8f)
                    Column(Modifier.weight(1f)) {
                        Txt(x.text, 15)
                        if (x.note != null) Txt(x.note, 13, alpha = 0.6f)
                    }
                    if (x.on) Sign(Ic.check, 18.dp, color = if (focused) Color.Black else Color.amber)
                }
            }
        }
    }
}

/** Вопрос перед необратимым: заголовок, пояснение и ответы строками. «Отмена» добавляется сама */
@Composable
fun Ask(title: String, onClose: () -> Unit, text: String? = null, answers: List<Item>) {
    val stage = LocalStage.current
    if (stage != null) stage.Show(onClose) { Question(title, onClose, text, answers, Modifier.padding(20.dp)) }
    else Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false)) { Question(title, onClose, text, answers, Modifier.padding(24.dp).widthIn(max = 380.dp).clip(RoundedCornerShape(16.dp)).background(Color.ink2).border(1.dp, Color.hair, RoundedCornerShape(16.dp)).padding(20.dp).staysFocused()) }
}
@Composable
private fun Question(title: String, onClose: () -> Unit, text: String?, answers: List<Item>, modifier: Modifier) = Column(modifier) {
    Txt(title, 18, Semi, Modifier.semantics { heading() }, color = Color.text1)
    if (text != null) Txt(text, 14, modifier = Modifier.padding(top = 8.dp), color = Color.text2)
    Column(Modifier.padding(top = 16.dp), Arrangement.spacedBy(8.dp)) {
        for (a in answers) GhostButton(a.text, { onClose(); a.run() }, wide = true, compact = true, danger = a.danger)
        // Пульт: опасный ответ не должен стоять первым под тем же нажатием, которым открыли вопрос
        val safe = remember { FocusRequester() }
        GhostButton(L("Отмена"), onClose, Modifier.focusRequester(safe), wide = true, compact = true)
        if (Metrics.tv && answers.any { it.danger }) LaunchedEffect(Unit) { runCatching { safe.requestFocus() } }
    }
}
