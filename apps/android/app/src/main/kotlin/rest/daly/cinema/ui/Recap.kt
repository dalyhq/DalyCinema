package rest.daly.cinema.ui

import android.content.Context
import android.os.Build
import android.provider.Settings
import android.view.WindowManager
import android.view.accessibility.AccessibilityManager
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import java.util.TimeZone
import kotlin.math.abs
import kotlinx.coroutines.delay
import rest.daly.cinema.app.Loadable
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.RecapAsk
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Recap
import rest.daly.cinema.core.RecapInvite
import rest.daly.cinema.core.RecapStory
import rest.daly.cinema.core.Scope

// Приглашение

/** Одна спокойная карточка под витриной. Главное действие экрана — на витрине, поэтому здесь кнопка тихая */
@Composable
fun RecapInviteCard(invite: RecapInvite, compact: Boolean = false, onFocus: BackdropFocus? = null) {
    val app = LocalApp.current
    val see = { app.recapping = RecapAsk(invite.year) }
    val hide = { app.go { app.seenRecap(invite.year) }; Unit }
    var menu by remember { mutableStateOf(false) }
    Box(Modifier.fillMaxWidth().padding(horizontal = Metrics.pad, vertical = if (Metrics.tv) 10.dp else 0.dp)) {
        Press(
            see, Modifier.fillMaxWidth(), onLong = if (Metrics.tv) ({ menu = true }) else null, label = "${invite.title}. ${invite.text}", lit = Lit.Ring, shape = RoundedCornerShape(12.dp),
            onFocus = onFocus?.let { { it(invite.art) } },
        ) { InviteFace(invite, compact) }
        if (Metrics.tv) Menu(menu, { menu = false }, listOf(Item(L("Смотреть"), Ic.playLine, run = see), Item(L("Скрыть"), Ic.close, run = hide)), invite.title)
        else SignButton(Ic.close, L("Скрыть"), hide, Modifier.align(Alignment.TopEnd).padding(4.dp), size = 18.dp, side = 48.dp, color = Color.text2)
    }
}
@Composable
private fun InviteFace(invite: RecapInvite, compact: Boolean) = BoxWithConstraints(Modifier.fillMaxWidth().heightIn(min = if (Metrics.tv) 168.dp else if (compact) 188.dp else 200.dp)) {
    val full = maxWidth
    val words = @Composable { m: Modifier ->
        Column(m, Arrangement.spacedBy(4.dp)) { Txt(invite.title, if (compact) 30 else 40, Bold, color = Color.text1); Txt(invite.text, 15, color = Color.text2) }
    }
    // Нажимается вся карточка, это только подпись
    val watch = @Composable {
        Row(Modifier.background(Color.fill3, RoundedCornerShape(10.dp)).heightIn(min = 44.dp).padding(horizontal = 18.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) { Sign(Ic.play, 16.dp, color = Color.text1); Txt(L("Смотреть"), 15, Semi, color = Color.text1, lines = 1) }
    }
    Box(Modifier.matchParentSize()) {
        Picture(invite.art, full, Modifier.fillMaxSize(), symbol = false)
        Box(Modifier.fillMaxSize().background(Brush.horizontalGradient(listOf(Color.Black.copy(alpha = 0.82f), Color.Black.copy(alpha = if (compact) 0.45f else 0.2f)))))
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.5f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.6f))))
    }
    if (compact) Column(Modifier.align(Alignment.BottomStart).padding(20.dp).padding(top = 24.dp), Arrangement.spacedBy(16.dp)) { words(Modifier); watch() }
    else Row(Modifier.align(Alignment.BottomStart).padding(20.dp), Arrangement.spacedBy(24.dp), Alignment.Bottom) { words(Modifier.weight(1f)); watch() }
}

// Рассказ

/** Сколько прошло у карточки: читает только полоска, и только когда рисует, — остальной экран на каждый шаг не строится заново */
private class RecapClock { var part by mutableFloatStateOf(0f) }

/** Столько карточка на экране, если её не держат, секунд */
private const val PACE = 7f

/** Рассказ карточками во весь экран. Своё окно: фокус пульта и чтение с экрана не уходят под него */
@Composable
fun RecapScreen(ask: RecapAsk, onClose: () -> Unit) = Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
    val view = LocalView.current
    DisposableEffect(view) {
        (view.parent as? DialogWindowProvider)?.window?.let { w ->
            WindowCompat.getInsetsController(w, view).apply { systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE; hide(WindowInsetsCompat.Type.statusBars()) }
            if (Build.VERSION.SDK_INT >= 28) w.attributes = w.attributes.apply { layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES }
        }
        view.keepScreenOn = true
        onDispose { view.keepScreenOn = false }
    }
    val d = LocalDensity.current
    // Крупный системный текст рассказ уважает, но до предела, за которым карточка перестала бы помещаться
    CompositionLocalProvider(LocalDensity provides Density(d.density, d.fontScale.coerceAtMost(1.35f)), LocalInk provides Color.text1) { Story(ask, onClose) }
}

@Composable
private fun Story(ask: RecapAsk, onClose: () -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val loader = remember { Loader<Recap>() }
    var story by remember { mutableStateOf<RecapStory?>(null) }
    var picture by remember { mutableStateOf<RecapPicture?>(null) }
    val clock = remember { RecapClock() }
    var stopped by remember { mutableStateOf(ask.hold) }
    var touching by remember { mutableStateOf(false) }
    var pulled by remember { mutableFloatStateOf(0f) }
    val root = remember { FocusRequester() }
    val spoken = spokenAloud()
    // Без анимаций и с чтением с экрана листает только сам человек
    val manual = spoken || remember { Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }

    suspend fun load() {
        // Итогов за этот год нет — это не сбой, повторять незачем
        loader.load(app) { try { it.get("/api/recap/${ask.year}", "tz" to TimeZone.getDefault().id) } catch (e: ApiError) { if (e.isNotFound) Recap(ask.year, "") else throw e } }
        val r = loader.value ?: return
        if (story == null) story = RecapStory.of(r.cards, ask.card)
        // Картинка рисуется сразу целиком: без загруженных постеров на ней остались бы пустые места
        if (!Metrics.tv) r.finale?.let { picture = RecapPicture.make(context, app.api, it) }
    }
    fun turn(next: RecapStory?) { if (next != null) { clock.part = 0f; story = next } }
    fun next() = turn(story?.next())
    fun back() = turn(story?.back())
    LaunchedEffect(Unit) { load() }

    val s = story
    val asked = s?.guess != null
    LaunchedEffect(s?.at, asked) {
        if (s == null) return@LaunchedEffect
        if (Metrics.tv && !asked) { delay(50); runCatching { root.requestFocus() } }
        if (s.last) app.go { app.seenRecap(ask.year) }
        // Следующая карточка должна открыться уже с картинками
        s.cards.getOrNull(s.at + 1)?.let { c ->
            val wide = context.resources.displayMetrics.widthPixels.toFloat()
            for ((path, px) in listOf(c.art to wide) + c.items.map { it.poster to 480f }) app.api?.image(path, pictureStep(px))?.let { SingletonImageLoader.get(context).enqueue(ImageRequest.Builder(context).data(it).build()) }
        }
    }
    val running = s != null && !manual && !stopped && !touching && !asked
    LaunchedEffect(s?.at, asked, running) {
        if (!running) return@LaunchedEffect
        var was = 0L
        // Приложение свернули — кадры встали, и время вместе с ними
        while (clock.part < 1f) withFrameNanos { now -> if (was != 0L) clock.part = minOf(1f, clock.part + minOf((now - was) / 1e9f, 0.1f) / PACE); was = now }
        next()
    }
    // Верно ли — видно сразу, сам ответ — чуть погодя
    LaunchedEffect(s?.at, asked, s?.choice) { if (asked && s.choice != null) { delay(if (spoken) 3000 else 1500); next() } }

    fun key(e: KeyEvent): Boolean {
        val go: () -> Unit = when (e.key) {
            Key.DirectionLeft -> { { back() } }
            Key.DirectionRight -> { { next() } }
            Key.MediaPlayPause, Key.MediaPlay, Key.MediaPause -> { { stopped = !stopped } }
            else -> return false
        }
        if (e.type == KeyEventType.KeyDown) go()
        return true
    }
    BoxWithConstraints(
        Modifier.fillMaxSize().background(Color.Black).onPreviewKeyEvent { s != null && key(it) }
            // Кнопок на карточке нет — нажатие листает дальше
            .onKeyEvent { e -> (s != null && e.key in listOf(Key.DirectionCenter, Key.Enter, Key.NumPadEnter, Key.Spacebar)).also { if (it && e.type == KeyEventType.KeyDown) next() } }
            .focusRequester(root).focusable(),
    ) {
        if (s == null) {
            Box(Modifier.align(Alignment.Center)) { Loadable(loader, { app.go { load() } }) { MessageView(Ic.films, L("Итоги года"), L("За\u00A0этот год рассказывать пока не\u00A0о\u00A0чем.")) } }
            if (!Metrics.tv) Box(Modifier.fillMaxSize().safe().padding(horizontal = 16.dp, vertical = RecapStage.TOP)) { Cross(onClose, Modifier.align(Alignment.TopEnd)) }
            return@BoxWithConstraints
        }
        val all = DpSize(maxWidth, maxHeight)
        val shift by animateFloatAsState(pulled, if (touching) snap() else spring(), label = "")
        Box(Modifier.fillMaxSize().graphicsLayer { translationY = shift / 3 }.then(if (Metrics.tv) Modifier else Modifier.pointerInput(Unit) {
            // Справа — дальше, слева — назад, держать — пауза, вниз — закрыть
            awaitEachGesture {
                val down = awaitFirstDown()
                touching = true
                try {
                    while (true) {
                        // Касание забрала система или кнопка: листать нечего
                        val c = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                        val d = c.position - down.position
                        pulled = maxOf(0f, d.y)
                        if (!c.changedToUpIgnoreConsumed()) { if (c.isConsumed) break; continue }
                        val far = 50.dp.toPx(); val still = 12.dp.toPx()
                        if (d.y > 90.dp.toPx() && d.y > abs(d.x)) onClose()
                        else if (abs(d.x) > far && abs(d.x) > abs(d.y)) { if (d.x < 0) next() else back() }
                        else if (c.uptimeMillis - down.uptimeMillis < 350 && abs(d.x) < still && abs(d.y) < still) { if (down.position.x < size.width * 0.33f) back() else next() }
                        break
                    }
                } finally { touching = false; pulled = 0f }
            }
        })) {
            // Кадр ответа на вопрос отвечает раньше самого ответа
            Crossfade(s.card.art.takeIf { !asked }, animationSpec = tween(300), label = "") { art ->
                if (art != null) Box(Modifier.fillMaxSize()) {
                    val low = all.height < 480.dp
                    Picture(art, all.width, Modifier.fillMaxSize(), symbol = false, fill = Color.Black)
                    Scrim(all.width >= 600.dp)
                    Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = if (low && !Metrics.tv) 0.45f else 0.18f)))
                    // Полоски и крестик видны и на светлом небе
                    Box(Modifier.fillMaxWidth().height(180.dp).background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.6f), Color.Transparent))))
                }
            }
            BoxWithConstraints(Modifier.fillMaxSize().safe()) {
                val stage = RecapStage(maxWidth, maxHeight)
                Crossfade(s.at to asked, animationSpec = tween(300), label = "") { (at, question) ->
                    val card = s.cards[at]
                    val guess = card.guess
                    if (question && guess != null) RecapQuestion(guess, s.picked[at], stage) { story = s.pick(it); if (Metrics.tv) runCatching { root.requestFocus() } }
                    else RecapCardView(card, stage) { Finish(picture, loader.value?.season, stage) { season -> onClose(); app.jump = Route.Explore("season", season, Scope.all) } }
                }
            }
        }
        BoxWithConstraints(Modifier.fillMaxSize().safe()) {
            val pad = RecapStage(maxWidth, maxHeight).pad
            Column(Modifier.padding(horizontal = pad).padding(top = RecapStage.TOP)) {
                Strips(s, clock, manual && !asked)
                if (!Metrics.tv) Cross(onClose, Modifier.align(Alignment.End))
            }
            // Чтению с экрана нужны настоящие кнопки
            if (spoken) {
                if (s.at > 0) SignButton(Ic.left, L("Назад"), ::back, Modifier.align(Alignment.CenterStart), side = 48.dp, color = Color.text3)
                if (!s.last) SignButton(Ic.right, L("Дальше"), ::next, Modifier.align(Alignment.CenterEnd), side = 48.dp, color = Color.text3)
            }
        }
        // Новая карточка читается сама: место одно, меняются слова
        val choice = s.choice
        val words = s.guess?.let { if (choice == null) it.question else verdict(choice == it.answer) } ?: listOfNotNull(s.card.top, s.card.value, s.card.text).joinToString(". ")
        Box(Modifier.size(1.dp).clearAndSetSemantics { liveRegion = LiveRegionMode.Polite; contentDescription = words })
    }
}

internal fun verdict(right: Boolean) = if (right) L("Угадали") else L("А\u00A0вот и\u00A0нет")

/** Вырез камеры и полоса жестов; на телевизоре поля свои */
@Composable
private fun Modifier.safe() = if (Metrics.tv) this else windowInsetsPadding(WindowInsets.displayCutout.union(WindowInsets.navigationBars))

@Composable
private fun Cross(onClose: () -> Unit, modifier: Modifier) = SignButton(Ic.close, L("Закрыть"), onClose, modifier.graphicsLayer { translationX = 13.dp.toPx() }, side = 48.dp, color = Color.text1)

/** Полоски карточек вверху: прошедшие полные, у нынешней идёт время */
@Composable
private fun Strips(s: RecapStory, clock: RecapClock, full: Boolean) {
    val label = L("%@ из\u00A0%@", s.at + 1, s.cards.size)
    Row(Modifier.fillMaxWidth().clearAndSetSemantics { contentDescription = label }, Arrangement.spacedBy(4.dp)) {
        for (i in s.cards.indices) Box(Modifier.weight(1f).height(3.dp).clip(RoundedCornerShape(2.dp)).drawBehind {
            drawRoundRect(Color.White.copy(alpha = 0.24f), cornerRadius = CornerRadius(size.height / 2))
            val part = if (i < s.at || i == s.at && full) 1f else if (i == s.at) clock.part else 0f
            drawRect(Color.amber, size = Size(size.width * part, size.height))
        })
    }
}

/** Чем закончить: поделиться и пойти выбирать кино. На телевизоре делиться некуда */
@Composable
private fun Finish(picture: RecapPicture?, season: String?, stage: RecapStage, shelf: (String) -> Unit) {
    val context = LocalContext.current
    if (Metrics.tv) {
        val here = remember { FocusRequester() }
        if (season != null) { GhostButton(season, { shelf(season) }, Modifier.focusRequester(here)); LaunchedEffect(Unit) { delay(200); runCatching { here.requestFocus() } } }
        return
    }
    val buttons = @Composable { wide: Boolean ->
        PlayButton(L("Поделиться"), { picture?.share(context) }, icon = Ic.share, wide = wide, enabled = picture != null)
        if (season != null) GhostButton(season, { shelf(season) }, wide = wide)
    }
    Fitting(listOf(false, true), across = true) { wide ->
        if (wide) Column(verticalArrangement = Arrangement.spacedBy(10.dp)) { buttons(!stage.wide) } else Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) { buttons(false) }
    }
}

/** Включено ли чтение с экрана касанием */
@Composable
private fun spokenAloud(): Boolean {
    val m = LocalContext.current.getSystemService(Context.ACCESSIBILITY_SERVICE) as AccessibilityManager
    var on by remember { mutableStateOf(m.isTouchExplorationEnabled) }
    DisposableEffect(m) {
        val l = AccessibilityManager.TouchExplorationStateChangeListener { on = it }
        m.addTouchExplorationStateChangeListener(l)
        onDispose { m.removeTouchExplorationStateChangeListener(l) }
    }
    return on
}
