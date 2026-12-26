package rest.daly.cinema.hall

import androidx.activity.compose.LocalActivityResultRegistryOwner
import androidx.activity.result.ActivityResultRegistry
import androidx.activity.result.ActivityResultRegistryOwner
import androidx.activity.result.contract.ActivityResultContract
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.app.ActivityOptionsCompat
import kotlin.math.ln
import kotlin.math.exp
import rest.daly.cinema.R
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.HallAct
import rest.daly.cinema.core.HallEyes
import rest.daly.cinema.core.HallForm
import rest.daly.cinema.core.HallRoom
import rest.daly.cinema.core.HallShape
import rest.daly.cinema.core.L
import rest.daly.cinema.player.AudioChoice
import rest.daly.cinema.player.Choice
import rest.daly.cinema.player.Clock
import rest.daly.cinema.player.EpisodesPanel
import rest.daly.cinema.player.Fading
import rest.daly.cinema.player.Failure
import rest.daly.cinema.player.Leaf
import rest.daly.cinema.player.Line
import rest.daly.cinema.player.NoticeLine
import rest.daly.cinema.player.Offers
import rest.daly.cinema.player.PeersWait
import rest.daly.cinema.player.PlayPause
import rest.daly.cinema.player.PlayerModel
import rest.daly.cinema.player.PlayerSettings
import rest.daly.cinema.player.StatsBox
import rest.daly.cinema.player.SubtitleSelect
import rest.daly.cinema.player.Subtitles
import rest.daly.cinema.player.Switch
import rest.daly.cinema.player.Timeline
import rest.daly.cinema.player.Together
import rest.daly.cinema.ui.ChatOver
import rest.daly.cinema.ui.Ic
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.ui.LocalSpace
import rest.daly.cinema.ui.LocalStage
import rest.daly.cinema.ui.Medium
import rest.daly.cinema.ui.Press
import rest.daly.cinema.ui.RoomNote
import rest.daly.cinema.ui.RoomPanel
import rest.daly.cinema.ui.Semi
import rest.daly.cinema.ui.Sign
import rest.daly.cinema.ui.SignButton
import rest.daly.cinema.ui.Space
import rest.daly.cinema.ui.Spin
import rest.daly.cinema.ui.Stage
import rest.daly.cinema.ui.StickerLayer
import rest.daly.cinema.ui.Theme
import rest.daly.cinema.ui.Txt
import rest.daly.cinema.ui.fill2
import rest.daly.cinema.ui.fill3
import rest.daly.cinema.ui.hair
import rest.daly.cinema.ui.ink2
import rest.daly.cinema.ui.text1
import rest.daly.cinema.ui.text2
import rest.daly.cinema.ui.text3

/** Чужих окон у зала нет: выбор фото и файлов остаётся обычному окну, а сюда его кнопки не попадают */
private object Nobody : ActivityResultRegistryOwner {
    override val activityResultRegistry = object : ActivityResultRegistry() {
        override fun <I, O> onLaunch(requestCode: Int, contract: ActivityResultContract<I, O>, input: I, options: ActivityOptionsCompat?) {}
    }
}

@Composable
internal fun HallTheme(app: AppModel, content: @Composable () -> Unit) {
    val stage = remember { Stage() }
    CompositionLocalProvider(LocalApp provides app, LocalStage provides stage, LocalActivityResultRegistryOwner provides Nobody) {
        Theme { BoxWithConstraints(Modifier.fillMaxSize()) { CompositionLocalProvider(LocalSpace provides Space(maxWidth, maxHeight)) { content(); stage.over?.invoke() } } }
    }
}

private val plate = RoundedCornerShape(28.dp)

/**
 * Пульт под экраном. Над плашкой — свободное место: туда встают кадр предпросмотра, «Пропустить» и следующая серия,
 * поэтому в сам фильм ничего не попадает.
 */
@Composable
internal fun HallBar(hall: Hall, act: (HallAct) -> Unit) = Box(Modifier.fillMaxSize().padding(4.dp)) {
    val m = hall.player
    val failed = m.phase as? PlayerModel.Phase.Failed
    if (failed != null) return@Box Box(Modifier.align(Alignment.BottomCenter).background(Color.ink2, plate)) { Failure(failed.why, Modifier.padding(12.dp), { hall.app.go { m.retry() } }, { hall.app.go { hall.app.closePlayer() } }) }
    Fading(hall.bar, Modifier.align(Alignment.BottomCenter)) { Column(
        Modifier.fillMaxWidth().background(Color.ink2, plate).border(1.dp, Color.hair, plate).padding(start = 24.dp, end = 24.dp, top = 16.dp, bottom = 12.dp),
    ) {
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            Txt(m.title, 16, Semi, Modifier.weight(1f, false), fixed = true, lines = 1)
            m.subtitle?.let { Txt(it, 15, modifier = Modifier.weight(1f, false), color = Color.text2, fixed = true, lines = 1) }
        }
        Timeline(m, hall.scrub, { hall.scrub = it; hall.show() })
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(2.dp), Alignment.CenterVertically) {
            SignButton(Ic.back10, L("Назад на\u00A010 секунд"), { act(HallAct.Back10) }, size = 26.dp, side = 56.dp)
            PlayPause(m, size = 32.dp, side = 60.dp)
            SignButton(Ic.forward10, L("Вперёд на\u00A010 секунд"), { act(HallAct.Forward10) }, size = 26.dp, side = 56.dp)
            Clock(m, hall.scrub, Modifier.weight(1f).padding(start = 10.dp), 15)
            if (m.session != null) {
                Side(hall, HallSide.Tracks, Ic.captions, L("Озвучка и\u00A0субтитры"))
                if (m.session?.episode != null) Side(hall, HallSide.Episodes, Ic.episodes, L("Серии"))
                if (hall.app.me != null) Together(m.together, hall.side == HallSide.Together) { hall.open(HallSide.Together) }
                Side(hall, HallSide.Player, if (m.sleep == PlayerModel.Sleep.Off) Ic.gear else Ic.moon, L("Настройки просмотра"))
            }
            Side(hall, HallSide.Room, R.drawable.ic_seat, L("Экран и\u00A0зал"))
            SignButton(R.drawable.ic_window, L("Вернуться в\u00A0окно"), { hall.side = null; act(HallAct.Return) }, size = 24.dp, side = 56.dp)
        }
    } }
    val above = if (hall.bar) 168.dp else 8.dp
    if (hall.scrub == null) Offers(m, Modifier.fillMaxSize(), false, hall.bar, above)
    m.notice?.let { NoticeLine(it, { m.act(it) }, Modifier.fillMaxSize()) }
    hall.volume?.let { v ->
        Row(Modifier.align(Alignment.BottomCenter).padding(bottom = above).background(Color.ink2, plate).padding(horizontal = 20.dp, vertical = 10.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) { Sign(if (v == 0) Ic.mute else Ic.speaker, 22.dp); Txt("$v\u00A0%", 16, Medium, fixed = true, digits = true) }
    }
}
@Composable
private fun Side(hall: Hall, s: HallSide, icon: Int, name: String) = SignButton(icon, name, { hall.open(s) }, size = 24.dp, side = 56.dp, fill = if (hall.side == s) Color.fill2 else Color.Transparent)

/** Поверх кадра: реплики, стикеры, чат, ожидание. Нажимать здесь нечего, кроме броска стикера */
@Composable
internal fun HallOver(hall: Hall, aspect: Double) = Box(Modifier.fillMaxSize()) {
    val m = hall.player
    val s = hall.settings
    val big = if (hall.form.shape == HallShape.flat) s.screen.words(aspect, s.words) else s.words
    if (hall.scrub == null) Subtitles(m.cues, 0.dp, big = big.toFloat())
    m.together?.let { t ->
        StickerLayer(m, t, Modifier.fillMaxSize(), aspect)
        ChatOver(m, t, Modifier.fillMaxSize().padding(24.dp))
        Box(Modifier.fillMaxSize().padding(top = 20.dp), Alignment.TopCenter) { RoomNote(t) }
    }
    if (m.showStats) StatsBox(m, Modifier.padding(20.dp))
    if (m.findingPeers) PeersWait(Modifier.fillMaxSize()) { hall.app.go { hall.app.closePlayer() } }
    else if (m.phase == PlayerModel.Phase.Loading || m.isBuffering) Box(Modifier.fillMaxSize(), Alignment.Center) { Spin(44.dp, Color.White) }
}

/** Панель справа от экрана */
@Composable
internal fun HallPanel(hall: Hall, act: (HallAct) -> Unit) {
    var last by remember { mutableStateOf(HallSide.Tracks) }
    hall.side?.let { last = it }
    val m = hall.player
    val title = when (last) { HallSide.Tracks -> L("Озвучка и\u00A0субтитры"); HallSide.Episodes -> L("Серии"); HallSide.Together -> L("Вместе"); HallSide.Player -> L("Настройки"); HallSide.Room -> L("Экран и\u00A0зал") }
    Column(Modifier.fillMaxSize().clip(plate).background(Color.ink2).border(1.dp, Color.hair, plate).padding(top = 12.dp)) {
        Row(Modifier.fillMaxWidth().padding(start = 24.dp, end = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Txt(title, 19, Semi, Modifier.weight(1f).semantics { heading() }, fixed = true, lines = 1)
            SignButton(Ic.close, L("Закрыть панель"), { hall.side = null }, size = 20.dp, side = 56.dp)
        }
        val inside = PaddingValues(start = 24.dp, end = 24.dp, bottom = 24.dp)
        when (last) {
            HallSide.Episodes -> EpisodesPanel(m, Modifier.fillMaxSize(), inside)
            HallSide.Together -> if (m.together?.room != null) RoomPanel(m, Modifier.fillMaxSize().padding(start = 24.dp, end = 16.dp, bottom = 16.dp)) else Column(Modifier.padding(inside)) { RoomPanel(m, Modifier.padding(top = 4.dp)) }
            HallSide.Player -> Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(bottom = 16.dp)) { PlayerSettings(m) }
            HallSide.Room -> Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 12.dp).padding(bottom = 16.dp)) { RoomSettings(hall, act) }
            HallSide.Tracks -> Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(inside)) { AudioChoice(m); Spacer(Modifier.height(24.dp)); SubtitleSelect(m) }
        }
    }
}

@Composable
private fun RoomSettings(hall: Hall, act: (HallAct) -> Unit) {
    var forms by remember { mutableStateOf(false) }
    val s = hall.settings
    val flat = hall.form.shape == HallShape.flat
    if (forms) return Forms(hall) { forms = false }
    Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp).padding(bottom = 6.dp), Arrangement.spacedBy(8.dp)) {
        for ((r, name) in listOf(HallRoom.mine to L("Комната"), HallRoom.hall to L("Зал"), HallRoom.dark to L("Темнота"))) Press({ hall.change { it.copy(room = r) }; hall.save() }, Modifier.weight(1f), selected = s.room == r, align = Alignment.Center) { focused ->
            Box(Modifier.fillMaxWidth().then(if (focused) Modifier else Modifier.background(if (s.room == r) Color.fill3 else Color.Transparent)).heightIn(min = 52.dp), Alignment.Center) { Txt(name, 15, Medium, color = if (focused || s.room == r) rest.daly.cinema.ui.LocalInk.current else Color.text2, lines = 1) }
        }
    }
    if (s.room == HallRoom.mine) Slide(L("Затемнение"), s.dim, 0.0, 1.0, hall::save) { v -> hall.change { it.copy(dim = v) } }
    if (flat) {
        // Размер и расстояние — по степени: у близкого экрана шаг мельче
        Slide(L("Размер"), ln(s.screen.width), ln(0.6), ln(s.screen.far * 2.4), hall::save) { v -> hall.screen { it.copy(width = exp(v)) } }
        Slide(L("Расстояние"), ln(s.screen.far), ln(1.2), ln(12.0), hall::save) { v -> hall.screen { it.copy(far = exp(v), width = it.width * exp(v) / it.far) } }
        Slide(L("Высота"), s.screen.up, -30.0, 90.0, hall::save) { v -> hall.screen { it.copy(up = v) } }
        Switch(L("Изогнутый экран"), s.screen.curved) { on -> hall.screen { it.copy(curved = on) }; hall.save() }
    }
    Line({ act(HallAct.Recenter) }) { Txt(L("Поставить перед собой"), 14, Medium, Modifier.weight(1f)); Txt(L("нажмите стик"), 13, color = Color.text3, lines = 1) }
    if (flat) Switch(L("Смотреть лёжа"), s.screen.overhead) { hall.screen { it.lying() }; hall.save() }
    Leaf(L("Формат кадра"), formName(hall.form)) { forms = true }
    Slide(L("Размер субтитров"), s.words, 0.8, 1.8, hall::save) { v -> hall.change { it.copy(words = v) } }
    if ((hall.player.audio?.channels ?: 2) <= 2) Switch(L("Звук от\u00A0экрана"), s.placed) { on -> hall.change { it.copy(placed = on) }; hall.save() }
}

private fun formName(f: HallForm) = when (f.shape) {
    HallShape.flat -> when (f.eyes) { HallEyes.one -> L("Обычный"); HallEyes.beside -> L("3D, кадры рядом"); HallEyes.above -> L("3D, друг над другом") }
    HallShape.dome -> "180°"
    HallShape.sphere -> "360°"
}
@Composable
private fun Forms(hall: Hall, back: () -> Unit) = Column(Modifier.fillMaxWidth()) {
    val f = hall.form
    Line(back, L("Назад к\u00A0настройкам")) { Sign(Ic.left, 16.dp); Txt(L("Формат кадра"), 14, Semi) }
    for (x in listOf(HallForm(), HallForm(eyes = HallEyes.beside, half = true), HallForm(eyes = HallEyes.above, half = true), HallForm(HallShape.dome, HallEyes.beside), HallForm(HallShape.sphere)))
        Choice(formName(x), null, x.shape == f.shape && (f.shape != HallShape.flat || x.eyes == f.eyes)) { hall.show(x) }
    if (f.shape == HallShape.flat && f.eyes != HallEyes.one) Switch(L("Кадры сжаты вдвое"), f.half) { hall.show(f.copy(half = it)) }
    if (f.shape != HallShape.flat) {
        Txt(L("Объём"), 13, Medium, Modifier.padding(start = 12.dp, top = 16.dp, bottom = 4.dp), color = Color.text3)
        for ((e, name) in listOf(HallEyes.one to L("Нет"), HallEyes.beside to L("Кадры рядом"), HallEyes.above to L("Друг над другом"))) Choice(name, null, f.eyes == e) { hall.show(f.copy(eyes = e)) }
    }
}

@Composable
private fun Slide(name: String, value: Double, from: Double, to: Double, done: () -> Unit, set: (Double) -> Unit) = Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 12.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
    Txt(name, 14, Medium, Modifier.weight(0.42f), lines = 1)
    Slider(value.toFloat().coerceIn(from.toFloat(), to.toFloat()), { set(it.toDouble()) }, Modifier.weight(0.58f).height(56.dp).semantics { contentDescription = name }, onValueChangeFinished = done, valueRange = from.toFloat()..to.toFloat(), colors = SliderDefaults.colors(Color.text1, Color.text1, inactiveTrackColor = Color.fill3))
}
