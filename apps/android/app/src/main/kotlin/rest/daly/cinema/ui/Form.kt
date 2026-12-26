package rest.daly.cinema.ui

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp

/** Тонкая черта между строками; отступ — под подпись, а не под значок */
@Composable
fun Hair(modifier: Modifier = Modifier) = Box(modifier.fillMaxWidth().height(1.dp).background(Color.hair))

/** Подпись над группой строк */
@Composable
fun FormHead(text: String) = Txt(text, 13, Medium, Modifier.padding(top = 24.dp, bottom = 4.dp).semantics { heading() }, color = Color.text3)

/** Строка настроек: значок, название, значение, стрелка. `arrow = false` — просто действие */
@Composable
fun FormRow(name: String, onClick: () -> Unit, icon: Int? = null, note: String? = null, sub: String? = null, arrow: Boolean = true, danger: Boolean = false, enabled: Boolean = true, modifier: Modifier = Modifier, trailing: (@Composable () -> Unit)? = null) = Column {
    Press(onClick, modifier.fillMaxWidth().alpha(if (enabled) 1f else 0.4f), enabled = enabled) { focused ->
        Row(Modifier.fillMaxWidth().heightIn(min = 54.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
            if (icon != null) Sign(icon, 22.dp, alpha = 0.6f)
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                Txt(name, 16, color = if (danger && !focused) Color.danger else LocalInk.current)
                if (sub != null) Txt(sub, 13, alpha = 0.6f)
            }
            if (note != null) Txt(note, 14, alpha = 0.6f, digits = true, lines = 1)
            trailing?.invoke()
            if (arrow) Sign(Ic.right, 14.dp, alpha = 0.4f)
        }
    }
    if (!Metrics.tv) Hair(Modifier.padding(start = if (icon != null) 38.dp else 0.dp))
}

/** «Имя — значение»: нажать нельзя */
@Composable
fun FormFact(name: String, value: String) = Column {
    Row(Modifier.fillMaxWidth().heightIn(min = 54.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
        Txt(name, 16, modifier = Modifier.weight(1f)); Txt(value, 15, color = Color.text2, lines = 1)
    }
    if (!Metrics.tv) Hair()
}

@Composable
fun Toggle(name: String, on: Boolean, sub: String? = null, enabled: Boolean = true, set: (Boolean) -> Unit) = Column {
    Press({ set(!on) }, Modifier.fillMaxWidth().alpha(if (enabled) 1f else 0.4f).semantics { toggleableState = ToggleableState(on) }, enabled = enabled, role = Role.Switch) {
        Row(Modifier.fillMaxWidth().heightIn(min = 54.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) { Txt(name, 16); if (sub != null) Txt(sub, 13, alpha = 0.6f) }
            Knob(on)
        }
    }
    if (!Metrics.tv) Hair()
}
@Composable
fun Knob(on: Boolean) {
    val fill by animateColorAsState(if (on) Color.amber else Color(0x33808080).takeIf { LocalInk.current == Color.Black } ?: if (on) Color.amber else Color.fill3, label = "")
    val x by animateDpAsState(if (on) 20.dp else 2.dp, label = "")
    Box(Modifier.size(46.dp, 28.dp).background(fill, CircleShape), Alignment.CenterStart) { Box(Modifier.offset(x).size(24.dp).background(Color.White, CircleShape)) }
}

/** Выбор одного из нескольких: значение справа, варианты — в меню */
@Composable
fun <V> Pick(name: String, value: V, options: List<Pair<V, String>>, sub: String? = null, enabled: Boolean = true, set: (V) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        FormRow(name, { open = true }, note = options.firstOrNull { it.first == value }?.second ?: "", sub = sub, arrow = false, enabled = enabled, trailing = { Sign(Ic.sort, 14.dp, alpha = 0.4f) })
        Box(Modifier.align(Alignment.BottomEnd)) { Menu(open, { open = false }, options.map { (v, t) -> Item(t, on = v == value) { if (v != value) set(v) } }, name) }
    }
}

@Composable
fun FieldLabel(text: String) = Txt(text, 13, Medium, color = Color.text3)

/** Поле ввода. `secret` — пароль или ключ: точками и без подсказок клавиатуры; `plain` — имя, код или адрес: исправлять за человека не надо */
@Composable
fun InputField(
    value: String, onChange: (String) -> Unit, label: String, modifier: Modifier = Modifier, hint: String = "", limit: Int = 100, lines: Int = 1, secret: Boolean = false, plain: Boolean = false, icon: Int? = null,
    keyboard: KeyboardType = KeyboardType.Text, action: ImeAction = ImeAction.Done, capital: KeyboardCapitalization = KeyboardCapitalization.Sentences, trailing: (@Composable () -> Unit)? = null, onDone: () -> Unit = {},
) {
    val tv = Metrics.tv
    var focused by remember { mutableStateOf(false) }
    // Телевизор: пульт проходит по полю, как по строке, а клавиатура открывается нажатием — иначе она перехватит дорогу дальше
    var typing by remember { mutableStateOf(false) }
    val inner = remember { FocusRequester() }
    val focus = LocalFocusManager.current
    val board = LocalSoftwareKeyboardController.current
    val style = onest(16).copy(color = Color.text1)
    val input = @Composable { m: Modifier ->
        BasicTextField(
            value, { onChange(it.take(limit)) }, m.fillMaxWidth().semantics { contentDescription = label }, textStyle = style, singleLine = lines == 1, maxLines = lines,
            cursorBrush = SolidColor(Color.amber), visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
            keyboardOptions = KeyboardOptions(if (secret || plain || keyboard != KeyboardType.Text) KeyboardCapitalization.None else capital, autoCorrectEnabled = !secret && !plain && keyboard == KeyboardType.Text, keyboardType = if (secret) KeyboardType.Password else keyboard, imeAction = if (lines > 1) ImeAction.Default else action),
            // Своё действие отменяет обычное: «далее» и «готово» зовём сами
            keyboardActions = KeyboardActions { onDone(); defaultKeyboardAction(action); if (action == ImeAction.Go || action == ImeAction.Search) board?.hide() },
        ) { field ->
            Row(
                Modifier.fillMaxWidth().background(if (focused) Color.fill2 else Color.fill1, RoundedCornerShape(10.dp)).then(if (focused && tv) Modifier.border(2.dp, Color.text1, RoundedCornerShape(10.dp)) else Modifier)
                    .heightIn(min = 50.dp).padding(horizontal = 14.dp, vertical = 10.dp),
                Arrangement.spacedBy(10.dp), Alignment.CenterVertically,
            ) {
                if (icon != null) Sign(icon, 20.dp, color = Color.text3)
                Box(Modifier.weight(1f)) { if (value.isEmpty()) Txt(hint.ifEmpty { label }, 16, color = Color.text4, lines = 1); field() }
                trailing?.invoke()
            }
        }
    }
    if (!tv) return input(modifier.onFocusChanged { focused = it.isFocused })
    LaunchedEffect(typing) { if (typing) { inner.requestFocus(); board?.show() } }
    Box(
        modifier.fillMaxWidth().onFocusChanged { focused = it.hasFocus }.onPreviewKeyEvent { e ->
            // Клавиатуру закрыли, а курсор ещё в поле
            val way = when (e.key) { Key.DirectionDown -> FocusDirection.Down; Key.DirectionUp -> FocusDirection.Up; else -> null }
            typing && way != null && (e.type != KeyEventType.KeyDown || focus.moveFocus(way))
        }.clickable(remember { MutableInteractionSource() }, null) { if (typing) board?.show() else typing = true },
    ) { input(Modifier.focusRequester(inner).focusProperties { canFocus = typing }.onFocusChanged { if (it.isFocused) typing = true else if (typing) typing = false }) }
}
