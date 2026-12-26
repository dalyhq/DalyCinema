package rest.daly.cinema.core

import java.util.Locale
import kotlinx.serialization.json.Json
import kotlin.math.abs

/**
 * Язык приложения. Названия и описания приходят на языке сервера, поэтому, если человек этот язык знает, на нём говорит
 * и приложение. Выбор человека важнее всего. Правила — те же, что у приложений Apple: `Shared/Core/Words.swift`.
 */
object Lang {
    /** Откуда читать словарь `words/<язык>.json`; у проверок без Android его нет, и остаются сами фразы */
    interface Source { val all: List<String>; fun read(code: String): String }

    @Volatile private var kept = Kept("ru", emptyMap())
    private class Kept(val code: String, val words: Map<String, String>)

    val code: String get() = kept.code
    val locale: Locale get() = Locale.forLanguageTag(code)

    fun use(code: String, source: Source) {
        fun load(c: String) = if (c in source.all) Json.decodeFromString<Map<String, String>>(source.read(c)) else emptyMap()
        // Чего нет в словаре, берётся из английского; русский — сами фразы кода
        kept = Kept(code, if (code == "ru") emptyMap() else load("en") + load(code).filterValues { it.isNotEmpty() })
    }

    /** `knows` — языки устройства по порядку, `server` — язык названий на сервере */
    fun pick(all: List<String>, chosen: String?, server: String?, knows: List<String>): String {
        if (chosen != null && chosen in all) return chosen
        fun base(s: String) = s.substringBefore('-').substringBefore('_')
        val s = server?.let(::base)
        if (s != null && s in all && knows.any { base(it) == s }) return s
        return knows.firstNotNullOfOrNull { k -> k.takeIf { it in all } ?: base(k).takeIf { it in all } } ?: "en"
    }

    /** «Русский», «English», «Українська» */
    fun name(code: String): String = Locale.forLanguageTag(code).let { l -> l.getDisplayName(l).replaceFirstChar { it.titlecase(l) } }

    fun find(key: String): String? = kept.words[key]
}

/**
 * Русская фраза на языке приложения: подстановки — `%@`, процент — `%%`, неразрывный пробел в фразе — `\u00A0`.
 * Ключ в `locales/<язык>/apps.json` — та же фраза с обычными пробелами. Проверяет `apps/apple/scripts/words.py`.
 */
fun L(phrase: String, vararg args: Any?): String {
    val text = if (Lang.code == "ru") phrase else tidy(Lang.find(phrase.replace('\u00A0', ' ')) ?: phrase)
    return fill(text, args)
}

/** Число — вместе с единицей, тире не отрывается от слова: в словарях пробелы обычные */
private val UNIT = Regex("""(%(?:\d\$)?@|\d) (?=(?:min|h|s|ms|sec|GB|MB|Mbps|хв|год|с|мс|ГБ|МБ|Мбіт/с)\b)""")
private val SHORT = Regex("""(?<![\p{L}\p{N}_’'])([\p{L}\p{N}_]{1,2}) (?=[\p{L}\p{N}_]|«|%)""")
private fun tidy(s: String): String {
    val t = s.replace(UNIT, "$1\u00A0").replace(" —", "\u00A0—")
    return if (Lang.code == "uk") t.replace(SHORT, "$1\u00A0") else t
}

/** `%@` по порядку, `%2$@` по номеру, `%%` — процент */
internal fun fill(s: String, args: Array<out Any?>): String {
    if ('%' !in s) return s
    val out = StringBuilder()
    var next = 0
    var i = 0
    while (i < s.length) {
        if (s[i] != '%') { out.append(s[i++]); continue }
        i++
        if (s.getOrNull(i) == '%') { out.append('%'); i++; continue }
        val n = if (s.getOrNull(i)?.isDigit() == true && s.getOrNull(i + 1) == '$') s[i].digitToInt() - 1.also { i += 2 } else next++
        if (s.getOrNull(i) == '@') i++
        args.getOrNull(n)?.let(out::append)
    }
    return out.toString()
}

/** Форма слова при числе. По-русски — три: «серия», «серии», «серий»; у других языков их число и порядок своё: one, two, few, many, other */
object Plural {
    fun russian(n: Int): Int { val a = abs(n) % 100; val b = a % 10; return if (a in 11..19) 2 else if (b == 1) 0 else if (b in 2..4) 1 else 2 }
    /** Правила знает система: на Android это `android.icu.text.PluralRules`, её подставляет приложение */
    @Volatile var rule: (code: String, n: Int) -> String = { _, n -> if (n == 1) "one" else "other" }
    fun form(n: Int): Int {
        if (Lang.code == "ru") return russian(n)
        val met = (0..200).map { rule(Lang.code, it) }.toSet()
        val cases = listOf("zero", "one", "two", "few", "many", "other").filter { it in met }
        return cases.indexOf(rule(Lang.code, abs(n))).let { if (it < 0) cases.size - 1 else it }
    }
}

/** «серия», «серии», «серий» — слово без числа; ключ словаря — три формы через `|` */
fun plural(n: Int, one: String, few: String, many: String): String {
    val key = "$one|$few|$many"
    val forms = if (Lang.code == "ru") listOf(one, few, many) else (Lang.find(key.replace('\u00A0', ' ')) ?: key).split('|')
    return forms.getOrElse(Plural.form(n)) { forms.last() }
}
/** «12 серий» */
fun count(n: Int, one: String, few: String, many: String): String = "$n\u00A0${plural(n, one, few, many)}"
