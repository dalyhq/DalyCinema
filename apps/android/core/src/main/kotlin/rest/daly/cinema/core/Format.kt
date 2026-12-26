package rest.daly.cinema.core

import java.math.BigDecimal
import java.math.MathContext
import java.text.DecimalFormatSymbols
import java.text.NumberFormat
import java.time.Duration
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.chrono.IsoChronology
import java.time.format.DateTimeFormatter
import java.time.format.DateTimeFormatterBuilder
import java.time.format.FormatStyle
import java.time.temporal.ChronoUnit
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

/** Подписи интерфейса: длительности, склонения, дорожки */
object Format {
    /** Во сколько раз мельче становится крупное название. Пороги — как на сайте (`utils/heading.ts`) */
    fun headingScale(title: String): Double = if (title.length > 60) 0.58 else if (title.length > 28) 0.78 else 1.0

    const val nb = "\u00A0"
    /** Дробная часть: 7,8 по-русски и 7.8 по-английски */
    val comma: String get() = DecimalFormatSymbols.getInstance(Lang.locale).decimalSeparator.toString()

    fun plural(n: Int, one: String, few: String, many: String): String = rest.daly.cinema.core.plural(n, one, few, many)
    fun count(n: Int, one: String, few: String, many: String): String = rest.daly.cinema.core.count(n, one, few, many)

    /** 1:34, 1:02:03 */
    fun clock(ms: Int): String {
        val s = maxOf(0, ms) / 1000
        val h = s / 3600; val m = s / 60 % 60; val r = s % 60
        fun two(n: Int) = if (n < 10) "0$n" else "$n"
        return if (h > 0) "$h:${two(m)}:${two(r)}" else "$m:${two(r)}"
    }
    /** «1 ч 58 мин», «24 мин» */
    fun runtime(ms: Int): String {
        val total = maxOf(1, (ms / 60_000.0).roundToInt())
        val h = total / 60; val m = total % 60
        return if (h == 0) L("%@\u00A0мин", m) else if (m == 0) L("%@\u00A0ч", h) else L("%@\u00A0ч %@\u00A0мин", h, m)
    }
    fun left(ms: Int): String = L("осталось %@", runtime(ms))

    /**
     * «5 минут назад», «вчера» на языке `Lang.locale`: MINUTES, HOURS или DAYS. Слова знает только система, поэтому на Android
     * сюда при запуске ставят `android.icu.text.RelativeDateTimeFormatter`; без него — голое число, как в проверках
     */
    @Volatile var relative: (n: Int, unit: ChronoUnit) -> String = { n, unit -> "−$n $unit" }
    /** «только что», «5 минут назад», «вчера»; старше месяца — дата */
    fun ago(d: Instant, now: Instant = Instant.now()): String {
        val min = (Duration.between(d, now).toMillis() / 60_000.0).roundToInt()
        return when {
            min < 1 -> L("только что")
            min < 60 -> relative(min, ChronoUnit.MINUTES)
            min < 1440 -> relative((min / 60.0).roundToInt(), ChronoUnit.HOURS)
            min < 43_200 -> relative((min / 1440.0).roundToInt(), ChronoUnit.DAYS)
            else -> date(d.atZone(ZoneId.systemDefault()).toLocalDate())
        }
    }
    /** «22 декабря 2026 г.», «December 22», как принято в языке. Без года — тот же образец, год и всё при нём убраны */
    fun date(d: LocalDate, year: Boolean = true): String {
        val full = DateTimeFormatterBuilder.getLocalizedDateTimePattern(FormatStyle.LONG, null, IsoChronology.INSTANCE, Lang.locale)
        return d.format(DateTimeFormatter.ofPattern(if (year) full else yearless(full), Lang.locale))
    }
    private val PARTS = Regex("""'(?:[^']|'')*'|[A-Za-z]+|[^A-Za-z']+""")
    private fun yearless(pattern: String): String {
        val parts = PARTS.findAll(pattern).map { it.value }.toList()
        fun word(s: String) = s[0].lowercaseChar() in 'a'..'z'
        val before = parts.takeWhile { it[0] != 'y' }.dropLastWhile { !word(it) }
        return before.ifEmpty { parts.dropWhile { it[0] != 'y' }.drop(1).dropWhile { !word(it) } }.joinToString("")
    }

    fun people(n: Int): String = count(n, "человек", "человека", "человек")
    fun titles(n: Int): String = count(n, "тайтл", "тайтла", "тайтлов")

    /** 1, 2, 3, 5 → «1–3, 5» */
    fun ranges(numbers: List<Int>): String {
        val out = mutableListOf<IntRange>()
        for (n in numbers.toSortedSet()) { val l = out.lastOrNull(); if (l?.last == n - 1) out[out.lastIndex] = l.first..n else out += n..n }
        return out.joinToString(", ") { if (it.first == it.last) "${it.first}" else "${it.first}–${it.last}" }
    }

    /** Без хвоста нулей: 1.25, 1 */
    private fun short(x: Double): String = BigDecimal(x).round(MathContext(6)).stripTrailingZeros().toPlainString().replace(".", comma)
    private fun fixed(x: Double, digits: Int): String = String.format(Locale.ROOT, "%.${digits}f", x).replace(".", comma)

    /** «+150 мс», «−1,2 с», «0» */
    fun offset(ms: Int): String {
        if (ms == 0) return "0"
        val a = abs(ms); val sign = if (ms > 0) "+" else "−"
        return if (a < 1000) L("%@%@\u00A0мс", sign, a) else L("%@%@\u00A0с", sign, short(a / 1000.0))
    }

    // Заявки и слежение

    fun seasons(list: List<Int>): String? = if (list.isEmpty()) null else L("Сезоны: %@", ranges(list))
    /** «Не хватает 3 серий · искали час назад» */
    fun follow(f: Follow, kind: Kind, now: Instant = Instant.now()): String {
        val lacks = if (kind == Kind.movie) (if (f.missing > 0) L("Фильма ещё нет") else L("Фильм на\u00A0месте"))
            else if (f.missing > 0) L("Не\u00A0хватает %@", count(f.missing, "серии", "серий", "серий")) else L("Всё на\u00A0месте")
        val looked = if (f.missing == 0 && kind == Kind.movie) null else f.checkedAt?.let { L("искали %@", ago(it, now)) } ?: L("скоро поищем")
        return listOfNotNull(if (f.mode == FollowMode.season) seasons(f.seasons) else null, lacks, looked).joinToString(" · ")
    }

    fun rating(r: Double): String = fixed(r, 1)
    fun size(bytes: Long): String {
        val gb = bytes / 1e9
        return if (gb >= 1) "${fixed(gb, 1)}$nb${L("ГБ")}" else "${fixed(bytes / 1e6, 0)}$nb${L("МБ")}"
    }
    fun speed(r: Float): String = short(r.toDouble()) + "×"

    // Дорожки

    fun dub(t: DubType): String? = when (t) {
        DubType.original -> L("Оригинал")
        DubType.dub -> L("Дубляж")
        DubType.multi -> L("Многоголосая")
        DubType.two -> L("Двухголосая")
        DubType.single -> L("Одноголосая")
        DubType.author -> L("Авторская")
        DubType.unknown -> null
    }
    fun codec(c: String): String = when (val s = c.lowercase()) {
        "eac3" -> "E-AC-3"
        "ac3" -> "AC-3"
        "aac" -> "AAC"
        "truehd" -> "TrueHD"
        "dts" -> "DTS"
        "opus" -> "Opus"
        "vorbis" -> "Vorbis"
        "hevc" -> "HEVC"
        "h264" -> "H.264"
        else -> if (s.startsWith("pcm")) "PCM" else s.uppercase()
    }
    fun channels(n: Int): String = when (n) { 1 -> L("моно"); 2 -> "2.0"; 3 -> "2.1"; 6 -> "5.1"; 8 -> "7.1"; else -> "$n.0" }
    /** Язык словами на языке приложения; null — такого кода нет */
    fun language(code: String): String? = Locale.forLanguageTag(code).getDisplayLanguage(Lang.locale).takeIf { it.isNotEmpty() && it != code }?.sentence
    private fun languageOrCode(code: String): String = language(code) ?: code.sentence
    fun country(code: String): String = if (code == "SU") L("СССР") else Locale.forLanguageTag("und-$code").getDisplayCountry(Lang.locale).ifEmpty { code }
    /** Язык дорожки словами человека: сервер называет его по-русски */
    fun tongue(code: String?, name: String): String = if (code == null || code == "und") name else languageOrCode(code)
    /** «Jaskier», «Оригинал», «Комментарии режиссёра» */
    fun audioName(a: AudioTrack): String =
        if (!a.studio.isNullOrEmpty()) a.studio else if (a.dubType == DubType.original) L("Оригинал") else if (!a.title.isNullOrEmpty()) a.title else dub(a.dubType) ?: tongue(a.lang, a.langName)
    /** «Русский · Многоголосая · E-AC-3 5.1» */
    fun audioMeta(a: AudioTrack): String {
        val name = audioName(a)
        return listOfNotNull(
            tongue(a.lang, a.langName).takeIf { it != name }, dub(a.dubType).takeIf { it != name }, "${codec(a.codec)} ${channels(a.channels)}",
            a.offsetMs?.takeIf { it != 0 }?.let { L("сдвиг %@%@\u00A0мс", if (it > 0) "+" else "−", abs(it)) },
        ).joinToString(" · ")
    }
    fun subtitleName(s: SubtitleTrack): String {
        val lang = tongue(s.lang, s.langName)
        return if (s.forced) L("%@ · надписи", lang) else if (s.sdh) L("%@ · для слабослышащих", lang) else lang
    }
    fun subtitleMeta(s: SubtitleTrack): String =
        listOf(s.title.orEmpty(), if (s.format == SubtitleFormat.bitmap) L("графические, впечатываются в кадр") else s.format.name.uppercase()).filter { it.isNotEmpty() }.joinToString(" · ")
    fun versionMeta(v: Version): String =
        listOfNotNull(codec(v.codec), v.hdr?.let { if (it == HDR.dv) "Dolby Vision" else if (it == HDR.hlg) "HLG" else "HDR" }, size(v.sizeBytes)).joinToString(" · ")
    fun quality(q: Quality): String = if (q == Quality.original) L("Исходное") else "${q.rawValue}p"

    fun marker(t: MarkerType): String = when (t) {
        MarkerType.recap -> L("Пересказ")
        MarkerType.opening -> L("Опенинг")
        MarkerType.ending -> L("Эндинг")
        MarkerType.preview -> L("Анонс")
        MarkerType.credits -> L("Титры")
        MarkerType.unknown -> L("Отметка")
    }
    fun skip(t: MarkerType): String = when (t) {
        MarkerType.recap -> L("Пропустить пересказ")
        MarkerType.opening -> L("Пропустить опенинг")
        MarkerType.ending -> L("Пропустить эндинг")
        MarkerType.preview -> L("Пропустить анонс")
        MarkerType.credits -> L("Пропустить титры")
        MarkerType.unknown -> L("Пропустить")
    }

    // Раздачи

    /** «4K · HDR · WEB-DL», «SD · DVDRip» */
    fun releaseQuality(r: TitleRelease): String {
        val size = r.height?.let { if (it >= 2000) "4K" else "${it}p" } ?: if (r.sd == true) "SD" else null
        val hdr = when (r.hdr) { null -> null; "dv" -> "Dolby Vision"; "hdr10+" -> "HDR10+"; "hlg" -> "HLG"; else -> "HDR" }
        return listOfNotNull(size, hdr, r.rip).joinToString(" · ")
    }
    /** «2 сезон, серии 1–12», «сезоны 1–3»; у фильма — ничего */
    fun releaseScope(r: TitleRelease): String? {
        val s = r.seasons.sorted()
        val seasons = when {
            s.isEmpty() -> null
            s.size == 1 -> L("%@ сезон", s[0])
            s.last() - s[0] == s.size - 1 -> L("сезоны %@–%@", s[0], s.last())
            else -> L("сезоны ") + s.joinToString(", ")
        }
        val episodes = r.episodes?.let { e ->
            if (s.size > 1 && e.from == 1) episodes(e.to - e.from + 1) else if (e.from == e.to) L("%@ серия", e.from) else L("серии %@–%@", e.from, e.to)
        }
        return listOfNotNull(seasons, episodes).joinToString(", ").ifEmpty { null }
    }
    fun dubKind(voice: String?): String? = when (voice) { "dub", "multi", "two", "single", "author" -> dub(DubType.valueOf(voice)); else -> null }
    /** «Дубляж, LostFilm · оригинал · субтитры: русский»; перевод не назван — языки */
    fun releaseVoices(r: TitleRelease): String? {
        fun names(codes: List<String>) = codes.joinToString(", ") { Locale.forLanguageTag(it).getDisplayLanguage(Lang.locale).ifEmpty { it } }
        val voice = (listOfNotNull(dubKind(r.voice)) + r.studios).joinToString(", ")
        val subs = names(r.subs ?: emptyList())
        return listOf(voice.ifEmpty { names(r.langs) }, if (r.original == true) L("оригинал") else "", if (subs.isEmpty()) "" else L("субтитры: %@", subs))
            .filter { it.isNotEmpty() }.joinToString(" · ").ifEmpty { null }
    }
    /** «12,4 ГБ · 84 раздающих · Источник» */
    fun releaseMeta(r: TitleRelease): String =
        listOfNotNull(if (r.sizeBytes > 0) size(r.sizeBytes) else null, r.seeders?.let { count(it, "раздающий", "раздающих", "раздающих") }, r.indexer).joinToString(" · ")

    /** «MKV · HEVC · 5,4 Мбит/с · 12 видео» */
    fun insideFile(i: Inside): String {
        val rate = i.bitrate?.let { L("%@\u00A0Мбит/с", NumberFormat.getNumberInstance(Lang.locale).apply { maximumFractionDigits = 1 }.format(it / 1e6)) }
        return listOfNotNull(i.container, i.codec?.uppercase(), rate, i.files?.takeIf { it > 1 }?.let { L("%@\u00A0видео", it) }).joinToString(" · ")
    }
    /** «Русский: Дубляж, Северные голоса · 5.1 · отдельный файл» */
    fun insideSound(a: Inside.Sound): String {
        val who = listOfNotNull(if (a.voice == "original") L("Оригинал") else dubKind(a.voice), a.studio ?: a.name).joinToString(", ")
        val wide = when (a.channels) { 6 -> "5.1"; 8 -> "7.1"; 2 -> "2.0"; 1 -> "1.0"; else -> null }
        val rest = listOfNotNull(who.ifEmpty { null }, wide, if (a.outer == true) L("отдельный файл") else null).joinToString(" · ")
        val lang = a.lang?.let(::languageOrCode) ?: L("Язык не указан")
        return if (rest.isEmpty()) lang else "$lang: $rest"
    }
    fun insideSubs(i: Inside): String? {
        val seen = i.subs.map { s -> s.lang?.let(::languageOrCode) ?: L("язык не указан") }.distinct()
        return if (seen.isEmpty()) null else L("Субтитры: ") + seen.joinToString(", ").lowercase(Lang.locale)
    }

    // Тайтлы

    fun kind(k: Kind, anime: Boolean): String =
        if (k == Kind.movie) (if (anime) L("Аниме-фильм") else L("Фильм")) else if (anime) L("Аниме") else L("Сериал")
    fun seasons(n: Int): String = count(n, "сезон", "сезона", "сезонов")
    fun episodes(n: Int): String = count(n, "серия", "серии", "серий")
    fun season(s: Season): String = if (s.number == 0) s.name ?: L("Спецвыпуски") else L("%@ сезон", s.number)

    /** Под узким постером: год и длина */
    fun short(t: TitleCard): String = meta(t.copy(ageRating = null), genres = 0)
    fun meta(t: TitleCard, genres: Int = 2): String = listOfNotNull(
        t.year?.toString(),
        if (t.kind == Kind.series) t.seasonCount?.takeIf { it > 1 }?.let { seasons(it) } ?: t.episodeCount?.takeIf { it > 0 }?.let(::episodes) else t.runtimeMs?.takeIf { it > 0 }?.let(::runtime),
        t.genres.take(genres).joinToString(", ").ifEmpty { null },
        t.ageRating,
    ).joinToString(" · ")
    /** «Продолжить 2×07», «Смотреть», «Смотреть снова» */
    fun play(t: PlayTarget): String {
        val verb = when (t.state) { PlayState.resume -> L("Продолжить"); PlayState.rewatch -> L("Смотреть снова"); PlayState.start, PlayState.next -> L("Смотреть") }
        return if (t.season == null || t.episode == null) verb else "$verb ${t.season}×${if (t.episode < 10) "0" else ""}${t.episode}"
    }
    fun place(t: PlayTarget): String? = if (t.season == null || t.episode == null) null else L("%@ сезон · %@ серия", t.season, t.episode)
    /** «7. Поезд без окон»; без названия — «Серия 7» */
    fun heading(e: Episode): String = e.title?.let { "${e.number}. $it" } ?: L("Серия %@", e.number)
    fun episode(e: Episode): String = L("%@ сезон, %@ серия", e.season, e.number) + (e.title?.let { " · $it" } ?: "")
}

/** Причина с сервера, стоящая отдельной строкой: с большой буквы */
val String.sentence: String get() = replaceFirstChar { it.uppercase() }
