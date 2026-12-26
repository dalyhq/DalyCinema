package rest.daly.cinema.player

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredWidth
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Playback
import rest.daly.cinema.ui.*

/**
 * Полоса времени: место, запас, отметки и предпросмотр. Пальцем её ведут, пультом — стрелками: тогда касаний нет, а нажатия ловит `modifier`.
 * `scrub` — куда ведут прямо сейчас.
 */
@Composable
internal fun Timeline(model: PlayerModel, scrub: Int?, onScrub: (Int?) -> Unit, modifier: Modifier = Modifier, small: Boolean = false, touch: MutableInteractionSource? = null) {
    val duration = maxOf(1, model.durationMs)
    val shown = scrub ?: model.positionMs
    val part = { ms: Int -> (ms.toFloat() / duration).coerceIn(0f, 1f) }
    val tell by rememberUpdatedState(onScrub)
    val spot = touch ?: remember { MutableInteractionSource() }
    val focused by spot.collectIsFocusedAsState()
    val thick by animateDpAsState(if (scrub != null || focused) 6.dp else 4.dp, label = "")
    val knob by animateDpAsState(if (scrub != null || focused) 18.dp else 13.dp, label = "")
    val finger = if (Metrics.tv) Modifier else Modifier.systemGestureExclusion().pointerInput(duration) {
        awaitEachGesture {
            val at = { x: Float -> ((x / size.width).coerceIn(0f, 1f) * duration).toInt() }
            val down = awaitFirstDown()
            down.consume()
            var ms = at(down.position.x)
            tell(ms)
            var done = false
            try {
                while (true) {
                    val c = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                    ms = at(c.position.x)
                    if (!c.pressed) { done = true; break }
                    c.consume()
                    tell(ms)
                }
            } finally { if (done) model.seek(ms); tell(null) }
        }
    }
    BoxWithConstraints(
        modifier.fillMaxWidth().height(if (small) 36.dp else if (Metrics.tv) 28.dp else 44.dp).then(finger).then(if (Metrics.tv) Modifier.focusable(interactionSource = spot) else Modifier).semantics {
            contentDescription = L("Позиция")
            stateDescription = L("%@ из %@", Format.clock(shown), Format.clock(duration))
            progressBarRangeInfo = ProgressBarRangeInfo(part(shown), 0f..1f)
            setProgress { model.seek((it * duration).toInt()); true }
        },
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val h = thick.toPx(); val y = (size.height - h) / 2; val r = CornerRadius(h / 2)
            val track = Color.White.copy(alpha = 0.18f)
            drawRoundRect(track, Offset(0f, y), Size(size.width, h), r)
            drawRoundRect(track, Offset(0f, y), Size(size.width * part(model.bufferedMs), h), r)
            for (m in model.session?.markers.orEmpty()) drawRect(Color.White.copy(alpha = 0.34f), Offset(size.width * part(m.startMs) + 1.dp.toPx(), y), Size(maxOf(2.dp.toPx(), size.width * (part(m.endMs) - part(m.startMs)) - 2.dp.toPx()), h))
            drawRoundRect(Color.amber, Offset(0f, y), Size(maxOf(h, size.width * part(shown)), h), r)
            drawCircle(Color.amber, knob.toPx() / 2, Offset(size.width * part(shown), size.height / 2))
        }
        if (scrub != null) {
            val w = if (small) 128.dp else if (Metrics.tv) 200.dp else 184.dp
            Column(
                Modifier.align(Alignment.BottomStart).offset(x = (maxWidth * part(scrub) - w / 2).coerceIn(0.dp, (maxWidth - w).coerceAtLeast(0.dp)), y = if (small) (-30).dp else (-38).dp).requiredWidth(w).wrapContentHeight(Alignment.Bottom, unbounded = true),
                Arrangement.spacedBy(6.dp), Alignment.CenterHorizontally,
            ) {
                model.session?.storyboard?.let { PreviewFrame(it, scrub, w) }
                Row(Modifier.background(Color.Black, RoundedCornerShape(4.dp)).padding(horizontal = 8.dp, vertical = 3.dp), Arrangement.spacedBy(6.dp)) {
                    Txt(Format.clock(scrub), 13, Semi, fixed = true, digits = true)
                    Playback.marker(scrub, model.session?.markers.orEmpty())?.let { Txt(Format.marker(it.type), 13, color = Color.text3, fixed = true, lines = 1) }
                }
            }
        }
    }
}

/** «12:04 / 23:40» и что идёт сейчас: заставка, титры */
@Composable
internal fun Clock(model: PlayerModel, scrub: Int?, modifier: Modifier = Modifier, size: Int = 13) = Row(modifier, Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
    val ms = scrub ?: model.positionMs
    Row { Txt(Format.clock(ms), size, Medium, fixed = true, digits = true, lines = 1); Txt(" / ${Format.clock(model.durationMs)}", size, color = Color.text2, fixed = true, digits = true, lines = 1) }
    if (scrub == null) Playback.marker(ms, model.session?.markers.orEmpty())?.let { Txt(Format.marker(it.type), size, color = Color.text3, fixed = true, lines = 1) }
}
