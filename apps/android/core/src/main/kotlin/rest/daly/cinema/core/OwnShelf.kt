package rest.daly.cinema.core

import kotlinx.serialization.Serializable

/** Своя полка: сохранённый отбор. Наполняется при каждом показе, поэтому новое подходящее появляется само */
@Serializable data class OwnShelf(
    val id: String,
    val title: String,
    val section: Scope,
    val source: CatalogFilter.Source,
    val query: String,
    /** Показывать и на главной */
    val home: Boolean = false,
) {
    val filter get() = CatalogFilter(source, query)
}

@Serializable(OwnRow.Raw::class) data class OwnRow(val shelf: OwnShelf, val items: Items, val more: Boolean = false) {
    sealed interface Items {
        data class Titles(val items: List<TitleCard>) : Items
        data class Wide(val items: List<DiscoverItem>) : Items
    }
    val isEmpty get() = when (items) { is Items.Titles -> items.items.isEmpty(); is Items.Wide -> items.items.isEmpty() }

    object Raw : Reader<OwnRow>("OwnRow", { o ->
        val shelf = o.must<OwnShelf>("shelf")
        OwnRow(shelf, if (shelf.source == CatalogFilter.Source.server) Items.Titles(o.rows("items")) else Items.Wide(o.rows("items")), o.maybe("more") ?: false)
    })
    companion object {
        /** Без своих полок страница остаётся целой: ни старый сервер, ни сбой её не держат */
        suspend fun fetch(api: Api, on: String): List<OwnRow> =
            try { api.get("/api/shelves/rows", "on" to on) } catch (e: ApiError.Unauthorized) { throw e } catch (_: ApiError) { emptyList() }
    }
}
