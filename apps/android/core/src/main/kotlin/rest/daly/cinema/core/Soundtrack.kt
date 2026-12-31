package rest.daly.cinema.core

import java.net.URI
import kotlinx.serialization.Serializable

/** Саундтрек тайтла, найденный в DalyWave. Контракт — apps/web/app/api/types.ts */
@Serializable data class Soundtrack(
    val id: String,
    /** Плейлист, а не альбом */
    val playlist: Boolean = false,
    val title: String,
    val artist: String? = null,
    val year: Int? = null,
    val trackCount: Int? = null,
    val appUrl: String? = null,
    val webUrl: String? = null,
) {
    /** Ответ GET /api/titles/{id}/soundtrack: без DalyHub и без найденного альбома внутри пусто */
    @Serializable data class Answer(val soundtrack: Soundtrack? = null)

    // Адреса собрал другой сервер: открываем только приложение DalyWave и обычную страницу
    val app: String? get() = link(appUrl, "dalywave")
    val web: String? get() = link(webUrl, "https", "http")
    private fun link(s: String?, vararg schemes: String): String? =
        s?.takeIf { runCatching { URI(it) }.getOrNull()?.let { u -> u.scheme?.lowercase() in schemes && !u.rawAuthority.isNullOrEmpty() } == true }

    /** Какой альбом откроется */
    val name: String get() = listOfNotNull(title, artist).joinToString(" — ")
}
