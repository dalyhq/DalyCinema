package rest.daly.cinema.core

import kotlinx.serialization.Serializable

/** Озвучка студии, которую человек любит или выбрал для самого тайтла. here — уже на сервере; иначе только в раздачах */
@Serializable data class DubMark(val studio: String, val here: Boolean = false) {
    val label get() = if (here) L("есть озвучка %@", studio) else L("озвучка %@ есть в раздачах", studio)
    /** Без раздач остаётся только то, что на сервере: на карточках — `card.dub?.shown(me.features)` */
    fun shown(features: Features?): DubMark? = takeIf { here || features?.downloads != false }
}

/** До какой серии дошла студия */
@Serializable data class DubReach(
    val studioId: String,
    val studio: String,
    val here: Place? = null,
    /** Только если в раздачах озвучено дальше, чем на сервере */
    val release: Place? = null,
    /** Озвучено всё, что вышло */
    val all: Boolean = false,
) {
    /** У фильма номеров нет */
    @Serializable data class Place(val season: Int? = null, val episode: Int? = null) {
        val text get() = L("%@-й серии", episode ?: 0) + if ((season ?: 1) > 1) L(" %@-го сезона", season) else ""
    }
    val id get() = studioId
    /** Без того, что нашлось только в раздачах */
    val onServer: DubReach? get() = if (here == null) null else if (release == null) this else copy(release = null, all = false)

    val text: String? get() {
        val p = here ?: release ?: return null
        return when {
            p.episode == null -> if (here != null) L("озвучка есть") else L("озвучка есть в\u00A0раздачах")
            here != null && release != null -> L("озвучено до %@, в\u00A0раздачах\u00A0— до %@", here.text, release.text)
            all -> if (here != null) L("озвучено всё, что вышло") else L("в\u00A0раздачах озвучено всё, что вышло")
            else -> if (here != null) L("озвучено до %@", p.text) else L("в\u00A0раздачах озвучено до %@", p.text)
        }
    }
}

@Serializable data class Studio(val id: String, val name: String)
/** Любимые студии и та, в чьей озвучке человек и так смотрит */
@Serializable data class MyDubs(val studios: Lossy<Studio> = emptyList(), val suggest: Studio? = null)
