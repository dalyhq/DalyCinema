package rest.daly.cinema.ui

import android.content.ClipData
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutLinearInEasing
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import rest.daly.cinema.core.Complaint
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Lang
import rest.daly.cinema.core.RoomLine
import rest.daly.cinema.player.PlayerModel
import rest.daly.cinema.player.Together

/** Разговор комнаты: лента, быстрые реакции и поле. Занимает всё место, что дали */
@Composable
internal fun ChatView(model: PlayerModel, t: Together, modifier: Modifier = Modifier, ask: (Complaint) -> Unit) = Column(modifier, Arrangement.spacedBy(4.dp)) {
    DisposableEffect(t) { t.reading = true; onDispose { t.reading = false; t.trayOpen = false } }
    if (t.trayOpen) StickerTray(model, t, Modifier.weight(1f)) else Log(t, Modifier.weight(1f), ask)
    Reactions(t)
    if (!t.trayOpen) {
        val empty = t.draft.isBlank()
        Row(verticalAlignment = Alignment.CenterVertically) {
            InputField(t.draft, { t.draft = it }, L("Сообщение"), Modifier.weight(1f), limit = RoomLine.maxText, action = ImeAction.Send, onDone = t::write)
            SignButton(Ic.sendUp, L("Отправить"), t::write, size = 26.dp, side = 48.dp, color = if (empty) Color.text4 else Color.text1, enabled = !empty && t.linked)
        }
    }
}

/** Чем отвечают на сцену, и вход к стикерам */
@Composable
internal fun Reactions(t: Together, first: Modifier = Modifier) = Row(Modifier.fillMaxWidth().alpha(if (t.linked) 1f else 0.4f).focusGroup(), Arrangement.spacedBy(if (Metrics.tv) 8.dp else 0.dp)) {
    val focus = LocalFocusManager.current
    val cell = if (Metrics.tv) Modifier else Modifier.weight(1f)
    for ((i, e) in RoomLine.faces.withIndex()) Press({ t.react(e) }, if (i == 0) cell.then(first) else cell, enabled = t.linked, label = L("Ответить: %@", e), align = Alignment.Center) { Box(Modifier.heightIn(min = 48.dp).widthIn(min = 44.dp), Alignment.Center) { Txt(e, 23, fixed = true) } }
    if (!Metrics.tv) Press({ focus.clearFocus(); t.trayOpen = !t.trayOpen }, cell, enabled = t.linked, label = L("Стикеры"), selected = t.trayOpen, align = Alignment.Center) { Box(Modifier.heightIn(min = 48.dp), Alignment.Center) { Sign(Ic.sticker, 22.dp, color = if (t.trayOpen) Color.amber else Color.text1) } }
}

@Composable
private fun Log(t: Together, modifier: Modifier, ask: (Complaint) -> Unit) {
    val list = t.chat
    if (list.isEmpty()) return Box(modifier.fillMaxWidth().padding(horizontal = 24.dp), Alignment.Center) { Txt(L("Здесь можно переписываться, не\u00A0выходя из\u00A0фильма"), 14, color = Color.text3, align = TextAlign.Center) }
    val state = rememberLazyListState()
    // Новое прокручивает вниз, только если человек не листает назад
    LaunchedEffect(list.last().id) { if (state.firstVisibleItemIndex <= 1) state.animateScrollToItem(0) }
    LazyColumn(modifier.fillMaxWidth().semantics { contentDescription = L("Чат") }, state, PaddingValues(vertical = 6.dp), reverseLayout = true) {
        itemsIndexed(list.asReversed(), { _, m -> m.id }) { i, m -> val n = list.lastIndex - i; Message(t, m, RoomLine.starts(list, n), n == 0, ask) }
    }
}
@Composable
private fun Message(t: Together, m: RoomLine, first: Boolean, top: Boolean, ask: (Complaint) -> Unit) {
    val clip = LocalClipboard.current
    val scope = rememberCoroutineScope()
    var open by remember { mutableStateOf(false) }
    val items = listOf(Item(L("Скопировать"), Ic.copy) { scope.launch { clip.setClipEntry(ClipData.newPlainText("", m.text).toClipEntry()) } }) + complaints(Complaint(m.by, m.name, t.id, m.text), ask)
    Box {
        Column(Modifier.fillMaxWidth().combinedClickable(null, null, onLongClick = { open = true }) {}.padding(top = if (first && !top) 14.dp else 3.dp), Arrangement.spacedBy(2.dp)) {
            if (first) Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Txt(if (t.isMine(m)) L("Вы") else m.name, 13, Semi, Modifier.weight(1f, false), color = Color.text2, lines = 1)
                Txt(DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(Lang.locale).format(m.at.atZone(ZoneId.systemDefault())), 12, color = Color.text3, digits = true)
            }
            Txt(m.text, 15)
        }
        Menu(open, { open = false }, items)
    }
}

/** Поверх видео: новые сообщения и реакции на несколько секунд */
@Composable
internal fun ChatOver(model: PlayerModel, t: Together, modifier: Modifier) = Box(modifier.clearAndSetSemantics {}) {
    if (model.chatOver.on) Column(Modifier.align(Alignment.TopEnd).widthIn(max = 340.dp), Arrangement.spacedBy(6.dp), Alignment.End) {
        for (m in t.latest) key(m.id) {
            AnimatedVisibility(remember { MutableTransitionState(false).apply { targetState = true } }, enter = fadeIn(tween(300))) {
                val scale = LocalDensity.current.fontScale
                BasicText(
                    buildAnnotatedString { withStyle(SpanStyle(Color.text2, fontWeight = Semi)) { append(m.name + "  ") }; append(m.text) },
                    Modifier.background(Color.Black.copy(alpha = 0.74f), RoundedCornerShape(10.dp)).padding(horizontal = 12.dp, vertical = 8.dp), onest(14).copy(color = Color.text1, fontSize = (14 / scale).sp), overflow = TextOverflow.Ellipsis, maxLines = 3,
                )
            }
        }
    }
    Box(Modifier.fillMaxSize(), Alignment.BottomEnd) { for (f in t.faces) key(f.id) { Flying(f) } }
}
@Composable
private fun Flying(f: Together.Face) {
    val up = remember { Animatable(0f) }
    val gone = remember { Animatable(1f) }
    LaunchedEffect(Unit) { launch { up.animateTo(1f, tween(2500, easing = LinearOutSlowInEasing)) }; delay(1800); gone.animateTo(0f, tween(700, easing = FastOutLinearInEasing)) }
    Column(Modifier.offset(x = (-(f.id % 4) * 44).dp).graphicsLayer { translationY = -120.dp.toPx() * up.value; alpha = gone.value }, horizontalAlignment = Alignment.CenterHorizontally) {
        Txt(f.emoji, 30, fixed = true)
        Txt(f.name, 11, Medium, Modifier.background(Color.Black.copy(alpha = 0.5f), RoundedCornerShape(4.dp)).padding(horizontal = 5.dp), fixed = true, lines = 1)
    }
}
