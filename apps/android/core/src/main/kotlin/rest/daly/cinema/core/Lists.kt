package rest.daly.cinema.core

import kotlinx.serialization.Serializable

/** Во что сервер умеет выгружать списки */
enum class ListKind(val title: String, val file: String) {
    json("DalyCinema", "dalycinema"), mal("MyAnimeList", "myanimelist"), letterboxd("Letterboxd", "letterboxd"), imdb("IMDb", "imdb");
    val note get() = when (this) {
        json -> L("Всё без потерь: на\u00A0другой сервер или про\u00A0запас")
        mal -> L("Аниме: статусы, серии и\u00A0оценки")
        letterboxd -> L("Просмотренные фильмы и\u00A0оценки")
        imdb -> L("Просмотренные фильмы, сериалы и\u00A0оценки")
    }
}

/** Сколько тайтлов попадёт в каждый файл */
@Serializable data class ListExport(val json: Int, val mal: Int, val letterboxd: Int, val imdb: Int) {
    operator fun get(k: ListKind): Int = when (k) { ListKind.json -> json; ListKind.mal -> mal; ListKind.letterboxd -> letterboxd; ListKind.imdb -> imdb }
}

/** Импорт: сервер читает список, показывает найденное и после согласия переносит */
@Serializable data class ListImport(
    val source: String,
    val name: String,
    val state: State,
    val done: Int,
    val total: Int,
    /** Сколько из найденного у человека уже есть */
    val known: Int,
    val missing: Lossy<String> = emptyList(),
    /** Статус — сколько тайтлов; `none` — только оценка */
    val statuses: Map<String, Int> = emptyMap(),
    val result: Result? = null,
    val error: String? = null,
) {
    @Serializable(State.Raw::class) enum class State { reading, ready, running, done, failed, unknown; object Raw : LenientEnum<State>(entries, unknown) }
    @Serializable data class Result(val moved: Int, val kept: Int, val added: Int, val lost: Int? = null)
    data class Found(val name: String, val count: Int)

    val going get() = state == State.reading || state == State.running
    val same get() = total > 0 && known == total
    val share: Double get() = if (total > 0) minOf(1.0, done.toDouble() / total) else 0.0
    val from: String get() {
        val site = if (source == "anilist") "AniList" else ListKind.entries.firstOrNull { it.name == if (source == "dalycinema") "json" else source }?.title
        return listOfNotNull(site, name.ifEmpty { null }).joinToString(", ")
    }
    val found: List<Found> get() = listOf(
        "watching" to L("Смотрю"), "planned" to L("В\u00A0планах"), "completed" to L("Просмотрено"), "paused" to L("Отложено"), "dropped" to L("Брошено"), "none" to L("Только оценка"),
    ).mapNotNull { (k, n) -> statuses[k]?.takeIf { it > 0 }?.let { Found(n, it) } }
}
