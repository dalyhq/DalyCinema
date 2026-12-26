package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import rest.daly.cinema.core.*

/** Перестановка строк длинного списка за ручку. `movable` — ключи строк, которые переставляют; место меняется сразу, `done` — палец отпустили */
class Reorder(private val list: LazyListState, private val scope: CoroutineScope, private val movable: (Any) -> Boolean, private val move: (from: Any, to: Any) -> Unit, private val done: () -> Unit) {
    var held by mutableStateOf<Any?>(null)
        private set
    var shift by mutableFloatStateOf(0f)
        private set
    private var roll: Job? = null

    fun take(key: Any) { held = key; shift = 0f }
    fun drag(by: Float) {
        shift += by
        settle()
        // У края список едет сам
        val me = item() ?: return
        val info = list.layoutInfo
        val top = me.offset + shift; val low = top + me.size
        val speed = if (top < info.viewportStartOffset + info.beforeContentPadding) -14f else if (low > info.viewportEndOffset - 40) 14f else 0f
        if (speed == 0f) { roll?.cancel(); roll = null } else if (roll?.isActive != true) roll = scope.launch {
            while (true) { val went = list.scrollBy(speed); if (went == 0f) break; shift += went; settle(); delay(16) }
        }
    }
    fun drop() { roll?.cancel(); roll = null; if (held != null) done(); held = null; shift = 0f }

    private fun item() = list.layoutInfo.visibleItemsInfo.firstOrNull { it.key == held }
    private fun settle() {
        val me = item() ?: return
        val mid = me.offset + shift + me.size / 2
        val over = list.layoutInfo.visibleItemsInfo.firstOrNull { it.key != me.key && movable(it.key) && mid > it.offset && mid < it.offset + it.size } ?: return
        // Список держится за первую видимую строку: переставили её — он уехал бы следом
        if (minOf(me.index, over.index) <= list.firstVisibleItemIndex) list.requestScrollToItem(list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset)
        move(me.key, over.key)
        shift += me.offset - (if (over.index > me.index) over.offset + over.size - me.size else over.offset)
    }
}

/** Строка, которую держат, — поверх остальных */
fun LazyItemScope.carried(r: Reorder, key: Any): Modifier = if (r.held == key) Modifier.zIndex(1f).graphicsLayer { translationY = r.shift }.background(Color.ink3, RoundedCornerShape(10.dp)) else Modifier.animateItem()

@Composable
fun Handle(r: Reorder, key: Any) = Box(
    Modifier.size(48.dp).clearAndSetSemantics {}.pointerInput(key) { detectDragGestures({ r.take(key) }, r::drop, r::drop) { c, by -> c.consume(); r.drag(by.y) } }, Alignment.Center,
) { Sign(Ic.lines, 20.dp, color = Color.text4) }

/** То же без пальца: чтению с экрана — действия, пульту — меню */
fun <T> List<T>.moved(from: Int, to: Int): List<T> = if (from !in indices || to !in indices) this else toMutableList().apply { add(to, removeAt(from)) }
