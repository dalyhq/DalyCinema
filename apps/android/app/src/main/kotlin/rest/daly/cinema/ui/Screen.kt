package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import rest.daly.cinema.core.L

/** Высота шапки вместе со строкой состояния */
@Composable
fun barTop(): Dp = if (Metrics.tv) 0.dp else WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 56.dp

/**
 * Экран: шапка со стрелкой назад и прокрутка. `under` — кадр заходит под шапку, она темнеет, когда его прокрутили.
 * `column` — строки не шире этого и посередине. На телевизоре шапки нет: название — первая строка, назад — кнопкой пульта.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Screen(
    title: String, modifier: Modifier = Modifier, actions: (@Composable RowScope.() -> Unit)? = null, lead: (@Composable RowScope.() -> Unit)? = null, column: Dp? = null, under: Boolean = false, gap: Dp = 0.dp,
    state: LazyListState = rememberLazyListState(), refresh: (suspend () -> Unit)? = null, bar: Boolean = true, content: LazyListScope.() -> Unit,
) = Box(modifier.fillMaxSize().background(Color.base)) {
    val space = LocalSpace.current
    val side = if (column != null) maxOf(Metrics.pad, (space.width - column) / 2) else 0.dp
    // Кадр сверху бывает на весь экран: название переходит в шапку, когда своё уже уехало
    val scrolled by remember(state) { derivedStateOf { state.firstVisibleItemIndex > 0 || state.firstVisibleItemScrollOffset > maxOf(240, (state.layoutInfo.visibleItemsInfo.firstOrNull()?.size ?: 0) / 2) } }
    val list: @Composable () -> Unit = {
        LazyColumn(
            Modifier.fillMaxSize(), state, PaddingValues(side, if (under) 0.dp else if (Metrics.tv) 32.dp else if (bar) barTop() + 8.dp else WindowInsets.statusBars.asPaddingValues().calculateTopPadding() + 8.dp, side, 48.dp),
            verticalArrangement = Arrangement.spacedBy(gap),
        ) {
            if (Metrics.tv && title.isNotEmpty() && !under) item("title") { Txt(title, 28, Bold, Modifier.padding(start = if (column != null) 0.dp else Metrics.pad, bottom = 16.dp).semantics { heading() }) }
            content()
        }
    }
    if (refresh != null && !Metrics.tv) {
        val scope = rememberCoroutineScope()
        var busy by remember { mutableStateOf(false) }
        PullToRefreshBox(busy, { scope.launch { busy = true; refresh(); busy = false } }) { list() }
    } else list()
    // Без шапки под часами и значками системы всё равно темно: иначе слова налезают на слова
    if (!bar && !Metrics.tv) Box(Modifier.fillMaxWidth().height(WindowInsets.statusBars.asPaddingValues().calculateTopPadding()).background(Color.Black.copy(alpha = 0.94f)))
    if (bar && !Metrics.tv) TopBar(if (under && !scrolled) "" else title, clear = under && !scrolled, lead = lead, actions = actions)
}

/** Шапка сама по себе — для экранов со своей прокруткой */
@Composable
fun TopBar(title: String, clear: Boolean = false, lead: (@Composable RowScope.() -> Unit)? = null, actions: (@Composable RowScope.() -> Unit)? = null) {
    val back = LocalBack.current
    Column(Modifier.background(if (clear) Color.Transparent else Color.Black).padding(top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding())) {
        Row(Modifier.fillMaxWidth().height(56.dp).padding(start = if (back != null && lead == null) 6.dp else Metrics.pad, end = Metrics.edge), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            if (lead != null) lead() else if (back != null) SignButton(Ic.back, L("Назад"), back, color = Color.text1)
            Txt(title, if (back == null) 22 else 18, Semi, Modifier.weight(1f).semantics { heading() }, color = Color.text1, lines = 1)
            actions?.invoke(this)
        }
    }
}

@Composable
fun LoadingView(modifier: Modifier = Modifier) = Box(modifier.fillMaxWidth().heightIn(min = 300.dp), Alignment.Center) { Spin() }

@Composable
fun MessageView(icon: Int, title: String, text: String? = null, modifier: Modifier = Modifier, action: String? = null, run: () -> Unit = {}) =
    Box(modifier.fillMaxWidth().heightIn(min = 300.dp).padding(Metrics.pad), Alignment.Center) {
        Column(Modifier.widthIn(max = 440.dp), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
            Sign(icon, 42.dp, color = Color.text3)
            Txt(title, 20, Semi, color = Color.text1, align = TextAlign.Center)
            if (text != null) Txt(text, 15, color = Color.text2, align = TextAlign.Center)
            if (action != null) GhostButton(action, run, Modifier.padding(top = 8.dp))
        }
    }

@Composable
fun FailView(error: String, retry: () -> Unit) = MessageView(Ic.noConnection, L("Не загрузилось"), error, action = L("Повторить"), run = retry)
