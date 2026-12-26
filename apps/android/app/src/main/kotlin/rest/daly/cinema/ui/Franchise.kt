package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.FranchiseItem
import rest.daly.cinema.core.L
import rest.daly.cinema.core.SagaRef

/** Порядок просмотра франшизы */
@Composable
fun FranchiseShelf(items: List<FranchiseItem>, saga: SagaRef? = null) {
    val open = LocalOpen.current
    val whole = saga?.let { s -> { open(Route.Saga(s.id, s.name)) } }
    val width = Metrics.still * 0.9f
    Shelf(L("Порядок просмотра"), all = whole.takeIf { items.isNotEmpty() && !Metrics.tv }) {
        itemsIndexed(items, key = { _, f -> f.titleId }) { i, f ->
            MediaCard(
                f.backdrop, width, 16f / 9, f.title,
                listOfNotNull(f.year?.toString(), f.relation, if (f.current) L("вы здесь") else if (f.watched) L("просмотрено") else if (f.available) null else L("нет на\u00A0сервере")).joinToString(" · "),
                { if (!f.current && f.available) open(Route.Title(f.titleId)) },
            ) {
                Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.45f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.7f))))
                Txt("${i + 1}", 40, Bold, Modifier.align(Alignment.BottomStart).padding(horizontal = 12.dp), color = if (f.current) Color.amber else Color.White, fixed = true)
            }
        }
        // Заголовок пультом не нажать, а без других частей на сервере ссылка была бы над пустотой
        if (saga != null && whole != null && (Metrics.tv || items.isEmpty())) item("saga") {
            Press(whole, label = L("Вся сага: %@", saga.name), lit = Lit.Card, shape = RoundedCornerShape(Metrics.radius)) {
                Box(Modifier.size(width, width * 9 / 16).background(Color.ink3), Alignment.Center) { Txt(L("Вся сага"), 15, Semi, color = Color.text1) }
            }
        }
    }
}
