package rest.daly.cinema.ui

import android.provider.Settings
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import coil3.SingletonImageLoader
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.size.Size
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.*

/** Сколько места на кадре отдано названию-картинке: как на сайте */
fun logoSpace(s: Space): DpSize = if (s.compact) DpSize(s.width * 0.68f, 96.dp) else if (s.low || Metrics.tv) DpSize(320.dp, 84.dp) else DpSize(480.dp, 150.dp)

/** Кадр во всю ширину, уходящий в темноту; содержимое — внизу. Не помещается — растёт кадр, а под шапку текст не заезжает */
@Composable
fun Hero(card: TitleCard, height: Dp, inner: Dp = 640.dp, gap: Dp = 12.dp, content: @Composable ColumnScope.() -> Unit) = Box(Modifier.fillMaxWidth().heightIn(min = height), Alignment.BottomStart) {
    val space = LocalSpace.current
    Box(Modifier.matchParentSize()) {
        // Кадр обрезан с боков, а размер ему нужен по высоте
        Picture(card.backdrop ?: card.poster, maxOf(space.width, height * 16 / 9), Modifier.fillMaxSize(), symbol = false, fill = Color.Black)
        Scrim(side = !space.compact)
        // Строка состояния и кнопки шапки читаются и на светлом кадре
        Box(Modifier.fillMaxWidth().height(140.dp).background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.55f), Color.Transparent))))
    }
    Column(Modifier.padding(start = Metrics.pad, end = Metrics.pad, top = barTop() + 8.dp, bottom = 12.dp).widthIn(max = inner), Arrangement.spacedBy(gap), content = content)
}

/** Витрина: листается пальцем, точками и сама, пока её не тронули и на неё смотрят */
@Composable
fun Billboard(slides: List<Slide>, height: Dp, seen: Boolean) {
    val app = LocalApp.current
    val space = LocalSpace.current
    val scope = rememberCoroutineScope()
    val pager = rememberPagerState { slides.size }
    var picked by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(pager) { pager.interactionSource.interactions.collect { if (it is DragInteraction.Start) picked = true } }
    fun go(n: Int) { scope.launch { pager.animateScrollToPage((n + slides.size) % slides.size, animationSpec = tween(500)) } }
    val rolling = slides.size > 1 && !picked && seen && !app.playerVisible && !stillMotion()
    LaunchedEffect(pager.settledPage, rolling) { if (rolling) { delay(9000); go(pager.settledPage + 1) } }
    Box {
        HorizontalPager(pager, beyondViewportPageCount = 1, key = { slides[it].id }, verticalAlignment = Alignment.Bottom) { n ->
            val s = slides[n]
            Hero(s.card, height) {
                SlideText(s, if (space.compact || space.low) 38 else 60, logoSpace(space))
                SlideActions(s, Modifier.padding(top = 8.dp, bottom = if (space.compact && slides.size > 1) 24.dp else 0.dp))
            }
        }
        val now = pager.currentPage.coerceIn(slides.indices)
        if (slides.size > 1) if (space.compact) SlideDots(slides.size, now, Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp))
        else Row(Modifier.align(Alignment.BottomEnd).padding(end = Metrics.pad, bottom = 13.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
            SignButton(Ic.left, L("Предыдущий кадр"), { picked = true; go(now - 1) }, size = 18.dp, side = 48.dp, color = Color.text2)
            SlideDots(slides.size, now)
            SignButton(Ic.right, L("Следующий кадр"), { picked = true; go(now + 1) }, size = 18.dp, side = 48.dp, color = Color.text2)
        }
    }
}

/** Человек выключил анимации: само ничего не листается */
@Composable
fun stillMotion(): Boolean { val c = LocalContext.current; return remember { Settings.Global.getFloat(c.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f } }

@Composable
fun SlideText(slide: Slide, size: Int, logo: DpSize) {
    val c = slide.card
    TitleHeading(c, size, logo)
    val reason = c.reason; val about = c.overview
    if (reason != null) Txt(reason, 16, lines = 2) else if (slide is Slide.Wide && about != null) Txt(about, 15, color = Color.text2, lines = 2, line = 1.45f)
    MetaLine(c)
    if (slide is Slide.Mine && slide.spot.target.state == PlayState.resume) Row(Modifier, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        ProgressLine(slide.spot.target.progress, Modifier.width(120.dp))
        Txt(Format.left(slide.spot.target.leftMs), 13, color = Color.text2)
    }
}

/** Кнопки кадра: одно главное действие, остальные тихие. На телефоне главная во всю ширину, рядом только значки */
@Composable
fun SlideActions(slide: Slide, modifier: Modifier = Modifier, more: @Composable RowScope.() -> Unit = {}) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val compact = LocalSpace.current.compact
    var busy by remember { mutableStateOf(false) }
    val listed = when (slide) { is Slide.Mine -> app.inList(slide.card); is Slide.Wide -> app.inList(slide.item) }
    val info = { when (slide) { is Slide.Mine -> open(Route.Title(slide.card.id, slide.card)); is Slide.Wide -> open(slide.item) } }
    val main: Triple<String, Int, () -> Unit>? = when (slide) {
        is Slide.Mine -> Triple(Format.play(slide.spot.target), Ic.play) { app.play(slide.spot.target) }
        is Slide.Wide -> {
            val id = slide.item.titleId
            if (slide.item.available && id != null) Triple(L("Смотреть"), Ic.play) { app.play(PlaybackRequest(titleId = id)) }
            else if (app.me?.canFind == true) Triple(L("Найти раздачу"), Ic.search) { open(slide.item, releases = true) } else null
        }
    }
    val (text, icon, run) = main ?: Triple(L("Подробнее"), Ic.info, info)
    Row(modifier, Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        PlayButton(text, run, if (compact) Modifier.weight(1f) else Modifier, icon, wide = compact)
        if (main != null) if (compact) SignButton(Ic.info, L("Подробнее"), info, side = 50.dp, fill = Color.fill2) else GhostButton(L("Подробнее"), info, icon = Ic.info)
        Box(contentAlignment = Alignment.Center) {
            // Тайтл из витрины сначала заводится, это несколько секунд
            SignButton(if (listed) Ic.check else Ic.plus, if (listed) L("В списке") else L("В список"), {
                if (!busy) { busy = true; app.go { when (slide) { is Slide.Mine -> app.setInList(slide.card.id, !listed); is Slide.Wide -> app.toggleList(slide.item) }; busy = false } }
            }, side = 50.dp, fill = Color.fill2, color = if (busy) Color.Transparent else Color.text1)
            if (busy) Spin(20.dp)
        }
        more()
    }
}

@Composable
fun SlideDots(count: Int, now: Int, modifier: Modifier = Modifier) = Row(modifier.clearAndSetSemantics {}, Arrangement.spacedBy(7.dp), Alignment.CenterVertically) {
    for (i in 0..<count) {
        val w by animateDpAsState(if (i == now) 16.dp else 6.dp, label = "")
        Box(Modifier.size(w, 6.dp).background(Color.White.copy(alpha = if (i == now) 0.9f else 0.3f), CircleShape))
    }
}

/**
 * Телевизор: кадр во весь экран позади содержимого, меняется вслед за фокусом. Прежний держится, пока не готов следующий: смена без чёрной вспышки.
 * Заходит и под полосу меню слева.
 */
@Composable
fun Backdrop(path: String?, dim: Float = 0f, rail: Dp = 56.dp) {
    val api = LocalApp.current.api
    val context = LocalContext.current
    val url = remember(path, api?.base) { api?.image(path, 1920) }
    var shown by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(url) {
        if (url == null || SingletonImageLoader.get(context).execute(ImageRequest.Builder(context).data(url).size(Size.ORIGINAL).build()) is SuccessResult) shown = url
    }
    val shade by animateFloatAsState(dim, tween(300), label = "")
    Box(Modifier.layout { m, c ->
        val add = rail.roundToPx()
        val p = m.measure(Constraints.fixed(c.maxWidth + add, c.maxHeight))
        layout(c.maxWidth, c.maxHeight) { p.place(-add, 0) }
    }.background(Color.Black)) {
        Crossfade(shown, Modifier.fillMaxSize(), tween(450), label = "") { u ->
            if (u != null) AsyncImage(ImageRequest.Builder(context).data(u).size(Size.ORIGINAL).build(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        }
        Scrim(side = true)
        Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = shade)))
    }
}
