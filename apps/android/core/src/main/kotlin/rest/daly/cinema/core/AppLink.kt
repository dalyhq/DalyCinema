package rest.daly.cinema.core

import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

/** Ссылка `dalycinema://…` на место в приложении: из DalyHub, откуда угодно. Приглашение в комнату разбирает [Invite]. Формат один на все платформы: docs/app-links.md */
sealed interface AppLink {
    data class Title(val id: String) : AppLink
    /** at — с какого места, мс; null — с того, что помнит сервер */
    data class Play(val id: String, val episode: String? = null, val at: Int? = null) : AppLink

    companion object {
        // Ссылку может прислать кто угодно, а части уходят в адреса сервера
        private val plain = Regex("[A-Za-z0-9_-]+")
        // Чужие схемы HttpUrl не разбирает, а устроена наша ссылка так же
        private fun read(link: String): HttpUrl? = link.takeIf { it.startsWith("${Invite.scheme}://", ignoreCase = true) }?.let { ("http" + it.drop(Invite.scheme.length)).toHttpUrlOrNull() }

        fun parse(link: String): AppLink? {
            val url = read(link) ?: return null
            val id = url.pathSegments.filter { it.isNotEmpty() }.singleOrNull()?.takeIf(plain::matches) ?: return null
            return when (url.host) {
                "title" -> Title(id)
                "play" -> {
                    val episode = url.queryParameter("episode")
                    if (episode != null && !plain.matches(episode)) return null
                    // Место бессмысленное — играем с того, что помнит сервер
                    Play(id, episode, url.queryParameter("t")?.toIntOrNull()?.takeIf { it in 0 until 1_000_000 }?.times(1000))
                }
                else -> null
            }
        }
        /** Ссылка названа для другого адреса. Это ещё не чужой сервер: дома к своему ходят и по домашнему адресу */
        fun elsewhere(link: String, base: HttpUrl?): Boolean {
            val server = read(link)?.queryParameter("server") ?: return false
            // Порт по умолчанию — не порт: http и https одного сервера — один и тот же сервер
            fun place(u: HttpUrl) = u.host to u.port.takeIf { it != HttpUrl.defaultPort(u.scheme) }
            return server.toHttpUrlOrNull()?.let(::place) != base?.let(::place) || base == null
        }
    }
}
