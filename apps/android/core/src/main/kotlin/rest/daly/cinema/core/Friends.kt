package rest.daly.cinema.core

import java.time.Duration
import kotlinx.serialization.Serializable

// Друзья: контракт — apps/web/app/api/types.ts.

/** Приглашения и люди, которых на этом сервере нет */
@Serializable data class FriendBrief(val id: String, val name: String, val avatarUrl: String? = null, val since: Date)

@Serializable data class Friend(
    val id: String,
    val name: String,
    val avatarUrl: String? = null,
    /** Открыт ли ему этот сервер */
    val here: Boolean = false,
    /** Дальше — пусто, если человек это скрыл */
    val online: Boolean = false,
    val lastSeenAt: Date? = null,
    val watching: Watching? = null,
) {
    /** roomId — смотрит в комнате, куда можно войти */
    @Serializable data class Watching(val title: TitleCard, val episode: String? = null, val roomId: String? = null)

    /** Что друг делает сейчас */
    val status: String? get() = when {
        !here -> L("Кинотеатр сейчас не\u00A0открыт")
        watching != null -> "${if (watching.roomId == null) L("Смотрит") else L("Смотрит в\u00A0комнате")}: ${listOfNotNull(watching.title.title, watching.episode).joinToString(" · ")}"
        online -> L("В\u00A0сети")
        else -> lastSeenAt?.let { L("В\u00A0сети %@", Format.ago(it)) }
    }
}

/** Общий ли список с провайдером входа */
@Serializable(SharedFriends.Raw::class) enum class SharedFriends { on, login, down, off; object Raw : LenientEnum<SharedFriends>(entries, off) }

@Serializable data class FriendList(
    val shared: SharedFriends = SharedFriends.off,
    val provider: String? = null,
    /** Личная ссылка «добавить в друзья» */
    val link: String? = null,
    val friends: Lossy<Friend> = emptyList(),
    val away: Lossy<FriendBrief> = emptyList(),
    val incoming: Lossy<FriendBrief> = emptyList(),
    val outgoing: Lossy<FriendBrief> = emptyList(),
) {
    val isEmpty get() = friends.isEmpty() && away.isEmpty() && incoming.isEmpty() && outgoing.isEmpty()
    /** Сначала те, кто смотрит, потом кто в сети */
    val sorted get() = friends.sortedBy { if (it.watching != null) 0 else if (it.online) 1 else 2 }
}

@Serializable(FriendRelation.Raw::class) enum class FriendRelation { none, friend, incoming, outgoing; object Raw : LenientEnum<FriendRelation>(entries, none) }
@Serializable data class FoundPerson(val id: String, val name: String, val avatarUrl: String? = null, val relation: FriendRelation)
@Serializable data class FriendAnswer(val relation: FriendRelation)
/** open: false — человек скрыл, что смотрит */
@Serializable data class FriendPage(val friend: Friend, val open: Boolean = false, val recent: Lossy<TitleCard> = emptyList(), val loved: Lossy<TitleCard> = emptyList())

/** Кто из друзей смотрел тайтл */
@Serializable data class TitleFriend(
    val id: String,
    val name: String,
    val avatarUrl: String? = null,
    val state: State,
    val last: Last? = null,
    val liked: Int,
    /** 1…10, если друг оценил */
    val score: Int? = null,
) {
    @Serializable(State.Raw::class) enum class State { watched, watching, planned; object Raw : LenientEnum<State>(entries, watched) }
    @Serializable data class Last(val season: Int, val number: Int)

    val status get() = when (state) {
        State.watched -> L("просмотрено")
        State.watching -> last?.let { L("остановка на\u00A0S%@E%@", it.season, it.number) } ?: L("смотрит")
        State.planned -> L("в\u00A0списке")
    }
    companion object {
        /** Коротко: лица рядом уже есть */
        fun brief(list: List<TitleFriend>): String = when (list.size) {
            0 -> ""
            1 -> list[0].name
            2 -> L("%@ и\u00A0%@", list[0].name, list[1].name)
            else -> L("%@ и\u00A0ещё %@", list[0].name, list.size - 1)
        }
        /** Одна тихая строка на странице тайтла. Отложившие на потом — ещё не зрители */
        fun line(list: List<TitleFriend>): String {
            val seen = list.filter { it.state != State.planned }
            return when (seen.size) {
                0 -> L("В\u00A0списке на\u00A0потом: %@", list.take(3).joinToString(", ") { it.name })
                1 -> "${seen[0].name}: ${seen[0].status}"
                2 -> L("Среди зрителей %@ и\u00A0%@", seen[0].name, seen[1].name)
                else -> L("Среди зрителей %@, %@ и\u00A0ещё %@", seen[0].name, seen[1].name, seen.size - 2)
            }
        }
    }
}

// Чат комнаты

/** Сообщение: нигде не хранится, вошедший видит последние сто */
@Serializable data class RoomLine(val id: String, val by: String, val name: String, val avatarUrl: String? = null, val text: String, val at: Date) {
    companion object {
        /** Чем отвечают на сцену; другого сервер не передаст */
        val faces = listOf("😂", "😮", "😢", "❤️", "🔥", "👏")
        const val maxText = 500
        /** После обрыва связи разговор приходит целиком: повторы пропускаем */
        fun adding(more: List<RoomLine>, to: List<RoomLine>): List<RoomLine> {
            val known = to.mapTo(HashSet()) { it.id }
            val fresh = more.filter { it.id !in known }
            return if (fresh.isEmpty()) to else (to + fresh).sortedBy { it.id }.takeLast(200)
        }
        /** Подряд от одного человека — имя один раз */
        fun starts(list: List<RoomLine>, n: Int): Boolean = n == 0 || list[n].by != list[n - 1].by || Duration.between(list[n - 1].at, list[n].at).seconds > 300
    }
}
