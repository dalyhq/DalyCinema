package rest.daly.cinema.core

import kotlinx.serialization.Serializable

// Итоги года. Слова и порядок карточек — от сервера: новая карточка появляется без обновления приложения.

/** Приглашение на главной: с середины декабря и весь январь, пока не посмотрели и не закрыли */
@Serializable data class RecapInvite(val year: Int, val title: String, val text: String, val art: String? = null)

/** season — идёт сезон: чем закончить — полкой `season` */
@Serializable data class Recap(val year: Int, val title: String, val cards: Lossy<RecapCard> = emptyList(), val season: String? = null) {
    /** Чем делятся */
    val finale get() = cards.lastOrNull { it.look == RecapCard.Look.finale }
}

@Serializable(RecapCard.Raw::class) data class RecapCard(
    val id: String = "",
    val look: Look = Look.fact,
    val top: String? = null,
    val value: String? = null,
    val text: String? = null,
    val art: String? = null,
    val items: List<Item> = emptyList(),
    val bars: List<Bar> = emptyList(),
    val facts: List<Fact> = emptyList(),
    val guess: Guess? = null,
) {
    @Serializable(Look.Raw::class) enum class Look { cover, fact, list, bars, finale; object Raw : LenientEnum<Look>(entries, fact) }
    @Serializable data class Item(val titleId: String, val title: String, val poster: String? = null, val note: String? = null)
    /** share — 0…1 от самой длинной */
    @Serializable data class Bar(val name: String, val share: Double, val note: String)
    @Serializable data class Fact(val name: String, val value: String)
    @Serializable data class Guess(val question: String, val options: Lossy<String> = emptyList(), val answer: Int)

    /** Поле, которого нет или которое пусто, просто не показывается */
    object Raw : Reader<RecapCard>("RecapCard", { o ->
        fun words(k: String) = o.soft<String>(k)?.ifEmpty { null }
        RecapCard(
            words("id") ?: "", o.soft("look") ?: Look.fact, words("top"), words("value"), words("text"), words("art"), o.softRows("items"), o.softRows("bars"), o.softRows("facts"),
            // Вопрос без верного ответа не задать
            o.soft<Guess>("guess")?.takeIf { it.options.size > 1 && it.answer in it.options.indices },
        )
    })
}

/** Где в рассказе человек: какая карточка, угадывал ли, открыт ли ответ. Каждый шаг — новый рассказ: так его держит экран */
@ConsistentCopyVisibility
data class RecapStory private constructor(
    val cards: List<RecapCard>,
    val at: Int,
    val picked: Map<Int, Int> = emptyMap(),
    /** Карточки, где ответ уже показан */
    private val open: Set<Int> = emptySet(),
) {
    val card get() = cards[at]
    val last get() = at == cards.lastIndex
    /** Сначала вопрос, ответ — сама карточка */
    val guess get() = if (at in open) null else card.guess
    val choice get() = picked[at]

    fun pick(n: Int): RecapStory = if (guess != null && choice == null) copy(picked = picked + (at to n)) else this
    /** С вопроса — к ответу, с карточки — к следующей. null — дальше некуда */
    fun next(): RecapStory? = if (guess != null) copy(open = open + at) else if (last) null else copy(at = at + 1)
    fun back(): RecapStory = copy(at = maxOf(0, at - 1))

    companion object {
        fun of(cards: List<RecapCard>, at: Int = 0): RecapStory? = if (cards.isEmpty()) null else RecapStory(cards, at.coerceIn(cards.indices))
    }
}

/** «214 ч» набегает от нуля. Число с единицей сервер пишет через неразрывный пробел, а «12 лет рабства» — это название, как и «1984» */
object RecapCount {
    private val number = Regex("[0-9]+")
    fun counts(s: String, bare: Boolean = false): Boolean = s.length <= 14 && s.firstOrNull()?.isDigit() == true && ' ' !in s && (bare || s.any { it.isLetter() })
    fun at(s: String, part: Double): String = if (part >= 1) s else number.replace(s) { m -> m.value.toLongOrNull()?.let { (it * maxOf(0.0, part)).toLong().toString() } ?: m.value }
}
