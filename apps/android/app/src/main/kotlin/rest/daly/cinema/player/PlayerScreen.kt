@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package rest.daly.cinema.player

import android.content.Context
import android.graphics.Rect
import android.view.accessibility.AccessibilityManager
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import androidx.compose.ui.unit.min
import androidx.media3.ui.compose.PlayerSurface
import androidx.media3.ui.compose.SURFACE_TYPE_SURFACE_VIEW
import kotlin.math.abs
import kotlinx.coroutines.delay
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.Episode
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Picture as Frame
import rest.daly.cinema.core.Playback
import rest.daly.cinema.ui.*

/** Плеер поверх всего. Фокус пульта и клавиатуры наружу не выпускает: под ним живут остальные экраны */
@Composable
fun PlayerScreen(model: PlayerModel) = key(model) {
    val door = remember { FocusRequester() }
    Box(Modifier.fillMaxSize().background(Color.Black).focusRequester(door).focusProperties { onExit = { cancelFocusChange() } }.focusGroup()) { if (Metrics.tv) TvPlayer(model) else TouchPlayer(model) }
}

/** Что открыто рядом с кадром, а на телефоне стоя — под ним */
internal enum class Side(private val word: String, private val brief: String? = null) {
    Tracks("Озвучка и\u00A0субтитры", "Озвучка"), Episodes("Серии"), Together("Вместе"), Settings("Настройки");
    val title get() = L(word)
    /** Под кадром на телефоне все четыре помещаются в ряд */
    val short get() = L(brief ?: word)
}

@Composable
private fun TouchPlayer(model: PlayerModel) = BoxWithConstraints(Modifier.fillMaxSize()) {
    val app = LocalApp.current
    val context = LocalContext.current
    HallEntry(model)
    val phone = LocalConfiguration.current.smallestScreenWidthDp < 600
    val pip = model.pictureInPicture
    val portrait = !pip && phone && maxHeight > maxWidth
    var controls by remember { mutableStateOf(true) }
    var side by remember { mutableStateOf<Side?>(null) }
    var tab by remember { mutableStateOf(Side.Tracks) }
    var scrub by remember { mutableStateOf<Int?>(null) }
    var wake by remember { mutableIntStateOf(0) }
    var locked by remember { mutableStateOf(false) }
    var place by remember { mutableStateOf<Rect?>(null) }
    val turn = turn()
    /** На бок положили кнопкой: «назад» тогда возвращает, а не закрывает */
    var turned by remember { mutableStateOf(false) }
    val close = { app.go { app.closePlayer() }; Unit }
    val show = { controls = true; wake++ }
    val open: (Side) -> Unit = { s -> side = if (side == s) null else s; show() }

    PlayerWindow(model, portrait) { place }
    BackHandler(!pip) { if (locked) show() else if (side != null && !portrait) side = null else if (turned && !portrait) { turned = false; turn?.to(false) } else close() }

    // Управление уходит через 3 с, если ничего не выбирают. Чтение с экрана прятать кнопки не даёт
    LaunchedEffect(wake, model.isPlaying, model.isBuffering, scrub == null, side) {
        delay(3000)
        val spoken = (context.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager).isTouchExplorationEnabled
        if (!spoken && (locked || model.isPlaying && !model.isBuffering && side == null && scrub == null)) controls = false
    }
    LaunchedEffect(model.isPlaying) { if (!locked) controls = true }
    // Комнату только что открыли: следующее дело — позвать остальных
    LaunchedEffect(model.together?.room?.id) { if (model.together?.room != null && model.together?.isHost == true) { tab = Side.Together; side = Side.Together } }
    LaunchedEffect(portrait) { if (portrait) locked = false }

    // Клавиатура планшета
    val keys = remember { FocusRequester() }
    LaunchedEffect(side) { if (side == null) runCatching { keys.requestFocus() } }
    val typed = Modifier.focusRequester(keys).focusable().onKeyEvent { e ->
        if (e.type != KeyEventType.KeyDown) false else when (e.key) {
            Key.Spacebar, Key.MediaPlayPause -> { model.toggle(); true }
            Key.DirectionLeft -> { model.jump(-10); show(); true }
            Key.DirectionRight -> { model.jump(10); show(); true }
            else -> false
        }
    }

    Column(Modifier.fillMaxSize().then(typed)) {
        val stage = if (portrait) Modifier.statusBarsPadding().fillMaxWidth().height(this@BoxWithConstraints.maxWidth * 9 / 16) else Modifier.fillMaxWidth().weight(1f)
        BoxWithConstraints(stage.clipToBounds()) {
            val wide = maxWidth; val high = maxHeight
            val party = side == Side.Together && model.together != null
            val beside = side?.takeIf { it != Side.Settings && !portrait && !pip }
            // Чат уже: фильму остаётся почти всё
            val panel = if (beside == null) 0.dp else if (party) min(360.dp, maxWidth * 0.45f) else min(if (maxWidth >= 1000.dp) 680.dp else 400.dp, maxWidth * 0.58f)
            val cut = WindowInsets.displayCutout.asPaddingValues()
            val dir = LocalLayoutDirection.current
            val edge = if (portrait) 8.dp else 20.dp
            // Отступ от выреза — только кнопкам: затемнение идёт от края до края
            val pad = if (portrait) PaddingValues(horizontal = edge) else PaddingValues(start = max(edge, cut.calculateLeftPadding(dir)), end = if (panel > 0.dp) 12.dp else max(edge, cut.calculateRightPadding(dir)))
            val seat = Modifier.fillMaxSize().padding(end = panel)
            val top = if (portrait) 4.dp else max(12.dp, cut.calculateTopPadding())
            val seen = controls && !locked && !pip

            // Рассказ о серии на паузе ложится туда же, где реплики
            val told = seen && !phone && !portrait && side == null && !model.isPlaying && model.phase == PlayerModel.Phase.Ready && scrub == null
            Box(seat) {
                Video(model, Modifier.onGloballyPositioned { it.boundsInWindow().let { r -> place = Rect(r.left.toInt(), r.top.toInt(), r.right.toInt(), r.bottom.toInt()) } })
            }
            if (pip) { Subtitles(model.cues, 0.dp); model.together?.let { StickerLayer(model, it, seat) }; return@BoxWithConstraints }
            Touches(model, {
                if (locked) show() else if (side != null && !portrait) side = null else if (controls) controls = false else show()
            }, active = !locked)
            val failed = model.phase as? PlayerModel.Phase.Failed
            if (failed != null) Failure(failed.why, seat, { app.go { model.retry() } }, close) else {
                val dim by animateFloatAsState(if (model.isPlaying) 0f else 0.35f, label = "")
                Box(seat.background(Color.Black.copy(alpha = dim)))
                Fading(seen && maxWidth - panel >= 320.dp, seat) {
                    Box(Modifier.fillMaxSize()) {
                        Shade(portrait)
                        Column(Modifier.fillMaxSize().padding(pad).padding(top = top, bottom = if (portrait) 0.dp else 10.dp)) {
                            Head(model, portrait, side, open, close) { turned = portrait; turn?.to(portrait) }
                            Box(Modifier.weight(1f).fillMaxWidth()) { if (told) PauseInfo(model) }
                            if (!model.findingPeers) {
                                Timeline(model, scrub, { scrub = it }, small = portrait)
                                if (portrait) Clock(model, scrub, Modifier.padding(bottom = 8.dp), 11) else Foot(model, scrub, wide - panel, side, open)
                            }
                        }
                        // Стоя нижнего ряда нет: пуск — посередине
                        if (portrait && scrub == null && !model.findingPeers && !model.isBuffering && model.phase == PlayerModel.Phase.Ready) PlayPause(model, Modifier.align(Alignment.Center), 34.dp, 64.dp)
                    }
                }
                // Узкому кадру кнопка подсказки достаётся вместе с репликой: реплика уходит выше
                val asked = if (scrub == null) model.offer else Playback.Offer.None
                val skip = asked is Playback.Offer.Skip && (seen || model.offerFresh)
                val tight = phone || panel > 0.dp
                val lift = when {
                    locked && controls -> 88.dp
                    // Стоя места между кнопкой и пуском нет — на эти секунды реплика встаёт над ними
                    portrait -> if (seen && skip) 158.dp else if (skip) 62.dp else if (seen) 54.dp else 0.dp
                    tight && asked is Playback.Offer.Next -> if (seen) 246.dp else 154.dp
                    seen -> if (skip && panel > 0.dp) 178.dp else 128.dp
                    else -> 0.dp
                }
                // Поверх затемнения, иначе реплики сереют вместе с кадром. Пока ведут полосу, на их месте кадр предпросмотра
                Box(seat) { Subtitles(if (told || scrub != null) emptyList() else model.cues, lift) }
                if (scrub == null) Offers(model, seat.padding(pad), portrait, seen)
                // Выше управления: пока стикер в руке, касание кадра — это бросок
                model.together?.let { StickerLayer(model, it, seat) }
                if (model.findingPeers) PeersWait(seat, close) else if (model.phase == PlayerModel.Phase.Loading || model.isBuffering) Box(seat, Alignment.Center) { Spin(44.dp, Color.White) }
                val under = if (portrait) 8.dp else top + 52.dp
                if (model.showStats) StatsBox(model, Modifier.padding(pad).padding(top = under))
                model.notice?.let { NoticeLine(it, { model.act(it) }, seat.padding(top = if (portrait) 12.dp else under)) }
                model.together?.let { t ->
                    Box(seat.padding(horizontal = 16.dp).padding(top = under), Alignment.TopCenter) { RoomNote(t) }
                    ChatOver(model, t, seat.padding(horizontal = edge).padding(top = under, bottom = if (portrait) 16.dp else 110.dp))
                }
            }
            Beside(model, beside, panel, max(8.dp, cut.calculateTopPadding()), cut.calculateRightPadding(dir)) { side = null }
            Fading(side == Side.Settings && !portrait, Modifier.align(Alignment.BottomEnd).padding(pad).padding(bottom = 64.dp)) {
                Box(Modifier.width(320.dp).heightIn(max = high - top - 76.dp).clip(RoundedCornerShape(14.dp)).background(Color.ink3).verticalScroll(rememberScrollState()).padding(6.dp)) { PlayerSettings(model) { side = null; locked = true; show() } }
            }
            if (locked) Fading(controls, Modifier.align(Alignment.BottomCenter).padding(bottom = 24.dp)) { Box(Modifier.clip(RoundedCornerShape(10.dp)).background(Color.Black.copy(alpha = 0.72f))) { GhostButton(L("Снять защиту"), { locked = false; show() }, icon = Ic.unlock) } }
        }
        // Пока раздача открывается, выбирать нечего
        if (portrait && model.session != null) Below(model, tab) { tab = it }
    }
}

@Composable
internal fun Fading(on: Boolean, modifier: Modifier, content: @Composable () -> Unit) = AnimatedVisibility(on, modifier, enter = fadeIn(tween(180)), exit = fadeOut(tween(300))) { content() }

// Кадр

@Composable
internal fun Video(model: PlayerModel, modifier: Modifier = Modifier) = BoxWithConstraints(modifier.fillMaxSize().clearAndSetSemantics {}, Alignment.Center) {
    val b = Frame.box(maxWidth.value.toDouble(), maxHeight.value.toDouble(), model.pictureAspect, model.filled)
    // Округление до точек оставило бы у края тёмную нитку
    fun snug(x: Double, all: Dp) = if (abs(x - all.value) < 1.5) all else x.dp
    PlayerSurface(model.enhancer.screen, Modifier.requiredSize(snug(b.width, maxWidth), snug(b.height, maxHeight)), SURFACE_TYPE_SURFACE_VIEW)
}

/** Касания кадра: показать управление, ±10 с двойным, вдвое быстрее — пока держат, щипком — на весь экран */
@Composable
private fun Touches(model: PlayerModel, tap: () -> Unit, active: Boolean) {
    var flash by remember { mutableStateOf<Int?>(null) }
    val touched by rememberUpdatedState(tap)
    val on by rememberUpdatedState(active)
    Box(Modifier.fillMaxSize().clearAndSetSemantics {}
        .pointerInput(model) {
            awaitEachGesture {
                awaitFirstDown(false)
                var zoom = 1f
                do { val e = awaitPointerEvent(); if (e.changes.size > 1) { zoom *= e.calculateZoom(); e.changes.forEach { it.consume() } } } while (e.changes.any { it.pressed })
                if (on) if (zoom > 1.12f) model.filled = true else if (zoom < 0.9f) model.filled = false
            }
        }
        .pointerInput(model) {
            detectTapGestures(
                onTap = { touched() },
                onDoubleTap = { p -> if (on) { val s = if (p.x < size.width / 2) -10 else 10; model.jump(s); flash = s } else touched() },
                onLongPress = { if (on) model.rush(true) },
                onPress = { tryAwaitRelease(); model.rush(false) },
            )
        }) {
        flash?.let { s ->
            LaunchedEffect(s, model.positionMs) { delay(500); flash = null }
            Box(Modifier.align(if (s < 0) Alignment.CenterStart else Alignment.CenterEnd).fillMaxHeight().fillMaxWidth(0.5f), Alignment.Center) { Sign(if (s < 0) Ic.back10 else Ic.forward10, 40.dp, color = Color.White) }
        }
        if (model.rushing) Row(Modifier.align(Alignment.TopCenter).padding(top = 16.dp).background(Color.Black.copy(alpha = 0.72f), RoundedCornerShape(8.dp)).padding(horizontal = 12.dp, vertical = 6.dp)) { Txt(Format.speed(2f), 14, Semi, fixed = true) }
    }
}

/** Затемнение под шапкой и нижним рядом: от края до края, вырез и отступы его не режут */
@Composable
private fun BoxScope.Shade(portrait: Boolean) {
    Box(Modifier.align(Alignment.TopCenter).fillMaxWidth().height(if (portrait) 70.dp else 120.dp).background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.75f), Color.Transparent))))
    Box(Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(if (portrait) 90.dp else 190.dp).background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.88f)))))
}

/** Шапка: закрыть, что идёт, серии и те, кто рядом */
@Composable
private fun Head(model: PlayerModel, portrait: Boolean, side: Side?, open: (Side) -> Unit, close: () -> Unit, turn: () -> Unit) = Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
    val phone = LocalConfiguration.current.smallestScreenWidthDp < 600
    val app = LocalApp.current
    SignButton(Ic.down, L("Закрыть плеер"), close, side = 48.dp)
    Column(Modifier.weight(1f).padding(horizontal = 6.dp)) {
        if (!portrait) {
            val sub = model.subtitle
            if (sub == null) Txt(model.title, 17, Semi, fixed = true, lines = 1) else { Txt(model.title, 13, color = Color.text2, fixed = true, lines = 1); Txt(sub, 17, Semi, fixed = true, lines = 1) }
        }
    }
    if (!portrait && model.session != null) {
        if (model.session?.episode != null) SignButton(Ic.episodes, L("Серии"), { open(Side.Episodes) }, side = 48.dp, fill = if (side == Side.Episodes) Color.fill2 else Color.Transparent)
        if (app.me != null) Together(model.together, side == Side.Together) { open(Side.Together) }
        if (Metrics.quest) HallButton()
    }
    if (phone) SignButton(if (portrait) Ic.fit else Ic.fill, if (portrait) L("Во весь экран") else L("Свернуть"), turn, side = 48.dp)
}
@Composable
internal fun Together(t: Together?, on: Boolean, open: () -> Unit) {
    val n = t?.room?.people?.size
    Press(open, label = listOfNotNull(L("Вместе"), n?.let(Format::people)).joinToString(", "), shape = CircleShape) {
        Row(Modifier.heightIn(min = 48.dp).background(if (on) Color.fill2 else Color.Transparent, CircleShape).padding(horizontal = 13.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            Box {
                Sign(if (t == null) Ic.people else Ic.chat, 22.dp)
                if ((t?.unread ?: 0) > 0) Box(Modifier.align(Alignment.TopEnd).size(8.dp).background(Color.amber, CircleShape))
            }
            if (n != null) Txt("$n", 14, Medium, fixed = true)
        }
    }
}

@Composable
internal fun PlayPause(model: PlayerModel, modifier: Modifier = Modifier, size: Dp = 26.dp, side: Dp = 48.dp) =
    SignButton(if (model.isPlaying) Ic.pause else Ic.play, if (model.isPlaying) L("Пауза") else L("Смотреть"), model::toggle, modifier, size, side)

/** Нижний ряд: пуск, время, дорожки, настройки. Остальное — в шапке: дважды одного и того же нет */
@Composable
private fun Foot(model: PlayerModel, scrub: Int?, space: Dp, side: Side?, open: (Side) -> Unit) = Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
    PlayPause(model)
    Clock(model, scrub, Modifier.weight(1f).padding(start = 6.dp))
    if (model.session == null) return@Row
    val audio = model.audio
    val named = side == null || side == Side.Settings
    Press({ open(Side.Tracks) }, label = L("Озвучка и\u00A0субтитры"), shape = RoundedCornerShape(24.dp)) {
        Row(Modifier.heightIn(min = 48.dp).background(if (side == Side.Tracks) Color.fill2 else Color.Transparent).padding(horizontal = 13.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            Sign(Ic.captions, 22.dp)
            if (named && space >= 600.dp && audio != null) {
                val subs = if (space < 900.dp) null else model.subtitleTrack?.let { if (it.forced) L("надписи") else L("субтитры") } ?: L("без субтитров")
                Txt(listOfNotNull(Format.audioName(audio), subs).joinToString(" · "), 14, modifier = Modifier.widthIn(max = 320.dp), fixed = true, lines = 1)
            }
        }
    }
    // Скорость на виду, только если она не обычная
    if (model.rate != 1f && named) Txt(Format.speed(model.rate), 14, Medium, fixed = true, digits = true)
    SignButton(if (model.sleep == PlayerModel.Sleep.Off) Ic.gear else Ic.moon, L("Настройки просмотра"), { open(Side.Settings) }, side = 48.dp, fill = if (side == Side.Settings) Color.fill2 else Color.Transparent)
}

@Composable
private fun BoxScope.PauseInfo(model: PlayerModel) = Column(Modifier.align(Alignment.CenterStart).padding(start = 12.dp).widthIn(max = 540.dp), Arrangement.spacedBy(8.dp)) {
    Txt(L("Вы смотрите"), 14, color = Color.text3, fixed = true)
    Heading(model.title, (38 * Format.headingScale(model.title)).toInt())
    model.subtitle?.let { Txt(it, 19, Medium, fixed = true) }
    (model.session?.episode?.overview ?: model.session?.title?.overview)?.let { Txt(it, 15, color = Color.text2, fixed = true, lines = 4) }
}

// Пропустить и следующая серия

/** `low` — отступ от нижнего края вместо обычного */
@Composable
internal fun Offers(model: PlayerModel, modifier: Modifier, portrait: Boolean, controls: Boolean, low: Dp? = null) = Box(modifier.padding(bottom = low ?: if (portrait) (if (controls) 62.dp else 10.dp) else if (controls) 124.dp else 32.dp), Alignment.BottomEnd) {
    when (val o = model.offer) {
        is Playback.Offer.Skip -> if (controls || model.offerFresh) Press(model::skip, shape = RoundedCornerShape(8.dp)) {
            Box(Modifier.heightIn(min = 48.dp).background(Color.Black.copy(alpha = 0.68f)).padding(horizontal = if (portrait) 14.dp else 18.dp), Alignment.Center) { Txt(Format.skip(o.marker.type), if (portrait) 14 else 15, Medium, fixed = true) }
        }
        is Playback.Offer.Next -> model.session?.next?.let { NextUp(model, it, portrait) }
        else -> {}
    }
}
@Composable
private fun NextUp(model: PlayerModel, n: Episode, portrait: Boolean) {
    val app = LocalApp.current
    val left = model.nextLeftMs?.let { (it + 999) / 1000 }
    val buttons = @Composable {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PlayButton(if (portrait) L("Следующая") + (left?.let { " · $it" } ?: "") else L("Смотреть"), { app.go { model.playNext() } }, icon = Ic.play, compact = true)
            GhostButton(L("Титры"), { model.creditsDismissed = true }, compact = true)
        }
    }
    if (portrait) buttons() else Row(Modifier.background(Color.Black.copy(alpha = 0.86f), RoundedCornerShape(14.dp)).border(1.dp, Color.line, RoundedCornerShape(14.dp)).padding(12.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Picture(n.still, 140.dp, Modifier.size(140.dp, 79.dp).clip(RoundedCornerShape(6.dp)), veiled = app.hides(n))
        Column(Modifier.widthIn(max = 260.dp), Arrangement.spacedBy(8.dp)) {
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Txt(L("Следующая серия") + (left?.let { L(" через %@\u00A0с", it) } ?: ""), 13, color = Color.text2, fixed = true, digits = true, lines = 1)
                Txt(Format.heading(app.safe(n)), 16, Semi, fixed = true, lines = 1)
            }
            buttons()
        }
    }
}

@Composable
internal fun NoticeLine(n: PlayerModel.Tip, act: () -> Unit, modifier: Modifier) = Box(modifier.padding(horizontal = 16.dp), Alignment.TopCenter) {
    Row(Modifier.widthIn(max = 560.dp).background(Color.Black.copy(alpha = 0.9f), RoundedCornerShape(10.dp)).border(1.dp, Color.line, RoundedCornerShape(10.dp)).padding(horizontal = 16.dp, vertical = if (n.action == null) 10.dp else 0.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
        Txt(n.text, 14, modifier = Modifier.weight(1f, false), fixed = true)
        if (n.action != null) Press(act) { Box(Modifier.heightIn(min = 48.dp), Alignment.Center) { Txt(n.action, 14, Semi, color = Color.amber, fixed = true) } }
    }
}

@Composable
internal fun Failure(why: String, modifier: Modifier, retry: () -> Unit, close: () -> Unit) = Column(modifier.padding(20.dp), Arrangement.spacedBy(12.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
    Txt(L("Видео не открылось"), 19, Semi, fixed = true)
    Txt(why, 14, modifier = Modifier.widthIn(max = 420.dp), color = Color.text2, align = TextAlign.Center, fixed = true, lines = 3)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { GhostButton(L("Повторить"), retry, compact = true); GhostButton(L("Закрыть"), close, compact = true) }
}

/** Сервер ждёт участников раздачи: видно, почему долго, и можно уйти */
@Composable
internal fun PeersWait(modifier: Modifier, focus: FocusRequester? = null, cancel: () -> Unit) = Column(modifier, Arrangement.spacedBy(10.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
    Spin(40.dp, Color.White)
    Txt(L("Ищем участников…"), 16, Semi, fixed = true)
    Txt(L("Раздача открывается до\u00A0минуты"), 13, color = Color.text2, fixed = true)
    GhostButton(L("Отмена"), cancel, if (focus != null) Modifier.focusRequester(focus) else Modifier, compact = true)
}
@Composable
private fun PeersWait(modifier: Modifier, cancel: () -> Unit) = PeersWait(modifier, null, cancel)

// Панель рядом с кадром

@Composable
private fun BoxScope.Beside(model: PlayerModel, side: Side?, width: Dp, top: Dp, end: Dp, close: () -> Unit) {
    // Пока панель уезжает, в ней остаётся прежнее содержимое
    var last by remember { mutableStateOf<Pair<Side, Dp>?>(null) }
    if (side != null) last = side to width
    val (s, w) = last ?: return
    AnimatedVisibility(side != null, Modifier.align(Alignment.CenterEnd), enter = slideInHorizontally(tween(240)) { it }, exit = slideOutHorizontally(tween(200)) { it }) {
        Row(Modifier.fillMaxHeight().width(w).background(Color.Black).pointerInput(Unit) { detectTapGestures {} }) {
            Box(Modifier.fillMaxHeight().width(1.dp).background(Color.hair))
            Column(Modifier.weight(1f).padding(top = top, end = end).imePadding()) {
                Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Txt(s.title, 19, Semi, Modifier.weight(1f).semantics { heading() }, fixed = true, lines = 1)
                    SignButton(Ic.close, L("Закрыть панель"), close, size = 18.dp, side = 48.dp)
                }
                val inside = PaddingValues(start = 20.dp, end = 20.dp, bottom = 24.dp)
                when (s) {
                    Side.Episodes -> EpisodesPanel(model, Modifier.fillMaxSize(), inside)
                    Side.Together -> if (model.together?.room != null) RoomPanel(model, Modifier.fillMaxSize().padding(start = 20.dp, end = 12.dp, bottom = 10.dp)) else Column(Modifier.verticalScroll(rememberScrollState()).padding(inside)) { RoomPanel(model, Modifier.padding(top = 4.dp)) }
                    else -> Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(inside)) {
                        if (w > 600.dp) Row(horizontalArrangement = Arrangement.spacedBy(32.dp)) { AudioChoice(model, Modifier.weight(1f)); SubtitleSelect(model, Modifier.weight(1f)) }
                        else { AudioChoice(model); Spacer(Modifier.height(24.dp)); SubtitleSelect(model) }
                    }
                }
            }
        }
    }
}

// Под кадром на телефоне стоя

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Below(model: PlayerModel, tab: Side, pick: (Side) -> Unit) {
    val app = LocalApp.current
    val e = model.session?.episode
    val all = Side.entries.filter { if (it == Side.Episodes) e != null else it != Side.Together || app.me != null }
    // Чату нужна вся высота под кадром
    if (tab == Side.Together && model.together?.room != null) return Column(Modifier.fillMaxSize().imePadding().navigationBarsPadding().padding(horizontal = 16.dp).padding(bottom = 8.dp), Arrangement.spacedBy(8.dp)) { Tabs(all, tab, pick); RoomPanel(model, Modifier.fillMaxSize()) }
    val list = rememberLazyListState()
    val series = if (tab == Side.Episodes) episodesNow(model) else null
    val now = series?.list?.indexOfFirst { it.id == e?.id } ?: -1
    LaunchedEffect(tab, now >= 0) { if (tab == Side.Episodes && now > 2) list.scrollToItem(2 + now, -180) }
    LazyColumn(Modifier.fillMaxSize(), list, PaddingValues(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 24.dp + WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding())) {
        item("about") {
            Column(Modifier.padding(bottom = 8.dp), Arrangement.spacedBy(6.dp)) {
                if (e != null) { Txt(L("%@ · %@ сезон, %@ серия", model.title, e.season, e.number), 12, Medium, color = Color.text2, lines = 2); Heading(e.title ?: L("%@ серия", e.number), 24) }
                else Heading(model.title, if (model.title.length > 60) 19 else 24)
                (e?.overview ?: model.session?.title?.overview)?.let { Overview(it, 14) }
            }
        }
        stickyHeader("tabs") { Column(Modifier.background(Color.Black).padding(bottom = 14.dp)) { Tabs(all, tab, pick) } }
        when (tab) {
            Side.Episodes -> if (series != null) episodes(app, model, series)
            Side.Together -> item("room") { RoomPanel(model) }
            Side.Settings -> item("settings") { PlayerSettings(model, 0.dp) }
            Side.Tracks -> { item("audio") { AudioChoice(model) }; item("subs") { SubtitleSelect(model, Modifier.padding(top = 24.dp)) } }
        }
    }
}
@Composable
private fun Tabs(all: List<Side>, tab: Side, pick: (Side) -> Unit) = Column {
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()), Arrangement.spacedBy(24.dp)) {
        for (s in all) Press({ pick(s) }, label = s.title, selected = s == tab, shape = RoundedCornerShape(0.dp)) {
            Box(Modifier.height(48.dp)) {
                Txt(s.short, 15, Medium, Modifier.align(Alignment.Center), color = if (s == tab) Color.text1 else Color.text2, lines = 1)
                if (s == tab) Box(Modifier.matchParentSize(), Alignment.BottomCenter) { Box(Modifier.fillMaxWidth().height(2.dp).background(Color.amber, CircleShape)) }
            }
        }
    }
    Hair()
}
