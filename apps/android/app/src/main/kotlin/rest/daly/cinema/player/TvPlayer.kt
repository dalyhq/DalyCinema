package rest.daly.cinema.player

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.Enhance
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Playback
import rest.daly.cinema.ui.*

/** Тихая кнопка поверх кадра: пропустить, следующая серия, ответ на подсказку */
private class Quick(val key: String, val title: String, val run: () -> Unit)

/**
 * Плеер с пультом. Управления нет — стрелки сразу перематывают, OK ставит на паузу, вверх и вниз открывают панель; «назад» прячет её и только потом выходит.
 */
@Composable
internal fun TvPlayer(model: PlayerModel) {
    val app = LocalApp.current
    var bar by remember { mutableStateOf(false) }
    var panel by remember { mutableStateOf<Side?>(null) }
    var scrub by remember { mutableStateOf<Int?>(null) }
    var wake by remember { mutableIntStateOf(0) }
    val seat = remember { FocusRequester() }
    val line = remember { FocusRequester() }
    val first = remember { FocusRequester() }
    val inside = remember { FocusRequester() }
    val doors = remember { Side.entries.associateWith { FocusRequester() } }
    /** Откуда открыли панель: туда и вернёмся */
    var from by remember { mutableStateOf<Side?>(null) }
    val close = { app.go { app.closePlayer() }; Unit }
    val failed = model.phase as? PlayerModel.Phase.Failed

    val quick = buildList {
        model.notice?.let { n -> if (n.action != null) add(Quick("notice", n.action) { model.act(n) }) }
        when (val o = model.offer) {
            is Playback.Offer.Skip -> add(Quick("skip", Format.skip(o.marker.type), model::skip))
            is Playback.Offer.Next -> {
                add(Quick("next", L("Следующая серия")) { app.go { model.playNext() } })
                if (model.nextLeftMs != null) add(Quick("credits", L("Смотреть титры")) { model.creditsDismissed = true })
            }
            else -> {}
        }
    }
    val quiet = !bar && panel == null && scrub == null
    val offers = quiet && quick.isNotEmpty()

    /** Держат стрелку — шаг растёт: через весь фильм проходят за несколько секунд */
    fun step(way: Int, times: Int) {
        if (model.durationMs <= 0) return
        val by = if (times > 40) 60_000 else if (times > 12) 30_000 else 10_000
        scrub = ((scrub ?: model.positionMs) + way * by).coerceIn(0, maxOf(0, model.durationMs - 500))
    }
    fun land() { scrub?.let(model::seek); scrub = null }
    fun ok() { if (scrub != null) land() else { val was = model.isPlaying; model.toggle(); if (was) bar = true } }
    /** Стрелки и OK на полосе времени и когда управления нет вовсе */
    fun drive(e: KeyEvent): Boolean {
        val n = e.nativeKeyEvent.repeatCount
        if (e.type != KeyEventType.KeyDown) return false
        when (e.key) {
            Key.DirectionLeft -> step(-1, n)
            Key.DirectionRight -> step(1, n)
            Key.DirectionCenter, Key.Enter, Key.NumPadEnter -> if (n == 0) ok()
            else -> return false
        }
        return true
    }

    PlayerWindow(model, false) { null }
    BackHandler { if (scrub != null) scrub = null else if (panel != null) panel = null else if (bar) bar = false else close() }
    // Стрелку отпустили — перематываем
    LaunchedEffect(scrub) { if (scrub != null) { delay(900); land() } }
    LaunchedEffect(wake, bar, panel, scrub, model.isPlaying) { if (bar && panel == null && scrub == null && model.isPlaying) { delay(4000); bar = false } }
    LaunchedEffect(model.together?.room?.id) { if (model.together?.room != null && model.together?.isHost == true && model.together?.room?.people?.size == 1) { from = Side.Together; bar = true } }
    LaunchedEffect(bar, panel, offers, quick.firstOrNull()?.key, model.phase, model.findingPeers) {
        when {
            failed != null || model.findingPeers -> first.grab()
            panel != null -> inside.grab()
            bar -> { (from?.let(doors::get) ?: line).grab(); from = null }
            offers -> first.grab()
            else -> seat.grab()
        }
    }

    Box(Modifier.fillMaxSize().onPreviewKeyEvent { e ->
        wake++
        if (e.type != KeyEventType.KeyDown || failed != null) false else when (e.key) {
            Key.MediaPlayPause -> { model.toggle(); true }
            Key.MediaPlay -> { model.play(); true }
            Key.MediaPause, Key.MediaStop -> { model.pause(); true }
            Key.MediaFastForward -> { step(1, e.nativeKeyEvent.repeatCount); true }
            Key.MediaRewind -> { step(-1, e.nativeKeyEvent.repeatCount); true }
            Key.MediaNext -> { app.go { model.playNext() }; true }
            else -> false
        }
    }.onKeyEvent { e ->
        if (bar || panel != null || failed != null || model.findingPeers || e.type != KeyEventType.KeyDown) false
        else if (e.key == Key.DirectionUp || e.key == Key.DirectionDown) { bar = true; true }
        // Между двумя кнопками стрелки ходят сами
        else if (offers && quick.size > 1) false
        else drive(e)
    }) {
        Video(model)
        val lift = if (panel != null) 296.dp else if (bar || scrub != null) 170.dp else 0.dp
        if (failed != null) Column(Modifier.fillMaxSize(), Arrangement.spacedBy(14.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
            Txt(L("Видео не открылось"), 24, Bold)
            Txt(failed.why, 15, modifier = Modifier.widthIn(max = 460.dp), color = Color.text2, align = TextAlign.Center)
            Row(Modifier.padding(top = 8.dp), Arrangement.spacedBy(12.dp)) { GhostButton(L("Повторить"), { app.go { model.retry() } }, Modifier.focusRequester(first)); GhostButton(L("Закрыть"), close) }
            return@Box
        }
        if (model.findingPeers) return@Box PeersWait(Modifier.fillMaxSize(), first, close)
        // Когда управления нет, фокус живёт здесь
        Box(Modifier.fillMaxSize().focusRequester(seat).focusable())
        model.together?.let { t ->
            StickerLayer(model, t, Modifier.fillMaxSize())
            Box(Modifier.fillMaxWidth().padding(top = 32.dp), Alignment.Center) { RoomNote(t) }
            if (panel == null) ChatOver(model, t, Modifier.fillMaxSize().padding(horizontal = Metrics.pad).padding(top = 32.dp, bottom = if (bar) 180.dp else 80.dp))
        }
        if (model.phase == PlayerModel.Phase.Loading || model.isBuffering) Spin(48.dp, Color.White, Modifier.align(Alignment.Center))
        else if (!model.isPlaying && panel == null) Sign(Ic.pause, 56.dp, Modifier.align(Alignment.Center), Color.White, 0.9f)
        if (model.showStats) StatsBox(model, Modifier.padding(horizontal = Metrics.pad, vertical = 28.dp))
        Words(model, Modifier.align(Alignment.BottomEnd).padding(end = Metrics.pad, bottom = if (bar || scrub != null) 180.dp else if (offers) 92.dp else 40.dp), panel == null)

        if (offers) Row(Modifier.align(Alignment.BottomEnd).padding(end = Metrics.pad, bottom = 32.dp).focusGroup(), Arrangement.spacedBy(4.dp)) {
            for ((i, a) in quick.withIndex()) Press(a.run, if (i == 0) Modifier.focusRequester(first) else Modifier, lit = Lit.Ring) { on ->
                Box(Modifier.heightIn(min = 44.dp).background(Color.Black.copy(alpha = 0.72f)).padding(horizontal = 18.dp), Alignment.Center) { Txt(a.title, 15, Medium, alpha = if (on) 1f else 0.72f, lines = 1) }
            }
        }

        AnimatedVisibility((bar || scrub != null) && panel == null, Modifier.align(Alignment.BottomCenter), enter = fadeIn(tween(160)), exit = fadeOut(tween(220))) {
            Box(Modifier.fillMaxWidth()) {
                Box(Modifier.matchParentSize().background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.9f)))))
                Column(Modifier.padding(horizontal = Metrics.pad).padding(top = 90.dp, bottom = 22.dp)) {
                    Row(Modifier.fillMaxWidth().padding(bottom = 6.dp), verticalAlignment = Alignment.Bottom) {
                        Column(Modifier.weight(1f)) {
                            if (scrub == null) { Txt(model.title, if (model.subtitle == null) 20 else 14, if (model.subtitle == null) Semi else Medium, alpha = if (model.subtitle == null) 1f else 0.72f, lines = 1); model.subtitle?.let { Txt(it, 20, Semi, lines = 1) } }
                        }
                        Clock(model, scrub, size = 14)
                    }
                    Timeline(model, scrub, { scrub = it }, Modifier.focusProperties { down = if (model.session != null) doors.getValue(Side.Tracks) else FocusRequester.Default }.focusRequester(line).onKeyEvent { e -> drive(e) || (e.type == KeyEventType.KeyDown && e.key == Key.DirectionUp).also { if (it) bar = false } })
                    // При перемотке с пустого кадра кнопки ни к чему
                    // Значок стоит по полю заголовка, подсветка выходит за него
                    if (bar) Row(Modifier.padding(top = 6.dp).offset(x = (-14).dp).focusGroup(), Arrangement.spacedBy(6.dp)) {
                        for (s in Side.entries) if (s != Side.Episodes || model.session?.episode != null) if (s != Side.Together || app.me != null) if (model.session != null)
                            Press({ from = s; panel = s }, Modifier.focusRequester(doors.getValue(s))) {
                                Row(Modifier.heightIn(min = 42.dp).padding(horizontal = 14.dp), Arrangement.spacedBy(9.dp), Alignment.CenterVertically) {
                                    Sign(when (s) { Side.Episodes -> Ic.episodes; Side.Tracks -> Ic.captions; Side.Together -> if (model.together == null) Ic.people else Ic.chat; Side.Settings -> if (model.sleep == PlayerModel.Sleep.Off) Ic.gear else Ic.moon }, 19.dp)
                                    Txt(s.title, 14, Medium, lines = 1)
                                }
                            }
                    }
                }
            }
        }
        AnimatedVisibility(panel != null, Modifier.align(Alignment.BottomCenter), enter = fadeIn(tween(160)), exit = fadeOut(tween(160))) {
            var last by remember { mutableStateOf(Side.Tracks) }
            panel?.let { last = it }
            Box(Modifier.fillMaxSize()) {
                Box(Modifier.matchParentSize().background(Brush.verticalGradient(0.25f to Color.Transparent, 0.52f to Color.Black.copy(alpha = 0.92f), 1f to Color.Black)))
                Box(Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(286.dp).focusGroup()) { Inside(model, last, inside) { panel = null; bar = false } }
            }
        }
        // Последними: затемнение панели не должно гасить реплики
        Subtitles(model.cues, lift)
    }
}

/** Фокус отдаём, когда цель уже на экране: сразу после смены вида её ещё нет */
private suspend fun FocusRequester.grab() { repeat(20) { delay(16); if (runCatching { requestFocus(FocusDirection.Enter) }.getOrDefault(false)) return; delay(40) } }

/** Подсказка или отсчёт до следующей серии: просто слова поверх кадра */
@Composable
private fun Words(model: PlayerModel, modifier: Modifier, shown: Boolean) {
    if (!shown) return
    val app = LocalApp.current
    val n = model.notice
    val next = model.session?.next
    val left = model.nextLeftMs
    if (n == null && (left == null || next == null)) return
    Column(modifier.background(Color.Black.copy(alpha = 0.72f), RoundedCornerShape(10.dp)).padding(horizontal = 16.dp, vertical = 10.dp), Arrangement.spacedBy(2.dp), Alignment.End) {
        if (n != null) Txt(n.text, 16, Semi, Modifier.widthIn(max = 460.dp), align = TextAlign.End)
        else if (next != null && left != null) { Txt(L("Через %@\u00A0с", (left + 999) / 1000), 13, color = Color.text2, digits = true); Txt(Format.heading(app.safe(next)), 16, Semi, lines = 1) }
    }
}

@Composable
private fun BoxScope.Inside(model: PlayerModel, side: Side, first: FocusRequester, done: () -> Unit) {
    val wide = Modifier.fillMaxSize().padding(horizontal = Metrics.pad)
    when (side) {
        Side.Episodes -> Episodes(model, first, done)
        Side.Tracks -> Row(wide, Arrangement.spacedBy(48.dp)) {
            Pillar(Modifier.weight(1f)) { AudioChoice(model, first = first) }
            Pillar(Modifier.weight(1f)) { SubtitleSelect(model) }
        }
        Side.Together -> Column(wide.verticalScroll(rememberScrollState())) { RoomPanel(model, first = first) }
        Side.Settings -> Setup(model, first, wide)
    }
}
/** Настройки просмотра; «Улучшение» — на шаг глубже, «назад» возвращает к ним */
@Composable
private fun Setup(model: PlayerModel, first: FocusRequester, wide: Modifier) {
    var deep by remember { mutableStateOf(false) }
    val door = remember { FocusRequester() }
    var been by remember { mutableStateOf(false) }
    LaunchedEffect(deep) { if (deep) { been = true; first.grab() } else if (been) door.grab() }
    BackHandler(deep) { deep = false }
    val e = model.enhancer
    if (deep) Row(wide, Arrangement.spacedBy(40.dp)) {
        Pillar(Modifier.weight(1f)) {
            GroupHead(L("Улучшение"))
            for (c in Enhance.entries) OptionLine(Format.enhance(c), e.net(c), c == e.choice, if (c == e.choice) Modifier.focusRequester(first) else Modifier) { e.choose(c) }
        }
        Pillar(Modifier.weight(1f)) {
            Spacer(Modifier.height(28.dp))
            if (e.cleans) Toggle(L("Убирать шум и\u00A0размытие"), e.clean, L("Для\u00A0старых и\u00A0сильно сжатых серий"), set = e::chooseClean)
            e.why?.let { Txt(it, 13, modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp), color = Color.text3) }
        }
        Spacer(Modifier.weight(1f))
    } else {
        Row(wide, Arrangement.spacedBy(40.dp)) {
            val (squeezed, files) = model.pictures.partition { it.squeezed }
            if (files.isNotEmpty() || e.suits) Pillar(Modifier.weight(1f)) {
                if (files.isNotEmpty()) {
                    GroupHead(L("Качество"))
                    for ((i, c) in files.withIndex()) OptionLine(c.name, c.meta, c.on, if (i == 0) Modifier.focusRequester(first) else Modifier, c.pick)
                    if (squeezed.isNotEmpty()) Txt(L("Для\u00A0слабой сети"), 13, modifier = Modifier.padding(start = 14.dp, top = 14.dp, bottom = 4.dp), color = Color.text3)
                    for (c in squeezed) OptionLine(c.name, on = c.on, pick = c.pick)
                    if (e.suits) Spacer(Modifier.height(20.dp))
                }
                if (e.suits) FormRow(L("Улучшение"), { deep = true }, modifier = Modifier.focusRequester(door), note = Format.enhance(e.choice), sub = e.why)
            }
            Pillar(Modifier.weight(1f)) {
                GroupHead(L("Скорость"))
                for ((i, r) in PlayerModel.speeds.withIndex()) OptionLine(speed(r), on = r == model.rate, modifier = if (i == 0 && files.isEmpty()) Modifier.focusRequester(first) else Modifier) { model.changeRate(r) }
            }
            Pillar(Modifier.weight(1f)) {
                if (model.together == null) {
                    GroupHead(L("Таймер сна"))
                    for (t in model.sleepChoices) OptionLine(Format.sleep(t), on = t == model.sleep) { model.changeSleep(t) }
                    Spacer(Modifier.height(20.dp))
                }
                Toggle(L("Заполнить экран"), model.filled) { model.filled = it }
                Toggle(L("Статистика"), model.showStats) { model.showStats = it }
            }
        }
    }
}
@Composable
private fun Pillar(modifier: Modifier, content: @Composable () -> Unit) = Column(modifier.fillMaxHeight().focusGroup().verticalScroll(rememberScrollState()).padding(bottom = 28.dp)) { content() }

@Composable
private fun BoxScope.Episodes(model: PlayerModel, first: FocusRequester, done: () -> Unit) {
    val app = LocalApp.current
    val s = episodesNow(model)
    val list = s.list
    if (list == null) { Box(Modifier.align(Alignment.Center).focusRequester(first).focusable()) { if (s.error != null) Txt(s.error, 15, color = Color.text3) else Spin() }; return }
    val now = maxOf(0, list.indexOfFirst { it.id == model.session?.episode?.id })
    LaunchedEffect(Unit) { first.grab() }
    ShelfRow(Modifier.padding(top = 40.dp), rememberLazyListState(now)) {
        itemsIndexed(list, { _, e -> e.id }) { i, e ->
            MediaCard(e.still, Metrics.still, 16f / 9, Format.heading(app.safe(e)), listOfNotNull(e.durationMs?.let(Format::runtime), note(e)).joinToString(" · "), { if (e.available) { done(); if (i != now) app.go { model.play(e) } } }, if (i == now) Modifier.focusRequester(first) else Modifier, veiled = app.hides(e)) {
                if (e.watched || !e.available) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.45f)))
                if (i == now) Sign(Ic.play, 32.dp, Modifier.align(Alignment.Center), Color.White)
                if (e.watched) CornerMark(Ic.checkCircleFill)
                if (e.progress > 0) ProgressLine(e.progress, Modifier.align(Alignment.BottomCenter).padding(10.dp))
            }
        }
    }
}
