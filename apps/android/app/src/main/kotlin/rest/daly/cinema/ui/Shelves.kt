package rest.daly.cinema.ui

import android.graphics.Bitmap
import android.graphics.Color as AColor
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.focusRestorer
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.core.graphics.createBitmap
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import coil3.request.crossfade
import coil3.request.transformations
import coil3.size.Size
import coil3.transform.Transformation
import kotlin.math.abs
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.*

/** Полки главной и разделов. Первая полка тайтлов — кадрами, остальные — постерами: ряды не сливаются в одинаковую стену */
fun LazyListScope.rows(rows: List<HomeRow>, scope: Scope, gap: Dp, onFocus: BackdropFocus? = null) {
    val still = rows.firstOrNull { it is HomeRow.Wide || it is HomeRow.Own || it is HomeRow.Mine && !it.shelf.isContinue }?.id
    val all = rows.distinctBy { it.id }
    items(all.size, { all[it].id }, { "row" }) { Box(Modifier.padding(bottom = gap)) { RowOf(all[it], scope, all[it].id == still, onFocus) } }
}

@Composable
private fun RowOf(row: HomeRow, scope: Scope, still: Boolean, onFocus: BackdropFocus?) {
    val open = LocalOpen.current
    val width = if (still) Metrics.still else Metrics.poster
    val titles: LazyListScope.(List<TitleCard>) -> Unit = { l -> cards(l, { it.id }) { PosterCard(it, width, still, onFocus = onFocus) } }
    when (row) {
        is HomeRow.Mine -> row.shelf.let { s ->
            Shelf(s.title, s.reason, s.query?.let { q -> { open(Route.List(s.title, q)) } }, still || s.isContinue) {
                when (val i = s.items) { is Shelf.Items.Resume -> cards(i.items, { it.id }) { ContinueCard(it, onFocus = onFocus) }; is Shelf.Items.Titles -> titles(i.items) }
            }
        }
        is HomeRow.Wide -> row.shelf.let { s ->
            if (s.switches != null) ChoiceShelf(s, scope, onFocus)
            else Shelf(s.title, s.reason, if (s.more) ({ open(Route.Explore(s.id, s.title, scope)) }) else null, still) { cards(s.items, { it.key }) { DiscoverCard(it, width, still, telling = s.id == "anime-season", onFocus = onFocus) } }
        }
        is HomeRow.Own -> row.row.let { o ->
            Shelf(o.shelf.title, null, { open(Route.Own(o.shelf)) }, still, extra = if (Metrics.tv) null else ({ OwnShelfMenu(o.shelf) })) {
                when (val i = o.items) { is OwnRow.Items.Titles -> titles(i.items); is OwnRow.Items.Wide -> cards(i.items, { it.key }) { DiscoverCard(it, width, still, onFocus = onFocus) } }
            }
        }
        is HomeRow.Brands -> Shelf(L("Студии")) { cards(row.brands, { it.id }) { BrandCard(it, scope, onFocus) } }
        is HomeRow.Sagas -> Shelf(L("Саги")) { cards(row.sagas, { it.id }) { SagaCard(it, onFocus) } }
    }
}

// Полка с переключателем

private class ChoiceModel(id: String) {
    var now by mutableStateOf(id)
    /** Прежнее остаётся на месте, пока едет новое */
    var shown by mutableStateOf(id)
    val got = mutableStateMapOf<String, List<DiscoverItem>>()
}

/** Одна полка вместо нескольких похожих: остальные виды берём, когда на них переключились */
@Composable
private fun ChoiceShelf(shelf: ExploreShelf, scope: Scope, onFocus: BackdropFocus?) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val m = keep("$scope/${shelf.id}") { ChoiceModel(shelf.id) }
    val choices = shelf.switches.orEmpty()
    val own = shelf.choices == null
    // У полки по настроению название своё, а «до полутора часов» и «на весь вечер» общего имени не имеют
    val title = if (own) shelf.title else choices.firstOrNull { it.id == m.shown }?.title ?: shelf.title
    val all = if (shelf.more) ({ open(Route.Explore(m.shown, title, scope)) }) else null
    fun pick(id: String) {
        m.now = id
        if (id == shelf.id || id in m.got) { m.shown = id; return }
        app.go {
            try {
                app.api?.get<ExplorePage>("/api/explore/$id", "section" to scope.name)?.let { m.got[id] = it.items }
                if (m.now == id) m.shown = id
            } catch (e: ApiError) { app.handle(e); if (m.now == id) m.now = m.shown }
        }
    }
    Column(verticalArrangement = Arrangement.spacedBy(if (Metrics.tv) 8.dp else 4.dp)) {
        ShelfHeader(if (own) shelf.title else L("По\u00A0времени"), if (own) shelf.reason else null, all)
        val row = rememberLazyListState()
        LaunchedEffect(m.now) { choices.indexOfFirst { it.id == m.now }.takeIf { it > 0 }?.let { i -> if (row.layoutInfo.visibleItemsInfo.none { it.index == i && it.offset >= 0 && it.offset + it.size <= row.layoutInfo.viewportEndOffset }) row.animateScrollToItem(i - 1) } }
        LazyRow(Modifier.fillMaxWidth().focusRestorer().focusGroup(), row, PaddingValues(horizontal = Metrics.pad), horizontalArrangement = Arrangement.spacedBy(if (Metrics.tv) 10.dp else 4.dp)) {
            cards(choices, { it.id }) { Chip(it.title, { pick(it.id) }, on = it.id == m.now, fill = Color.Transparent) }
        }
        key(m.shown) { ShelfRow { cards(m.got[m.shown] ?: shelf.items, { it.key }) { DiscoverCard(it, onFocus = onFocus) }; if (Metrics.tv && all != null) item("all") { AllCard(title, onClick = all) } } }
    }
}

// Студии

@Composable
fun BrandCard(brand: Brand, scope: Scope, onFocus: BackdropFocus? = null) {
    val open = LocalOpen.current
    val size = if (Metrics.tv) DpSize(150.dp, 75.dp) else if (LocalSpace.current.compact) DpSize(124.dp, 68.dp) else DpSize(176.dp, 88.dp)
    Press({ open(Route.Explore(brand.id, brand.name, scope)) }, label = brand.name, lit = Lit.Card, shape = RoundedCornerShape(Metrics.radius), onFocus = onFocus?.let { { it(null) } }) {
        Box(Modifier.size(size).background(Color.ink2).padding(horizontal = size.width * 0.15f, vertical = size.height * 0.24f), Alignment.Center) {
            val api = LocalApp.current.api
            val url = remember(brand.logoUrl, api?.base) { api?.image(brand.logoUrl, 320) }
            var failed by remember(url) { mutableStateOf(url == null) }
            if (failed) Txt(brand.name, 14, Semi, color = Color.text1, lines = 2, align = TextAlign.Center, fixed = true)
            else AsyncImage(ImageRequest.Builder(LocalContext.current).data(url).transformations(Lightened).crossfade(240).build(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit, onError = { failed = true })
        }
    }
}

/**
 * Логотип одним светлым тоном: приходят и чёрные, и цветные, и белые. Самое тёмное в нём становится белым, остальное тем серее, чем сильнее отличается.
 * Закрасить всё одним цветом нельзя: эмблема с буквами внутри стала бы сплошным пятном. У непрозрачной картинки фон убирается.
 */
private object Lightened : Transformation() {
    override val cacheKey = "lightened"
    override suspend fun transform(input: Bitmap, size: Size): Bitmap {
        val w = input.width; val h = input.height
        val p = IntArray(w * h).also { input.getPixels(it, 0, w, 0, 0, w, h) }
        /** Яркость без учёта прозрачности, 0…1 */
        fun light(c: Int) = (0.3f * AColor.red(c) + 0.59f * AColor.green(c) + 0.11f * AColor.blue(c)) / 255
        var dark = 1f; var top = 0f; var solid = 0
        for (c in p) if (AColor.alpha(c) > 200) { val l = light(c); solid++; dark = minOf(dark, l); top = maxOf(top, l) }
        val plate = if (solid > p.size * 9 / 10) light(p[0]) else null
        val range = maxOf(0.5f, top - dark)
        for (i in p.indices) {
            val a = AColor.alpha(p[i])
            if (a == 0) continue
            val l = light(p[i])
            p[i] = if (plate != null) AColor.argb((a * minOf(1f, abs(l - plate) / range)).toInt(), 255, 255, 255)
            else (255 * (1 - 0.55f * ((l - dark) / range).coerceIn(0f, 1f))).toInt().let { AColor.argb(a, it, it, it) }
        }
        return createBitmap(w, h).also { it.setPixels(p, 0, w, 0, 0, w, h) }
    }
}
