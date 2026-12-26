package rest.daly.cinema.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.words
import rest.daly.cinema.core.*

/** Кусок списка: что показать и где продолжение */
class Chunk<T>(val items: List<T>, val next: String? = null, val title: String? = null, val found: Found? = null)

/** Длинный список страницами. Одинаковое, пришедшее дважды, показывается один раз */
class Pager<T : Any>(private val key: (T) -> String) {
    var items by mutableStateOf<List<T>>(emptyList())
        private set
    var next by mutableStateOf<String?>(null)
        private set
    var title by mutableStateOf<String?>(null)
        private set
    var found by mutableStateOf<Found?>(null)
        private set
    var error by mutableStateOf<String?>(null)
        private set
    var loaded by mutableStateOf(false)
        private set
    /** Прежний список ещё на экране, новый загружается */
    var stale by mutableStateOf(false)
        private set
    private var token: Pair<String, Int>? = null
    private var page: (suspend (Api, String?) -> Chunk<T>)? = null
    private var busy = false
    private var run = 0

    fun id(x: T) = key(x)

    /** `revision` — тот же список, но отметки в нём могли измениться: длина и место остаются. Возврат на экран ничего не перезагружает */
    suspend fun load(app: AppModel, query: String, revision: Int, page: suspend (Api, String?) -> Chunk<T>) {
        val t = query to revision
        if (t == token) return
        run++
        this.page = page
        stale = query != token?.first
        fetch(app, t, if (stale) SCREEN else items.size)
    }
    suspend fun more(app: AppModel) { if (next != null && !busy) fetch(app, null, items.size + 12) }
    suspend fun retry(app: AppModel, query: String, revision: Int) { page?.let { token = null; load(app, query, revision, it) } }

    private suspend fun fetch(app: AppModel, reset: Pair<String, Int>?, goal: Int) {
        val api = app.api ?: return
        val page = page ?: return
        val own = run
        busy = true
        error = null
        val all = if (reset == null) items.toMutableList() else mutableListOf()
        var at = if (reset == null) next else null; var empty = 0; var name: String? = title; var count = found
        // Чужая база сдвигается между страницами: тайтл приходит дважды, а страница бывает пустой посередине
        val known = all.mapTo(HashSet(), key)
        try {
            do {
                val p = page(api, at)
                if (own != run) return
                if (at == null) count = p.found
                val fresh = p.items.filter { known.add(key(it)) }
                all += fresh
                at = p.next
                name = p.title
                empty = if (fresh.isEmpty()) empty + 1 else 0
                if (empty == 6) at = null
            } while (all.size < goal && at != null)
            items = all; next = at; title = name; found = count
            loaded = true
            if (reset != null) token = reset
        } catch (e: ApiError) {
            if (own != run) return
            if (reset != null) { items = emptyList(); next = null; token = null; loaded = false }
            error = e.words
            if (e is ApiError.Unauthorized) app.handle(e)
        } finally { if (own == run) { busy = false; stale = false } }
    }
    /** Страница бывает из пары тайтлов: набираем на экран, иначе пульту некуда идти вниз */
    private companion object { const val SCREEN = 24 }
}

/** Сетка со страницами внутри общей прокрутки экрана */
fun <T : Any> LazyListScope.grid(app: AppModel, pager: Pager<T>, columns: Columns, retry: () -> Unit, empty: @Composable () -> Unit, cell: @Composable (T, Dp) -> Unit) {
    val e = pager.error
    if (pager.items.isEmpty()) return item("grid") { if (e != null) FailView(e, retry) else if (!pager.loaded) LoadingView() else empty() }
    val edge = pager.items.getOrNull(pager.items.size - 12)?.let(pager::id)
    posters(pager.items, columns, pager::id) { x, w ->
        if (pager.id(x) == edge) LaunchedEffect(edge) { app.go { pager.more(app) } }
        val fade by animateFloatAsState(if (pager.stale) 0.4f else 1f, tween(180), label = "")
        Box(Modifier.graphicsLayer { alpha = fade }) { cell(x, w) }
    }
    if (e != null) item("grid/end") {
        Row(Modifier.padding(horizontal = Metrics.pad), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) { Txt(e, 14, modifier = Modifier.weight(1f, fill = false), color = Color.text3); GhostButton(L("Повторить"), { app.go { pager.more(app) } }, compact = true) }
    } else if (pager.next != null) item("grid/end") {
        // После короткой страницы конец всё ещё на виду: у новой страницы новый конец, и он попросит следующую
        LaunchedEffect(pager.next) { app.go { pager.more(app) } }
        Box(Modifier.fillMaxWidth().height(60.dp), Alignment.Center) { Spin(24.dp) }
    }
}
