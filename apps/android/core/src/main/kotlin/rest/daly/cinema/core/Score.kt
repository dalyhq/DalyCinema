package rest.daly.cinema.core

import kotlin.math.roundToInt
import kotlinx.serialization.Serializable

/** Оценка службы: TMDB, IMDb, плагин */
@Serializable data class ScoreFrom(val source: String, val name: String, val value: Double, val max: Double)
/** Ответ на «Статус» и «Оценку». Прежний сервер `liked` не присылает */
@Serializable data class Marks(val myStatus: WatchStatus? = null, val myScore: Int? = null, val inList: Boolean = false, val liked: Int? = null)

/** Своя оценка 1…10. С «нравится» это одно мнение: от восьми — нравится, до четырёх — нет */
object Score {
    val all = 1..10
    private val words get() = listOf(L("ужасно"), L("очень плохо"), L("плохо"), L("слабо"), L("средне"), L("неплохо"), L("хорошо"), L("очень хорошо"), L("отлично"), L("шедевр"))
    fun word(n: Int): String = words[n.coerceIn(all) - 1]
    fun liked(n: Int?): Int = if (n == null) 0 else if (n >= 8) 1 else if (n <= 4) -1 else 0
    fun text(r: ScoreFrom): String = if (r.max == 100.0) "${r.value.roundToInt()}${Format.nb}%" else Format.rating(r.value)

    data class Average(val value: Double, val name: String?)
    /** Имя есть, когда оценил один. Средняя среди друзей, которые показывают, что смотрят: остальных сервер не присылает */
    fun friends(list: List<TitleFriend>): Average? {
        val rated = list.filter { it.score != null }
        return if (rated.isEmpty()) null else Average(rated.mapNotNull { it.score }.average(), rated.singleOrNull()?.name)
    }
}
