package rest.daly.cinema.core

import java.time.Instant
import java.time.LocalDate
import java.time.OffsetDateTime
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/**
 * Cookie из браузера → одна строка для сервера. То же, что `apps/web/app/utils/cookies.ts`, и с теми же случаями в тестах:
 * расширения выгружают их по-разному и часто сразу со всех сайтов, а с устройства должно уйти только нужное.
 */
data class Cookie(
    val name: String,
    val value: String,
    /** Без точки в начале; null — в тексте сайт не назван */
    val domain: String? = null,
    val path: String = "/",
    val expires: Instant? = null,
)
/** until — самый поздний срок из взятых */
data class CookieTaken(val line: String, val names: List<String>, val host: String?, val until: Instant?, val expired: Int)
/** Их здесь нет; есть, но других сайтов; у всех вышел срок */
enum class CookieProblem { none, alien, stale }
class CookieError(val problem: CookieProblem) : Exception(problem.name)

object Cookies {
    private enum class Field { title, value, domain, path, expires }

    private val SCHEME = Regex("^[a-z]+://")
    private val TAIL = Regex("[/:].*$")
    private val NAME = Regex("""[^\s;,="()<>@:\\/\[\]?\{\}]+""")
    private val SITE = Regex("""\.?[\p{L}\p{N}_-]+(\.[\p{L}\p{N}_-]+)*""")
    private val DASHED = Regex("""(\d{2})-([A-Za-z]{3})-(\d{4})""")

    private fun site(s: String?): String? = s?.trim()?.lowercase()?.replace(SCHEME, "")?.replace(TAIL, "")?.trimStart('.')?.ifEmpty { null }
    private fun date(s: String?): Instant? {
        val t = s?.trim()?.ifEmpty { null } ?: return null
        t.toDoubleOrNull()?.let { n -> return if (n > 0) Instant.ofEpochMilli((if (n > 1e11) n else n * 1000).toLong()) else null }
        return runCatching { OffsetDateTime.parse(t).toInstant() }.getOrNull()
            ?: runCatching { LocalDate.parse(t).atStartOfDay(ZoneOffset.UTC).toInstant() }.getOrNull()
            ?: runCatching { Instant.from(DateTimeFormatter.RFC_1123_DATE_TIME.parse(t.replace(DASHED, "$1 $2 $3"))) }.getOrNull()
    }
    private fun made(c: Map<Field, String>): Cookie? {
        val name = c[Field.title].orEmpty().trim(); val value = c[Field.value].orEmpty().trim()
        // Перевод строки или «;» внутри значения подделал бы заголовок
        if (!NAME.matches(name) || value.any { it == ';' || it.code < 32 || it.code == 127 }) return null
        return Cookie(name, value, site(c[Field.domain]), c[Field.path].orEmpty().trim().ifEmpty { "/" }, date(c[Field.expires]))
    }

    /** «Host raw», «expirationDate» и «Domain» — у каждого расширения свои названия одного и того же */
    private fun field(s: String): Field? = when (s.lowercase().removeSuffix("raw").filter { it in 'a'..'z' }) {
        "name", "key" -> Field.title
        "value", "content" -> Field.value
        "domain", "host", "url" -> Field.domain
        "path" -> Field.path
        "expires", "expiration", "expirationdate", "expiry", "expiresmaxage" -> Field.expires
        else -> null
    }

    private fun fromJSON(text: String): List<Cookie>? {
        val data = runCatching { Json.parseToJsonElement(text) }.getOrNull()
        // «sid=a» разборщик тоже принимает — за одно слово
        if (data == null || data is JsonPrimitive) return null
        val inner = (data as? JsonObject)?.get("cookies")
        val list = data as? JsonArray ?: inner as? JsonArray
            ?: return (inner as? JsonObject ?: data as JsonObject).mapNotNull { (k, v) -> (v as? JsonPrimitive)?.takeIf { it.isString }?.let { made(mapOf(Field.title to k, Field.value to it.content)) } }
        return list.mapNotNull { item ->
            val cells = mutableMapOf<Field, String>()
            for ((k, v) in item as? JsonObject ?: return@mapNotNull null) if (v is JsonPrimitive && v !is JsonNull) field(k)?.let { cells.putIfAbsent(it, v.content) }
            made(cells)
        }
    }
    /** Строка cookies.txt: сайт, поддомены, путь, https, срок, имя, значение. Вместо табуляции после копирования бывают пробелы */
    private fun netscape(line: String): Cookie? {
        val row = if (line.startsWith("#HttpOnly_", true)) line.drop(10) else line
        val c = if ('\t' in row) row.split('\t') else row.split(' ').filter { it.isNotEmpty() }
        if (c.size < 6 || !flag(c[1]) || !flag(c[3]) || c[4].toDoubleOrNull() == null) return null
        return made(mapOf(Field.title to c[5], Field.value to c.drop(6).joinToString(" "), Field.domain to c[0], Field.path to c[2], Field.expires to c[4]))
    }
    private fun flag(s: String) = s.lowercase() in listOf("true", "false")

    /** Столбцы строки; разделитель внутри кавычек — часть значения */
    private fun cells(line: String, by: Char): List<String> {
        val out = mutableListOf(StringBuilder())
        var quoted = false
        var i = 0
        while (i < line.length) {
            val c = line[i]
            if (c == '"' && quoted && line.getOrNull(i + 1) == '"') { out.last().append('"'); i++ }
            else if (c == '"' && (quoted || out.last().isBlank())) quoted = !quoted
            else if (c == by && !quoted) out += StringBuilder()
            else out.last().append(c)
            i++
        }
        return out.map { it.toString().trim() }
    }
    /** Таблица из инструментов разработчика или CSV. Без шапки порядок столбцов — как в Chrome */
    private fun fromTable(lines: List<String>): List<Cookie> {
        for (by in "\t,;|") {
            val head = cells(lines[0], by).map(::field)
            if (Field.title !in head || Field.value !in head) continue
            return lines.drop(1).mapNotNull { l -> made(buildMap { for ((f, v) in head.zip(cells(l, by))) if (f != null) put(f, v) }) }
        }
        return lines.mapNotNull { l ->
            val c = cells(l, '\t')
            if (c.size < 3 || !SITE.matches(c[2])) null
            else made(mapOf(Field.title to c[0], Field.value to c[1], Field.domain to c[2], Field.path to c.getOrElse(3) { "" }, Field.expires to c.getOrElse(4) { "" }))
        }
    }
    private fun pair(s: String): Pair<String, String>? = s.indexOf('=').takeIf { it > 0 }?.let { s.take(it).trim() to s.drop(it + 1).trim() }
    private fun fromSetCookie(line: String): Cookie? {
        val parts = line.substringAfter(':').split(';').filter { it.isNotEmpty() }
        val (name, value) = parts.firstOrNull()?.let(::pair) ?: return null
        // Названное дважды — первое
        val own = parts.drop(1).mapNotNull(::pair).reversed().associate { (k, v) -> k.lowercase() to v }
        return made(mapOf(Field.title to name, Field.value to value, Field.domain to own["domain"].orEmpty(), Field.path to own["path"].orEmpty(), Field.expires to own["expires"].orEmpty()))
    }

    /** Все cookie из текста, в каком бы виде их ни выгрузили */
    fun read(text: String): List<Cookie> {
        val clean = text.removePrefix("\uFEFF").trim()
        if (clean.isEmpty()) return emptyList()
        fromJSON(clean)?.let { return it }
        val lines = clean.lines().filter { it.isNotBlank() }
        val file = lines.filter { !it.startsWith("#") || it.startsWith("#httponly_", true) }.mapNotNull(::netscape)
        if (file.isNotEmpty()) return file
        val set = lines.filter { it.startsWith("set-cookie:", true) }
        if (set.isNotEmpty()) return set.mapNotNull(::fromSetCookie)
        return fromTable(lines).ifEmpty {
            (if (clean.startsWith("cookie:", true)) clean.drop(7) else clean).split(';', '\n', '\r').mapNotNull { p -> pair(p)?.let { made(mapOf(Field.title to it.first, Field.value to it.second)) } }
        }
    }

    /** Отправил бы браузер cookie этого домена на адрес из правила: `films.example`, `*.films.example`, `films.example:8080` */
    private fun suits(domain: String, rule: String): Boolean {
        val host = rule.removePrefix("*.").substringBefore(':')
        // Домен из одного слова («com») не может быть общим для сайтов
        return domain == host || domain == "www.$host" || ('.' in domain && host.endsWith(".$domain")) || (rule.startsWith("*.") && domain.endsWith(".$host"))
    }

    /** Только нужное этому сайту. У зеркал cookie разные, смешивать их нельзя: берутся те, которых больше. Нечего взять — CookieError */
    fun take(all: List<Cookie>, hosts: List<String>, now: Instant = Instant.now()): CookieTaken {
        if (all.isEmpty()) throw CookieError(CookieProblem.none)
        fun alive(c: Cookie) = c.expires == null || c.expires > now
        val best = hosts.map { host -> host to all.filter { it.domain != null && suits(it.domain, host) } }.filter { it.second.isNotEmpty() }.maxByOrNull { it.second.count(::alive) }
        val list = best?.second ?: all.filter { it.domain == null }
        if (list.isEmpty()) throw CookieError(CookieProblem.alien)
        val good = list.filter(::alive)
        if (good.isEmpty()) throw CookieError(CookieProblem.stale)
        // Одно имя дважды: ближе к сайту та, у которой точнее домен, потом путь
        fun near(c: Cookie) = (c.domain?.length ?: 0) * 1000 + c.path.length
        val taken = LinkedHashMap<String, Cookie>()
        for (c in good) if (taken[c.name].let { it == null || near(c) >= near(it) }) taken[c.name] = c
        return CookieTaken(taken.values.joinToString("; ") { "${it.name}=${it.value}" }, taken.keys.toList(), best?.first?.removePrefix("*."), taken.values.mapNotNull { it.expires }.maxOrNull(), list.size - good.size)
    }
}
