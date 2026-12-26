package rest.daly.cinema.core

import java.net.URLDecoder
import java.text.Collator
import java.text.NumberFormat
import java.time.LocalDate
import kotlinx.serialization.Serializable

/**
 * Отбор каталога — «всего кино» или своего сервера. Текстом это параметры запроса, те же, что у сайта: так он и лежит в своей полке.
 * Правка — `copy(…)` или `toggle…`: они возвращают новый отбор.
 */
data class CatalogFilter(
    val source: Source,
    val genres: List<String> = emptyList(),
    val without: List<String> = emptyList(),
    val countries: List<String> = emptyList(),
    /** Язык озвучки: его знает только свой сервер */
    val langs: List<String> = emptyList(),
    val years: Years? = null,
    val minRating: String? = null,
    /** «от-до» в минутах, край бывает пустым */
    val length: String? = null,
    val status: String? = null,
    val kind: String? = null,
    val unseen: Boolean = false,
    val dubbed: Boolean = false,
    val sort: String? = null,
    val order: String? = null,
    /** Условия полки с сайта, которых в приложении не выбрать: их видно, и правка полки их не теряет */
    val other: Map<String, String> = emptyMap(),
) {
    @Serializable enum class Source {
        all, server;
        // Одно и то же у двух каталогов зовётся по-разному
        internal val countryKey get() = if (this == all) "country" else "countries"
        internal val unseenKey get() = if (this == all) "unseen" else "unplayed"
    }
    data class Years(val from: Int? = null, val to: Int? = null)

    val params: Map<String, String> get() = buildMap {
        putAll(other)
        fun set(k: String, v: String?) { if (!v.isNullOrEmpty()) put(k, v) }
        set("genres", genres.joinToString(",")); set("withoutGenres", without.joinToString(",")); set(source.countryKey, countries.joinToString(",")); set("audioLang", langs.joinToString(","))
        set("yearFrom", years?.from?.toString()); set("yearTo", years?.to?.toString())
        length?.split('-')?.takeIf { it.size == 2 }?.let { (a, b) -> set("minutesFrom", a); set("minutesTo", b) }
        set("minRating", minRating); set("status", status); set("kind", kind); set("sort", sort); set("order", order)
        if (unseen) put(source.unseenKey, "true")
        if (dubbed) put("dubbed", "true")
    }
    /** old — сервер без своих полок: он знает один жанр и один год */
    fun query(old: Boolean = false): Map<String, String> = if (!old) params else params + listOfNotNull(
        genres.firstOrNull()?.let { "genre" to it },
        years?.let { y -> "year" to if (y.from == y.to) "${y.from}" else "${y.from ?: 1880}-${y.to ?: 2100}" },
    )
    val text get() = text(params)

    /** Без порядка: он не отбирает */
    val cleared get() = CatalogFilter(source, sort = sort, order = order)
    val isEmpty get() = this == cleared

    fun toggleGenre(genre: String): CatalogFilter = copy(without = without - genre, genres = toggle(genres, genre))
    fun toggleWithout(genre: String): CatalogFilter = copy(genres = genres - genre, without = toggle(without, genre))

    fun chips(fields: CatalogFields): List<FilterChip> = buildList {
        fun name(v: String, all: List<CatalogFields.Choice>) = all.firstOrNull { it.value == v }?.name ?: v.replace("%2C", ",")
        kind?.let { add(FilterChip("kind", name(it, fields.kinds), copy(kind = null))) }
        for (g in genres) add(FilterChip("g/$g", name(g, fields.genres), toggleGenre(g)))
        for (g in this@CatalogFilter.without) add(FilterChip("w/$g", L("Кроме: %@", name(g, fields.genres)), toggleWithout(g), telling = false))
        years?.let { add(FilterChip("years", Format.years(it), copy(years = null))) }
        minRating?.let { add(FilterChip("rating", L("Оценка от\u00A0%@", it), copy(minRating = null))) }
        length?.let { add(FilterChip("length", Format.length(it), copy(length = null))) }
        for (c in countries) add(FilterChip("c/$c", Format.country(c), copy(countries = countries - c)))
        status?.let { add(FilterChip("status", name(it, CatalogFields.statuses), copy(status = null))) }
        for (l in langs) add(FilterChip("l/$l", L("Озвучка: %@", name(l, fields.langs)), copy(langs = langs - l)))
        if (dubbed) add(FilterChip("dubbed", L("Есть озвучка"), copy(dubbed = false), telling = false))
        if (unseen) add(FilterChip("unseen", L("Не\u00A0начинали"), copy(unseen = false)))
        for (k in other.keys.sorted()) add(FilterChip(k, site(k), copy(other = other - k), telling = false))
    }
    /** Название, если человек не придумает своё: «Драма, комедия, 2020-е» */
    fun title(fields: CatalogFields): String =
        chips(fields).filter { it.telling }.take(3).mapIndexed { i, c -> if (i == 0) c.name else c.name.replaceFirstChar { it.lowercase() } }.joinToString(", ")

    companion object {
        /** Отбор из текста полки или адреса страницы */
        operator fun invoke(source: Source, query: String): CatalogFilter {
            val q = runCatching {
                // Пробел сайт пишет и плюсом
                query.split('&').filter { '=' in it }.associate { URLDecoder.decode(it.substringBefore('='), "UTF-8") to URLDecoder.decode(it.substringAfter('='), "UTF-8") }
            }.getOrDefault(emptyMap()).filterValues { it.isNotEmpty() }.toMutableMap()
            fun list(k: String) = q.remove(k)?.split(',')?.filter { it.isNotEmpty() } ?: emptyList()
            return CatalogFilter(
                source, list("genres"), list("withoutGenres"), list(source.countryKey), list("audioLang"),
                years = Years(q.remove("yearFrom")?.toIntOrNull(), q.remove("yearTo")?.toIntOrNull()).takeIf { it.from != null || it.to != null },
                length = "${q.remove("minutesFrom").orEmpty()}-${q.remove("minutesTo").orEmpty()}".takeIf { it != "-" },
                minRating = q.remove("minRating"), status = q.remove("status"), kind = q.remove("kind"), sort = q.remove("sort"), order = q.remove("order"),
                unseen = q.remove(source.unseenKey) == "true", dubbed = q.remove("dubbed") == "true", other = q.toMap(),
            )
        }
        fun text(p: Map<String, String>): String = p.toSortedMap().map { (k, v) -> "$k=${escape(v)}" }.joinToString("&")
        private fun escape(s: String) = s.encodeToByteArray().joinToString("") { b ->
            val c = b.toInt().toChar()
            if (c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9') "$c" else "%" + (b.toInt() and 0xFF).toString(16).uppercase().padStart(2, '0')
        }
        fun toggle(list: List<String>, v: String): List<String> = if (v in list) list - v else list + v

        /** «Для вас» и «Похоже на…» собраны под человека: сервер их не фильтрует */
        fun personal(id: String): Boolean = id in listOf("for-you", "because", "series-whole", "movies-out", "movies-cinema")
        /** На полке одного вида выбирать вид незачем */
        fun anyKind(id: String, scope: Scope): Boolean = scope == Scope.all && id != "upcoming" && listOf("movies-", "series-", "anime-").none { id.startsWith(it) }

        private fun site(k: String): String = when (k) {
            "studio", "studios" -> L("Студия")
            "hdr" -> "HDR"
            "liked" -> L("Понравилось")
            "resolution" -> L("Качество")
            "dub" -> L("Студия озвучки")
            "subLang" -> L("Язык субтитров")
            "tags" -> L("Теги")
            "ageRatings" -> L("Возраст")
            "library" -> L("Медиатека")
            "letter" -> L("Первая буква")
            "inProgress" -> L("Начали и\u00A0не\u00A0досмотрели")
            "watched" -> L("Просмотрено")
            else -> k
        }

        /** Готовые отрезки лет: последние годы, десятилетия и всё, что раньше. single — только по одному году */
        fun spans(now: Int = LocalDate.now().year, single: Boolean = false): List<Years> {
            if (single) return (now downTo 1950).map { Years(it, it) }
            val decade = now / 10 * 10
            return (0..2).map { Years(now - it, now - it) } + (0..4).map { Years(decade - it * 10, decade - it * 10 + 9) } + Years(1900, decade - 41)
        }
    }
}

/** Чем можно отобрать этот каталог. Чего провайдер не умеет, того здесь нет */
data class CatalogFields(
    val genres: List<Choice> = emptyList(),
    val countries: List<Choice> = emptyList(),
    val langs: List<Choice> = emptyList(),
    val kinds: List<Choice> = emptyList(),
    val status: Boolean = false,
    val dubbed: Boolean = false,
    /** Длина — у серии, а не у фильма */
    val episodes: Boolean = false,
) {
    data class Choice(val value: String, val name: String)

    val lengths get() = (if (episodes) listOf("-30", "30-50", "50-") else listOf("-90", "90-120", "120-")).map { Choice(it, Format.length(it)) }

    constructor(e: ExploreFields, scope: Scope, kinds: Boolean, anime: Boolean = true) : this(
        genres = e.genres.map { Choice(it.id, it.name) },
        countries = sorted(e.countries.map { Choice(it, Format.country(it)) }),
        kinds = if (kinds) listOfNotNull(Choice("movie", L("Фильмы")), Choice("series", L("Сериалы")), if (anime) Choice("anime", L("Аниме")) else null) else emptyList(),
        status = e.status,
        episodes = scope == Scope.series || scope == Scope.anime,
    )
    // Списки идут через запятую, поэтому запятая внутри имени — %2C
    constructor(f: Facets, scope: Scope) : this(
        genres = f.genres.map { Choice(it.value.replace(",", "%2C"), it.name) },
        countries = sorted(f.countries.map { Choice(it.value.replace(",", "%2C"), it.name) }),
        langs = f.audioLangs.map { Choice(it.value, Format.language(it.value) ?: it.name) },
        status = scope == Scope.series || scope == Scope.anime,
        dubbed = true,
        episodes = scope == Scope.series || scope == Scope.anime,
    )
    companion object {
        val ratings = listOf("6", "7", "8", "9")
        val statuses get() = listOf(Choice("continuing", L("Ещё выходит")), Choice("ended", L("Завершён")))
        private fun sorted(list: List<Choice>): List<Choice> = Collator.getInstance(Lang.locale).let { c -> list.sortedWith { a, b -> c.compare(a.name, b.name) } }
    }
}

/** Выбранное короткой меткой. without — тот же отбор уже без неё, telling — годится в название полки */
data class FilterChip(val id: String, val name: String, val without: CatalogFilter, val telling: Boolean = true)

fun Format.years(y: CatalogFilter.Years): String {
    val (a, b) = y
    return when {
        a == null -> if (b == null) L("Любой год") else L("До\u00A0%@", b)
        b == null -> L("С\u00A0%@", a)
        a == b -> "$a"
        a == 1900 -> L("До\u00A0%@", b)
        a % 10 == 0 && b == a + 9 -> L("%@-е", if (a < 2000) a - 1900 else a)
        else -> "$a–$b"
    }
}
fun Format.length(span: String): String {
    val (a, b) = span.split('-').takeIf { it.size == 2 } ?: return span
    return if (a.isEmpty()) L("До\u00A0%@\u00A0мин", b) else if (b.isEmpty()) L("От\u00A0%@\u00A0мин", a) else L("%@–%@\u00A0мин", a, b)
}

/** Сколько нашлось. Точное число знает только провайдер, а мы часть убираем: большое округляем, чтобы не обещать лишнего */
data class Found(val n: Int, val exact: Boolean) {
    private val about: String get() { val step = if (n > 1000) 100 else if (n > 100) 10 else 1; return NumberFormat.getIntegerInstance(Lang.locale).format((n + step / 2) / step * step) }
    val name: String? get() = if (n == 0) null else if (exact) Format.titles(n) else L("Около\u00A0%@", about)
    val show: String get() = if (n == 0) (if (exact) L("Ничего не\u00A0нашлось") else L("Показать")) else if (exact) L("Показать %@", Format.titles(n)) else L("Показать около\u00A0%@", about)
}
