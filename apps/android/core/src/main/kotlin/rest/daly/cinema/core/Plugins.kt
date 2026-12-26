package rest.daly.cinema.core

import java.time.Duration
import java.time.Instant
import kotlin.math.abs
import kotlin.math.floor
import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonDecoder
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.doubleOrNull

// Плагины глазами человека: пункты меню, страницы из готовых блоков, свои аккаунты. Контракт — apps/web/app/api/types.ts.

@Serializable(PluginValue.Raw::class) sealed interface PluginValue {
    data class Text(val value: String) : PluginValue
    data class Number(val value: Double) : PluginValue
    data class Flag(val value: Boolean) : PluginValue
    data class Many(val value: List<String>) : PluginValue

    /** Как значение стоит в поле: число — текстом, список — строками */
    val shown: String get() = when (this) {
        is Text -> value
        is Number -> if (value == floor(value) && abs(value) < 1e15) value.toLong().toString() else value.toString()
        is Flag -> value.toString()
        is Many -> value.joinToString("\n")
    }
    val json: JsonElement get() = when (this) {
        is Text -> JsonPrimitive(value)
        is Number -> if (value == floor(value) && abs(value) < 1e15) JsonPrimitive(value.toLong()) else JsonPrimitive(value)
        is Flag -> JsonPrimitive(value)
        is Many -> JsonArray(value.map(::JsonPrimitive))
    }

    object Raw : KSerializer<PluginValue> {
        override val descriptor = JsonElement.serializer().descriptor
        override fun serialize(encoder: Encoder, value: PluginValue) = encoder.encodeSerializableValue(JsonElement.serializer(), value.json)
        override fun deserialize(decoder: Decoder): PluginValue {
            val d = decoder as JsonDecoder
            return when (val e = d.decodeJsonElement()) {
                is JsonArray -> Many(d.json.decodeFromJsonElement(ListSerializer(String.serializer()), e))
                is JsonPrimitive -> if (e.isString) Text(e.content) else e.booleanOrNull?.let(::Flag) ?: e.doubleOrNull?.let(::Number) ?: throw SerializationException("bad value $e")
                is JsonObject -> throw SerializationException("bad value")
            }
        }
    }
}

@Serializable data class PluginSetting(
    val key: String,
    val label: String,
    /** Незнакомый вид поля показываем строкой */
    val kind: String,
    val note: String? = null,
    val options: Lossy<Option>? = null,
    val default: PluginValue? = null,
    val required: Boolean? = null,
    val min: Double? = null,
    val max: Double? = null,
    val many: Boolean? = null,
    val `when`: When? = null,
) {
    @Serializable data class Option(val value: String, val label: String)
    @Serializable data class When(val key: String, val `is`: PluginValue)
    val id get() = key
}

/** Поля формы и то, что из них уйдёт на сервер. Правка — новая форма: `form.put(key, value)` */
data class PluginForm(val fields: List<PluginSetting>, val values: Map<String, PluginValue>, private val was: Map<String, PluginValue>) {
    fun put(key: String, value: PluginValue): PluginForm = copy(values = values + (key to value))

    /** Поля, которые сейчас уместны: условие смотрит на выбранное в форме */
    val shown: List<PluginSetting> get() = fields.filter { f ->
        val other = fields.firstOrNull { it.key == f.`when`?.key }
        val now = values[f.`when`?.key]
        if (f.`when` == null || other == null || now == null) true
        else (if (now.shown.isBlank()) other.default ?: now else now).shown == f.`when`.`is`.shown
    }
    /** Первое, что мешает отправить; `kept` — секреты, которые уже сохранены */
    fun issue(f: PluginSetting, kept: List<String> = emptyList()): String? {
        val text = values[f.key]?.shown?.trim().orEmpty()
        if (text.isEmpty()) return if (f.required == true && f.default == null && f.key !in kept) L("Заполните поле") else null
        if (f.kind != "number") return null
        val n = number(text) ?: return L("Здесь нужно число")
        return if (f.min != null && n < f.min) L("Не меньше %@", PluginValue.Number(f.min).shown) else if (f.max != null && n > f.max) L("Не больше %@", PluginValue.Number(f.max).shown) else null
    }
    private fun sent(f: PluginSetting): JsonElement {
        val v = values[f.key] ?: PluginValue.Text("")
        val text = v.shown.trim()
        return when {
            f.kind == "number" -> number(text)?.let(PluginValue::Number) ?: PluginValue.Text("")
            f.kind == "list" && text.isNotEmpty() -> PluginValue.Many(text.lines().map { it.trim() }.filter { it.isNotEmpty() })
            f.kind == "switch" || f.kind == "choice" -> v
            else -> PluginValue.Text(text)
        }.json
    }
    /** Вся форма: так её ждёт страница плагина */
    val all: JsonObject get() = JsonObject(shown.associate { it.key to sent(it) })
    /** Только изменённое: пустая строка убирает сохранённое */
    val changes: JsonObject get() = JsonObject(shown.filter { values[it.key] != was[it.key] }.associate { it.key to sent(it) })

    companion object {
        operator fun invoke(fields: List<PluginSetting>, saved: Map<String, PluginValue> = emptyMap()): PluginForm {
            val values = fields.associate { f ->
                f.key to when (f.kind) {
                    "switch" -> saved[f.key] ?: f.default ?: PluginValue.Flag(false)
                    "choice" -> saved[f.key] ?: f.default ?: if (f.many == true) PluginValue.Many(emptyList()) else PluginValue.Text("")
                    // Сохранённый секрет сервер не отдаёт; у остальных значение по умолчанию — подсказка в пустом поле
                    "secret" -> PluginValue.Text("")
                    else -> PluginValue.Text(saved[f.key]?.shown.orEmpty())
                }
            }
            return PluginForm(fields, values, values)
        }
        /** «2,5» пишут не реже, чем «2.5» */
        private fun number(s: String): Double? = s.replace(',', '.').toDoubleOrNull()?.takeIf { it.isFinite() }
    }
}

// Меню

@Serializable data class PluginAction(val pluginId: String, val plugin: String, val key: String, val label: String, val icon: String? = null, val confirm: String? = null) {
    val id get() = "$pluginId/$key"
    val symbol get() = symbol(icon)
    companion object {
        /** Имена — как у значков Apple: по ним экран берёт свой рисунок */
        fun symbol(name: String?): String = when (name) {
            "refresh" -> "arrow.clockwise"
            "link" -> "arrow.up.right"
            "download" -> "arrow.down.circle"
            "star" -> "star"
            "bell" -> "bell"
            "trash" -> "trash"
            else -> "puzzlepiece.extension"
        }
    }
}
@Serializable data class PluginDone(val message: String? = null, val link: String? = null, val refresh: Boolean? = null)

// Страницы

@Serializable data class PluginDoor(val pluginId: String, val plugin: String, val title: String, val icon: String? = null, val audience: String) { val id get() = pluginId }
@Serializable data class PluginPage(val title: String, val blocks: Lossy<PluginBlock> = emptyList(), val message: String? = null, val refreshMs: Int? = null)
@Serializable data class PluginSection(val pluginId: String, val plugin: String, val icon: String? = null, val title: String, val blocks: Lossy<PluginBlock> = emptyList()) { val id get() = pluginId }

@Serializable data class PluginStat(val label: String, val value: String, val note: String? = null)
@Serializable data class PluginPress(val label: String, val path: String, val icon: String? = null, val confirm: String? = null)
/** path — место внутри страницы плагина, link — ссылка наружу */
@Serializable data class PluginLine(val title: String, val note: String? = null, val path: String? = null, val link: String? = null, val buttons: Lossy<PluginPress>? = null)
@Serializable data class PluginTab(val title: String, val path: String)
@Serializable data class PluginPoint(val label: String, val value: Double)

/** Из чего собрана страница. Чего приложение ещё не знает, того на странице просто нет */
@Serializable(PluginBlock.Raw::class) sealed interface PluginBlock {
    data class Heading(val text: String) : PluginBlock
    data class Text(val text: String) : PluginBlock
    data object Divider : PluginBlock
    data class Stats(val items: List<PluginStat>) : PluginBlock
    data class Table(val columns: List<String>, val rows: List<List<String>>) : PluginBlock
    data class Lines(val items: List<PluginLine>) : PluginBlock
    data class Cards(val title: String?, val items: List<TitleCard>) : PluginBlock
    data class Form(val path: String, val fields: List<PluginSetting>, val submit: String) : PluginBlock
    data class Button(val press: PluginPress) : PluginBlock
    data class Chart(val title: String, val unit: String?, val points: List<PluginPoint>) : PluginBlock
    data class Image(val url: String, val note: String?) : PluginBlock
    data class Progress(val label: String, val value: Double, val max: Double, val note: String?) : PluginBlock
    data class Tabs(val items: List<PluginTab>, val current: String) : PluginBlock
    data class Search(val path: String, val value: String, val label: String?) : PluginBlock
    data class Pager(val path: String, val page: Int, val pages: Int, val q: String) : PluginBlock
    data object Unknown : PluginBlock

    object Raw : Reader<PluginBlock>("PluginBlock", { o -> try { known(o) } catch (_: IllegalArgumentException) { Unknown } })
    companion object {
        private fun known(o: JsonObject): PluginBlock = when (o.must<String>("kind")) {
            "heading" -> Heading(o.must("text"))
            "text" -> Text(o.must("text"))
            "divider" -> Divider
            "stats" -> Stats(o.rows("items"))
            "table" -> Table(o.rows("columns"), o.rows("rows"))
            "list" -> Lines(o.rows("items"))
            "cards" -> Cards(o.maybe("title"), o.rows("items"))
            "form" -> Form(o.must("path"), o.rows("fields"), o.must("submit"))
            "button" -> Button(PluginPress(o.must("label"), o.must("path"), confirm = o.maybe("confirm")))
            "chart" -> Chart(o.must("title"), o.maybe("unit"), o.rows("points"))
            "image" -> Image(o.must("url"), o.maybe("note"))
            "progress" -> Progress(o.must("label"), o.must("value"), o.must("max"), o.maybe("note"))
            "tabs" -> Tabs(o.rows("items"), o.must("current"))
            "search" -> Search(o.must("path"), o.maybe("value") ?: "", o.maybe("label"))
            "pager" -> Pager(o.must("path"), o.must("page"), o.must("pages"), o.maybe("q") ?: "")
            else -> Unknown
        }
    }
}

/** Место внутри страницы: путь, что ищут, какая по счёту страница */
data class PluginPlace(val path: String = "", val q: String? = null, val page: Int? = null)

// Свои аккаунты

@Serializable data class PluginLogin(val kind: String, val label: String? = null, val note: String? = null, val hosts: Lossy<String>? = null) {
    companion object {
        /** Способы, которые приложение умеет показать */
        val known = listOf("password", "cookie", "token", "oauth")
    }
}
@Serializable data class PluginSignIn(val ways: Lossy<PluginLogin> = emptyList()) {
    val shown get() = ways.filter { it.kind in PluginLogin.known }
}
/** state: none, connected, login */
@Serializable data class PluginAccount(val way: String? = null, val login: String? = null, val userAgent: String? = null, val state: String, val error: String? = null, val endsAt: Date? = null)
@Serializable data class MyPlugin(
    val id: String,
    val key: String? = null,
    /** Свой: человек поставил его сам, и работает он только у него. Сервер постарше ни о своих, ни о версиях не знает */
    val own: Boolean? = null,
    val enabled: Boolean? = null,
    val version: String? = null,
    /** Версия новее из каталога: её человек ставит сам */
    val update: String? = null,
    /** Свой плагин ходит через общего домашнего агента; commonAgent — такой есть и на связи */
    val viaAgent: Boolean? = null,
    val commonAgent: Boolean? = null,
    /** Без своего входа или настроек у человека не заработает */
    val needsAccount: Boolean? = null,
    val name: String,
    val icon: String? = null,
    val site: String? = null,
    val hosts: Lossy<String> = emptyList(),
    val settings: Lossy<PluginSetting> = emptyList(),
    val values: Map<String, PluginValue> = emptyMap(),
    val hasSecrets: Lossy<String> = emptyList(),
    val signIn: PluginSignIn? = null,
    val noOauth: Boolean? = null,
    val account: PluginAccount,
    val shared: Boolean = false,
    /** Рассказывать ли о просмотре; null — плагин не просит */
    val watching: Boolean? = null,
    val ownAgent: Boolean = false,
    val hasAgent: Boolean = false,
) {
    enum class Mood { none, connected, login, soon, shared, free, off }
    fun mood(now: Instant = Instant.now()): Mood = when {
        enabled == false -> Mood.off
        account.state == "login" -> Mood.login
        // За три дня до конца уже пора предупредить
        account.state == "connected" -> if (account.endsAt != null && Duration.between(now, account.endsAt) < Duration.ofDays(3)) Mood.soon else Mood.connected
        // Вводить нечего — и подключать нечего
        own == true -> if (needsAccount == true) Mood.none else Mood.free
        else -> if (shared) Mood.shared else Mood.none
    }
    /** Есть ли человеку что заполнить */
    val asks get() = signIn?.shown?.isNotEmpty() == true || settings.isNotEmpty()
}

// Каталог

@Serializable data class MyCatalog(val allowed: Boolean = false, val plugins: Lossy<Item> = emptyList()) {
    @Serializable data class Item(
        val key: String,
        val name: String,
        val description: String,
        val version: String,
        val icon: String? = null,
        val provides: Lossy<String>? = null,
        /** Какая версия стоит у самого человека */
        val installed: String? = null,
        /** Такой же уже работает для всех */
        val common: Boolean? = null,
    ) {
        val id get() = key
        val newer get() = installed != null && installed != version
        val can get() = provides.orEmpty().mapNotNull { word(it) }.joinToString(", ")
        private fun word(s: String): String? = when (s) {
            "indexer" -> L("раздачи")
            "subtitles" -> L("субтитры")
            "shelves" -> L("полки")
            "actions" -> L("пункты в\u00A0меню")
            "pages" -> L("своя страница")
            "watching" -> L("отметки о\u00A0просмотре")
            "section" -> L("блок у\u00A0фильма")
            "metadata" -> L("описания")
            else -> null
        }
    }
}
/** Плагин перед установкой: сервер уже проверил файл и говорит, куда он ходит и что читает */
@Serializable data class PluginOffer(
    val token: String,
    val name: String,
    val hosts: Lossy<String>? = null,
    val access: Lossy<String>? = null,
    val replaces: String? = null,
    val newHosts: Lossy<String>? = null,
    val newAccess: Lossy<String>? = null,
) {
    /** При обновлении спрашиваем, только если он захотел большего */
    val asks get() = replaces == null || !newHosts.isNullOrEmpty() || !newAccess.isNullOrEmpty()
    val rights: String get() {
        val update = replaces != null
        val sites = (if (update) newHosts else hosts).orEmpty()
        val reads = (if (update) newAccess else access).orEmpty()
        val names = sites.take(4).map { it.replace("*.", "") }.distinct().joinToString(", ")
        val where = when {
            sites.isEmpty() -> if (update) null else L("В\u00A0интернет не\u00A0ходит.")
            update -> L("Теперь будет ходить и\u00A0на\u00A0%@.", names)
            sites.size > 4 -> L("Ходит на\u00A0%@ и\u00A0ещё %@.", names, sites.size - 4)
            else -> L("Ходит на\u00A0%@.", names)
        }
        return listOfNotNull(where, if ("titles" in reads) L("Видит названия из\u00A0каталога сервера.") else null, if (update) null else L("Работать будет только у\u00A0вас.")).joinToString("\n")
    }
}
@Serializable data class PluginOAuthStart(val state: String, val url: String, val userCode: String? = null, val urlComplete: String? = null, val intervalMs: Int? = null)
