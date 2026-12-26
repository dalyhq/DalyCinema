package rest.daly.cinema.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.interaction.collectIsHoveredAsState
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.currentCompositeKeyHashCode
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** Как нажимаемое выглядит под фокусом пульта или клавиатуры. Пальцем фокус не ставится */
enum class Lit {
    /** Поднимается и обводится: карточки, постеры */
    Card,
    /** Становится светлой строкой с чёрными словами: списки, меню, тихие кнопки */
    Row,
    /** Обводка без подъёма: кнопки со своей заливкой */
    Ring,
}

/** Всё, что нажимается. `label` — подпись для чтения с экрана, если внутри нет слов */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Press(
    onClick: () -> Unit, modifier: Modifier = Modifier, onLong: (() -> Unit)? = null, enabled: Boolean = true, label: String? = null, selected: Boolean? = null, lit: Lit = Lit.Row,
    shape: Shape = RoundedCornerShape(10.dp), align: Alignment = Alignment.CenterStart, onFocus: (() -> Unit)? = null, role: Role = Role.Button, content: @Composable BoxScope.(focused: Boolean) -> Unit,
) {
    val touch = remember { MutableInteractionSource() }
    val pressed by touch.collectIsPressedAsState()
    val focused by touch.collectIsFocusedAsState()
    // Луч или палец у кнопки: в шлеме это единственный знак, что целятся именно в неё
    val aimed = Metrics.quest && touch.collectIsHoveredAsState().value && enabled
    if (onFocus != null) LaunchedEffect(focused) { if (focused) onFocus() }
    val trail = LocalTrail.current
    val spot = remember { FocusRequester() }
    if (trail != null) {
        val key = currentCompositeKeyHashCode
        LaunchedEffect(focused) { if (focused) trail.stood(key, spot) else if (trail.wanted == key) runCatching { spot.requestFocus() } }
    }
    val scale by animateFloatAsState(if (lit == Lit.Card) (if (pressed) 0.98f else if (focused) 1.06f else if (aimed) 1.03f else 1f) else if (lit == Lit.Ring && focused && !pressed) 1.04f else 1f, tween(160), label = "")
    val fade by animateFloatAsState(if (pressed && lit != Lit.Card) 0.6f else 1f, tween(90), label = "")
    Box(
        modifier.graphicsLayer { scaleX = scale; scaleY = scale; alpha = fade }
            .then(if (focused && lit != Lit.Row) Modifier.border(2.dp, Color.text1, shape) else Modifier)
            .then(if (aimed && !focused && lit == Lit.Card) Modifier.border(2.dp, Color.text3, shape) else Modifier)
            .clip(shape)
            .then(if (focused && lit == Lit.Row) Modifier.background(Color.text1, shape) else Modifier)
            .then(if (aimed && !focused && lit != Lit.Card) Modifier.drawWithContent { drawContent(); drawRect(Color.fill2) } else Modifier)
            .then(if (trail != null) Modifier.focusRequester(spot) else Modifier)
            .combinedClickable(touch, null, enabled, onLongClick = onLong, onClick = onClick)
            .semantics { this.role = role; if (label != null) contentDescription = label; if (selected != null) this.selected = selected },
        align,
    ) { if (focused && lit == Lit.Row) CompositionLocalProvider(LocalInk provides Color.Black) { content(true) } else content(focused) }
}

/** Главное действие: единственная янтарная кнопка на экране */
@Composable
fun PlayButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, icon: Int? = null, note: String? = null, wide: Boolean = false, compact: Boolean = false, enabled: Boolean = true, busy: Boolean = false) =
    Face(text, onClick, modifier, icon, note, wide, compact, enabled, busy, Color.amber, Color.onAmber)

@Composable
fun GhostButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, icon: Int? = null, note: String? = null, wide: Boolean = false, compact: Boolean = false, enabled: Boolean = true, busy: Boolean = false, danger: Boolean = false) =
    Face(text, onClick, modifier, icon, note, wide, compact, enabled, busy, Color.fill2, if (danger) Color.danger else Color.text1)

@Composable
private fun Face(text: String, onClick: () -> Unit, modifier: Modifier, icon: Int?, note: String?, wide: Boolean, compact: Boolean, enabled: Boolean, busy: Boolean, fill: Color, ink: Color) = Press(
    // Занятая кнопка молчит, но не выключается: выключенная роняет фокус пульта
    { if (!busy) onClick() }, modifier.then(if (wide) Modifier.fillMaxWidth() else Modifier).alpha(if (enabled) 1f else 0.5f), enabled = enabled, lit = Lit.Ring, align = Alignment.Center,
) { focused ->
    // Под пультом тихая кнопка светлеет: одной обводки с дивана не видно
    val on = focused && fill != Color.amber
    CompositionLocalProvider(LocalInk provides if (on) Color.Black else ink) {
        Row(
            Modifier.then(if (wide) Modifier.fillMaxWidth() else Modifier).background(if (on) Color.text1 else fill).heightIn(min = if (compact) Metrics.target else if (Metrics.quest) 60.dp else 50.dp).padding(horizontal = if (compact) 16.dp else 20.dp, vertical = 6.dp),
            Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
        ) {
            if (busy) Spin(20.dp, LocalInk.current) else {
                if (icon != null) Sign(icon, 18.dp)
                Txt(text, if (compact) 14 else 16, Semi, lines = 1)
                if (note != null) Txt(note, if (compact) 14 else 16, Medium, alpha = 0.72f, lines = 1)
            }
        }
    }
}

/** Тихая кнопка-строчка рядом с текстом */
@Composable
fun TextButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, icon: Int? = null, quiet: Boolean = false, enabled: Boolean = true, danger: Boolean = false) =
    Press(onClick, modifier.alpha(if (enabled) 1f else 0.4f), enabled = enabled, align = Alignment.Center) { focused ->
        CompositionLocalProvider(LocalInk provides if (focused) Color.Black else if (danger) Color.danger else if (quiet) Color.text2 else Color.text1) {
            Row(Modifier.sizeIn(minWidth = Metrics.target, minHeight = Metrics.target).padding(horizontal = if (Metrics.tv) 14.dp else 0.dp), Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), Alignment.CenterVertically) {
                if (icon != null) Sign(icon, 18.dp)
                Txt(text, 14, Semi, lines = 1)
            }
        }
    }

/** Один значок: шапка, плеер, строки списка */
@Composable
fun SignButton(icon: Int, label: String, onClick: () -> Unit, modifier: Modifier = Modifier, size: Dp = 22.dp, side: Dp = Metrics.target, color: Color = LocalInk.current, fill: Color = Color.Transparent, enabled: Boolean = true) =
    Press(onClick, modifier.alpha(if (enabled) 1f else 0.4f), enabled = enabled, label = label, shape = CircleShape, align = Alignment.Center) { focused ->
        Box(Modifier.size(side).then(if (focused) Modifier else Modifier.background(fill, CircleShape)), Alignment.Center) { Sign(icon, size, color = if (focused) Color.Black else color) }
    }

/** Место под значком с подписью: длинному слову больше, чтобы оно не обрывалось */
fun actionShare(text: String): Float = text.length.coerceIn(6, 13).toFloat()

/** Действие в ряду под главной кнопкой: на телефоне значок с подписью, на планшете и телевизоре — один значок */
@Composable
fun RowScope.RowAction(icon: Int, text: String, on: Boolean = false, compact: Boolean, enabled: Boolean = true, onClick: () -> Unit) =
    if (compact) Press(onClick, Modifier.weight(actionShare(text)).alpha(if (enabled) 1f else 0.4f), enabled = enabled, label = text, selected = on, align = Alignment.Center) { focused ->
        Column(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(vertical = 4.dp), Arrangement.spacedBy(5.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
            Sign(icon, 24.dp, color = if (on && !focused) Color.amber else LocalInk.current)
            Txt(text, 12, Medium, alpha = 0.72f, lines = 1)
        }
    } else SignButton(icon, text, onClick, side = 50.dp, color = if (on) Color.amber else Color.text1, fill = Color.fill2, enabled = enabled)

@Composable
fun Spin(size: Dp = 32.dp, color: Color = Color.text2, modifier: Modifier = Modifier) = CircularProgressIndicator(modifier.size(size), color, strokeWidth = (size.value / 12).coerceAtLeast(2f).dp)
