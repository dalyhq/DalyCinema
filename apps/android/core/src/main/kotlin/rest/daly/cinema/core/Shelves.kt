package rest.daly.cinema.core

/** Полка главной или раздела: библиотеки, витрины, ряд студий или своя — сохранённый отбор */
sealed interface HomeRow {
    data class Mine(val shelf: Shelf) : HomeRow
    data class Wide(val shelf: ExploreShelf) : HomeRow
    data class Brands(val brands: List<Brand>) : HomeRow
    data class Sagas(val sagas: List<Saga>) : HomeRow
    data class Own(val row: OwnRow) : HomeRow

    val id: String get() = when (this) {
        is Mine -> "mine/${shelf.id}"
        is Wide -> "explore/${shelf.id}"
        is Brands -> "brands"
        is Sagas -> "sagas"
        is Own -> "own/${row.shelf.id}"
    }

    companion object {
        /**
         * «Продолжить», что смотрят, студии, «Для вас», свои полки, а дальше полки витрины вперемежку с библиотечными.
         * Порядок тот же, что в apps/web/app/utils/shelves.ts.
         */
        fun mix(explore: Explore?, home: Home?, own: List<OwnRow>? = null): List<HomeRow> {
            val wide = ArrayDeque(explore?.shelves.orEmpty().filter { it.items.isNotEmpty() })
            val mine = home?.shelves.orEmpty().filter { !it.isEmpty }
            // «Для вас» и «Похоже на…» есть и там и там: про всё кино интереснее
            val left = mine.filter { s -> !s.isContinue && explore?.shelves.orEmpty().none { it.id == s.id || it.title == s.title } }
            val rest = ArrayDeque(if (wide.isEmpty()) left else left.filter { it.id == "list" } + left.filter { it.id != "list" })
            return buildList {
                mine.filter { it.isContinue }.mapTo(this) { Mine(it) }
                wide.removeFirstOrNull()?.let { add(Wide(it)) }
                explore?.brands?.ifEmpty { null }?.let { add(Brands(it)) }
                explore?.sagas?.ifEmpty { null }?.let { add(Sagas(it)) }
                // Сезон короткий: пока он идёт, полка на виду
                for (id in listOf("for-you", "season")) if (wide.firstOrNull()?.id == id) add(Wide(wide.removeFirst()))
                own.orEmpty().filter { !it.isEmpty }.mapTo(this) { Own(it) }
                while (rest.isNotEmpty() || wide.isNotEmpty()) {
                    rest.removeFirstOrNull()?.let { add(Mine(it)) }
                    wide.removeFirstOrNull()?.let { add(Wide(it)) }
                }
            }
        }
    }
}

/** Кадр витрины: обычно из всего кино, без него — из библиотеки */
sealed interface Slide {
    val id: String
    val card: TitleCard
    data class Mine(val spot: Spotlight) : Slide { override val id get() = spot.id; override val card get() = spot.card }
    data class Wide(val item: DiscoverItem) : Slide { override val id get() = item.key; override val card get() = TitleCard(item) }

    companion object {
        fun all(explore: Explore?, home: Home?): List<Slide> = explore?.spotlight?.ifEmpty { null }?.map { Wide(it) } ?: home?.spotlight.orEmpty().map { Mine(it) }
    }
}
