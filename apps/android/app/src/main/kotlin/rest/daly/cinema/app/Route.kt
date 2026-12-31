package rest.daly.cinema.app

import rest.daly.cinema.core.DiscoverItem
import rest.daly.cinema.core.OwnShelf
import rest.daly.cinema.core.Scope
import rest.daly.cinema.core.Steps
import rest.daly.cinema.core.TitleCard

enum class SettingsPart(val key: String) { Watching("Просмотр"), Sound("Озвучка и субтитры"), /** Только в шлеме */ Hall("Кинозал"), Devices("Устройства"), Account("Аккаунт") }

/** Маршрут внутри раздела */
sealed interface Route {
    /** Вид экрана без номеров и названий: для сообщения о проблеме. Имена классов в выпуске сжаты, а слова в toString — нет */
    val kind: String get() = if (this is Part) "settings-" + Steps.word(part.name) else Steps.word(toString().substringBefore('('))

    data class Title(val id: String, val card: TitleCard? = null) : Route
    /** Тайтл, которого на сервере нет; releases — сразу открыть раздачи */
    data class Missing(val item: DiscoverItem, val releases: Boolean = false) : Route
    data class Explore(val id: String, val title: String, val scope: Scope) : Route
    data class Person(val id: String, val name: String) : Route
    data class List(val title: String, val query: String) : Route
    data object Settings : Route
    data class Part(val part: SettingsPart) : Route
    data object Blocked : Route
    data object Problem : Route
    data object Studios : Route
    /** Своя полка целиком и все свои полки */
    data class Own(val shelf: OwnShelf) : Route
    data object Shelves : Route
    data class Collection(val id: String, val title: String) : Route
    data class Saga(val id: String, val name: String) : Route
    data object Requests : Route
    data object Notices : Route
    data object Friends : Route
    data class Friend(val id: String, val name: String) : Route
    /** Страница плагина; path — место внутри неё */
    data class Plugin(val id: String, val title: String, val path: String) : Route
    /** Свои аккаунты на сайтах плагинов и один из них */
    data object Plugins : Route
    data class Account(val id: String, val name: String) : Route
    /** Каталог, откуда человек ставит плагины себе */
    data object PluginCatalog : Route
    data object Computers : Route
    data object Push : Route
    data object Downloads : Route
    /** Импорт и экспорт просмотренного */
    data object Lists : Route
}
