package rest.daly.cinema.player

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.border
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.max
import androidx.compose.ui.unit.min
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.size.Size
import coil3.toBitmap
import kotlinx.coroutines.delay
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.Cue
import rest.daly.cinema.core.Playback
import rest.daly.cinema.core.Storyboard
import rest.daly.cinema.ui.*

/**
 * Реплики поверх кадра. Размер и место — от кадра 16:9, а не от экрана: на планшете стоя и рядом с панелью вокруг кадра много пустого места.
 * `lift` — высота видимого управления: реплики поднимаются над ним, верхние опускаются под шапку. `big` — во сколько раз крупнее обычного.
 */
@Composable
fun Subtitles(cues: List<Cue>, lift: Dp = 0.dp, modifier: Modifier = Modifier, big: Float = 1f) = BoxWithConstraints(modifier.fillMaxSize().clearAndSetSemantics {}) {
    val h = min(maxHeight, maxWidth * 9 / 16)
    val edge = (maxHeight - h) / 2 + h * 0.07f
    val size = (h * 0.05f).coerceIn(if (maxWidth < 280.dp) 8.dp else 13.dp, 64.dp) * big
    val low by animateDpAsState(max(lift, edge), tween(240), label = "")
    val high by animateDpAsState(if (lift > 0.dp) max(72.dp, edge) else edge, tween(240), label = "")
    val wide = Modifier.fillMaxWidth(0.86f)
    Column(wide.align(Alignment.TopCenter).padding(top = high), Arrangement.spacedBy(4.dp), Alignment.CenterHorizontally) { for (c in cues) if (c.top) Line(c, size * 0.82f) }
    Column(wide.align(Alignment.BottomCenter).padding(bottom = low), Arrangement.spacedBy(4.dp), Alignment.CenterHorizontally) { for (c in cues) if (!c.top) Line(c, size) }
}

@Composable
private fun Line(c: Cue, size: Dp) {
    val text = remember(c) { buildAnnotatedString { for (r in c.runs) withStyle(SpanStyle(fontStyle = if (r.italic) FontStyle.Italic else null, fontWeight = if (r.bold) Bold else null)) { append(r.text) } } }
    val d = LocalDensity.current
    // Размер от кадра, а не от системного текста: иначе реплика закрыла бы кадр
    val s = onest(16, Semi, 1.25f).copy(fontSize = with(d) { size.toSp() }, textAlign = TextAlign.Center)
    val px = with(d) { size.toPx() }
    Box {
        BasicText(text, style = s.copy(color = Color.Black.copy(alpha = 0.9f), drawStyle = Stroke(px * 0.14f, join = StrokeJoin.Round), shadow = Shadow(Color.Black.copy(alpha = 0.7f), Offset(0f, px * 0.04f), px * 0.25f)))
        BasicText(text, style = s.copy(color = Color.White))
    }
}

/** Кадр из спрайта над полосой времени */
@Composable
fun PreviewFrame(board: Storyboard, ms: Int, width: Dp, modifier: Modifier = Modifier) {
    val app = LocalApp.current
    val context = LocalContext.current
    val sheets = remember(board.url) { mutableStateMapOf<Int, ImageBitmap>() }
    val tile = Playback.tile(board, ms)
    // Пока раздача качается, каждый кадр — свой лист. Нужный в пути — виден сосед, но приглушённо
    val single = board.columns * board.rows == 1
    val near = if (single && tile != null) (1..3).flatMap { listOf(tile.sheet - it, tile.sheet + it) }.firstOrNull { it in sheets } else null
    val own = tile?.let { sheets[it.sheet] }
    LaunchedEffect(tile?.sheet) {
        val n = tile?.sheet ?: return@LaunchedEffect
        if (n in sheets) return@LaunchedEffect
        // Полосу ведут быстро: спрашиваем только там, где задержались
        if (single) delay(60)
        val url = board.url.replace("{n}", n.toString()).let { if (it.startsWith("file:")) it else app.api?.resolve(it)?.toString() } ?: return@LaunchedEffect
        // Листу нужен свой размер: из него вырезается кадр
        val r = SingletonImageLoader.get(context).execute(ImageRequest.Builder(context).data(url).size(Size.ORIGINAL).allowHardware(false).build())
        if (r is SuccessResult) sheets[n] = r.image.toBitmap().asImageBitmap()
    }
    val shape = RoundedCornerShape(6.dp)
    // Показать нечего — остаётся только время: пустая рамка поверх видео хуже
    Canvas(modifier.alpha(if (own != null || near != null) 1f else 0f).size(width, width * board.height / board.width.coerceAtLeast(1)).clip(shape).background(Color.ink2).border(1.5.dp, Color.White.copy(alpha = 0.7f), shape)) {
        val to = IntSize(size.width.toInt(), size.height.toInt())
        // Сервер мог прислать лист крупнее или мельче обещанного: меряем по самой картинке
        if (own != null) (own.width / board.columns).let { w -> (own.height / board.rows).let { h -> drawImage(own, IntOffset(tile.column * w, tile.row * h), IntSize(w, h), dstSize = to, filterQuality = FilterQuality.Medium) } }
        else if (near != null) sheets[near]?.let { drawImage(it, dstSize = to, alpha = 0.55f) }
    }
}
