package rest.daly.cinema.core

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.descriptors.buildClassSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonDecoder
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.serializer

// Приложение обновляется реже сервера, поэтому разбор терпимый: незнакомое значение перечисления становится запасным,
// сломанный элемент списка пропускается, пропавший список — пустой.

/** Перечисление, которое не роняет разбор на новом значении сервера */
abstract class LenientEnum<E : Enum<E>>(private val all: List<E>, private val fallback: E, private val raw: (E) -> String = { it.name }) : KSerializer<E> {
    // Строка, а не перечисление: иначе Json сам решал бы, что делать с незнакомым
    override val descriptor: SerialDescriptor = PrimitiveSerialDescriptor(fallback.javaClass.name, PrimitiveKind.STRING)
    override fun deserialize(decoder: Decoder): E = decoder.decodeString().let { s -> all.firstOrNull { raw(it) == s } ?: fallback }
    override fun serialize(encoder: Encoder, value: E) = encoder.encodeString(raw(value))
}

/** Список в моделях: элемент, который не разобрался, пропускается, а не портит весь ответ */
typealias Lossy<T> = @Serializable(LossyList::class) List<T>

class LossyList<T>(private val of: KSerializer<T>) : KSerializer<List<T>> {
    private val plain = ListSerializer(of)
    override val descriptor: SerialDescriptor = plain.descriptor
    override fun serialize(encoder: Encoder, value: List<T>) = plain.serialize(encoder, value)
    override fun deserialize(decoder: Decoder): List<T> {
        val d = decoder as? JsonDecoder ?: return plain.deserialize(decoder)
        val all = d.decodeJsonElement() as? JsonArray ?: throw SerializationException("not a list")
        return buildList { for (e in all) try { add(d.json.decodeFromJsonElement(of, e)) } catch (_: IllegalArgumentException) {} }
    }
}

/** Модель, которую собирают из объекта руками: вид одного поля зависит от другого. Обратно на сервер такие не уходят */
abstract class Reader<T>(name: String, private val read: (JsonObject) -> T) : KSerializer<T> {
    override val descriptor: SerialDescriptor = buildClassSerialDescriptor("rest.daly.cinema.core.$name")
    override fun deserialize(decoder: Decoder): T = read((decoder as JsonDecoder).decodeJsonElement() as? JsonObject ?: throw SerializationException("not an object"))
    override fun serialize(encoder: Encoder, value: T): Unit = throw SerializationException("read only")
}
internal fun JsonObject.at(key: String): JsonElement? = get(key)?.takeIf { it !is JsonNull }
internal inline fun <reified T : Any> JsonObject.must(key: String): T = maybe(key) ?: throw SerializationException("no $key")
internal inline fun <reified T : Any> JsonObject.maybe(key: String): T? = at(key)?.let { Wire.json.decodeFromJsonElement<T>(it) }
/** Украшение страницы: сломанное — всё равно что нет */
internal inline fun <reified T : Any> JsonObject.soft(key: String): T? = try { maybe<T>(key) } catch (_: IllegalArgumentException) { null }
internal inline fun <reified T> JsonObject.rows(key: String): List<T> = at(key)?.let { Wire.json.decodeFromJsonElement(LossyList(serializer<T>()), it) } ?: emptyList()
internal inline fun <reified T> JsonObject.softRows(key: String): List<T> = try { rows(key) } catch (_: IllegalArgumentException) { emptyList() }
