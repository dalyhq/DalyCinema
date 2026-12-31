package rest.daly.cinema.core

import java.time.OffsetDateTime
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.roundToLong
import kotlin.random.Random
import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.JsonDecoder
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

// «Смотреть вместе»: часы, место и догоняющая скорость. Перенос apps/web/app/utils/together.ts:
// числа и порядок решений те же, иначе приложение и сайт в одной комнате вели бы себя по-разному.

/** Время сервера в миллисекундах: строкой или числом */
@Serializable(ServerTime.Raw::class) data class ServerTime(val ms: Double) {
    companion object {
        operator fun invoke(s: String): ServerTime? = runCatching { OffsetDateTime.parse(s).toInstant() }.getOrNull()?.let { ServerTime(it.epochSecond * 1000.0 + (it.nano / 1e6).roundToLong()) }
    }
    object Raw : KSerializer<ServerTime> {
        override val descriptor = PrimitiveSerialDescriptor("ServerTime", PrimitiveKind.STRING)
        override fun deserialize(decoder: Decoder): ServerTime {
            val s = (decoder as? JsonDecoder)?.decodeJsonElement()?.jsonPrimitive?.content ?: decoder.decodeString()
            return s.toDoubleOrNull()?.let(::ServerTime) ?: ServerTime(s) ?: throw SerializationException("bad time")
        }
        override fun serialize(encoder: Encoder, value: ServerTime) = encoder.encodeDouble(value.ms)
    }
}

@Serializable(RoomState.Raw::class) enum class RoomState { playing, paused; object Raw : LenientEnum<RoomState>(entries, paused) }

@Serializable data class RoomPerson(val id: String, val name: String, val avatarUrl: String? = null, val ready: Boolean)

@Serializable data class Room(
    val id: String,
    val title: TitleCard,
    val episode: Episode? = null,
    val host: Host,
    val people: List<RoomPerson>,
    val state: RoomState,
    val positionMs: Double,
    /** Время сервера, на которое верна позиция */
    val at: ServerTime,
    /** Озвучка, выбранная для всех */
    val audio: Sound? = null,
    /** Скорость на всех и кто её выбрал */
    val rate: Double? = null,
    val rateBy: String? = null,
) {
    @Serializable data class Host(val id: String, val name: String)
    @Serializable data class Sound(val id: String, val lang: String? = null, val studio: String? = null, val dubType: DubType, val by: String) {
        /** Та же озвучка в другой версии или серии; ничего похожего — пусто */
        fun same(tracks: List<AudioTrack>): AudioTrack? =
            tracks.firstOrNull { it.id == id }
                ?: tracks.firstOrNull { it.lang == lang && !studio.isNullOrEmpty() && it.studio == studio }
                ?: tracks.firstOrNull { it.lang == lang && it.dubType == dubType }
                ?: tracks.firstOrNull { it.lang == lang }
    }

    val speed: Double get() = rate ?: 1.0

    /** Где сейчас должно быть видео */
    fun position(serverNow: Double, durationMs: Double = Double.POSITIVE_INFINITY): Double {
        val gone = if (state == RoomState.playing) maxOf(0.0, serverNow - at.ms) * speed else 0.0
        return minOf(maxOf(positionMs + gone, 0.0), durationMs)
    }
    /** Кого ждём: имена тех, у кого ещё не загрузилось */
    fun waits(me: String?): List<String> = if (state == RoomState.paused) people.filter { !it.ready && it.id != me }.map { it.name } else emptyList()
    /** Кто пришёл с прошлого состояния комнаты */
    fun joined(was: Room): List<String> = people.filter { p -> was.people.none { it.id == p.id } }.map { it.name }
}

/** Разница часов с сервером. Верим самому быстрому ответу: у него меньше всего неизвестного в пути */
class ServerClock {
    private data class Sample(val rtt: Double, val diff: Double)
    private var samples = emptyList<Sample>()
    val known: Boolean get() = samples.isNotEmpty()
    fun pong(sent: Double, now: Double, got: Double) {
        if (!now.isFinite() || got < sent) return
        samples = (samples + Sample(got - sent, now - (sent + got) / 2)).takeLast(8)
    }
    /** Который час на сервере */
    fun now(local: Double): Double = local + (samples.minByOrNull { it.rtt }?.diff ?: 0.0)
}

/**
 * Держит видео рядом с комнатой. Расхождение — своё место минус место комнаты: больше нуля — убежали вперёд.
 * Считает в обычном времени: при скорости 2× расхождение вдвое меньше, а скорость и перемотка умножаются на неё
 */
class Keeper {
    companion object {
        /** Больше — перематываем: скоростью догоняли бы дольше десяти секунд */
        const val farMs = 250.0
        /** С этого расхождения начинаем догонять и на этом останавливаемся */
        private const val startMs = 60.0
        private const val stopMs = 20.0
        private const val maxRate = 0.03
        /** После перемотки кадру нужно время: сразу мерить и перематывать снова нельзя */
        private const val settleMs = 500.0
        private const val againMs = 3000.0
    }

    /** Перемотка сама занимает время: сколько прибавлять, чтобы попасть в точку */
    private var lead = 0.0
    private var seekAt = Double.NEGATIVE_INFINITY
    private var learn = false
    private var chasing = false
    /** Узнали задержку перемотки — один раз поправляемся сразу, не дожидаясь `againMs` */
    private var again = false

    /** seek — на сколько перемотать от места комнаты */
    data class Step(val rate: Double = 1.0, val seek: Double? = null)

    fun next(drift: Double, now: Double): Step {
        val since = now - seekAt
        if (since < settleMs) return Step()
        if (learn) {
            learn = false
            if (abs(drift) < 1500) lead = (lead - drift).coerceIn(0.0, 600.0)
        }
        val far = abs(drift)
        val fresh = since > againMs
        if (far > farMs && (fresh || again)) {
            again = fresh
            seekAt = now
            learn = true
            chasing = false
            return Step(seek = lead)
        }
        chasing = far > (if (chasing) stopMs else startMs)
        // Вблизи скорость возвращается к обычной плавно, чтобы не проскочить
        return Step(rate = if (chasing) 1 - (drift / 3000).coerceIn(-maxRate, maxRate) else 1.0)
    }
    /** Только что перемотали сами: человек или комната */
    fun moved(now: Double) { seekAt = now; learn = false; chasing = false; again = true }
}

object Reconnect {
    /** Пауза перед новой попыткой связи: 0,5 с, 1, 2… до 8; разброс — чтобы после сбоя не вернулись все разом */
    fun delayMs(n: Int, random: Double = Random.nextDouble()): Double = minOf(8000.0, 500 * 2.0.pow(n)) * (0.75 + random / 2)
}

/** Перемотали мимо нас: пульт, шторка, окошко «картинки в картинке». Своих перемоток здесь быть не должно */
class JumpWatch {
    private data class Last(val ms: Double, val at: Double)
    private var last: Last? = null
    fun reset() { last = null }
    fun jumped(ms: Double, now: Double, playing: Boolean, rate: Double = 1.0): Boolean {
        val was = last
        last = Last(ms, now)
        // Долго не смотрели: приложение спало, судить не по чему
        if (was == null || now - was.at >= 1000) return false
        return abs(ms - was.ms - (if (playing) (now - was.at) * rate else 0.0)) > 1500
    }
}

// Сообщения

sealed interface RoomSay {
    data class Play(val ms: Double) : RoomSay
    data class Pause(val ms: Double) : RoomSay
    data class Seek(val ms: Double) : RoomSay
    data class Ready(val on: Boolean) : RoomSay
    data class Episode(val id: String) : RoomSay
    data class Audio(val id: String) : RoomSay
    data class Rate(val rate: Double) : RoomSay
    data class Chat(val s: String) : RoomSay
    data class React(val emoji: String) : RoomSay
    data class Ping(val t: Double) : RoomSay
    /** Середина, ширина и поворот. Поворота нет — человек не поворачивал */
    data class Spot(val x: Double, val y: Double, val size: Double, val angle: Double? = null) {
        internal val fields get() = listOfNotNull("x" to x, "y" to y, "size" to size, angle?.let { "angle" to it }).toTypedArray()
    }
    data class Sticker(val id: String, val at: Spot) : RoomSay
    data class Gif(val sticker: rest.daly.cinema.core.Sticker, val at: Spot) : RoomSay

    val json: JsonObject get() = when (this) {
        // Сервер ждёт целые миллисекунды
        is Play -> body("type" to "play", "positionMs" to ms.roundToLong())
        is Pause -> body("type" to "pause", "positionMs" to ms.roundToLong())
        is Seek -> body("type" to "seek", "positionMs" to ms.roundToLong())
        is Ready -> body("type" to "ready", "ready" to on)
        is Episode -> body("type" to "episode", "episodeId" to id)
        is Audio -> body("type" to "audio", "audioTrackId" to id)
        is Rate -> body("type" to "rate", "rate" to rate)
        is Chat -> body("type" to "chat", "text" to s)
        is React -> body("type" to "react", "emoji" to emoji)
        is Ping -> body("type" to "ping", "t" to t.roundToLong())
        is Sticker -> body("type" to "sticker", "sticker" to id, *at.fields)
        is Gif -> body("type" to "gif", "gif" to listOfNotNull("url" to (sticker.imageUrl ?: ""), "name" to sticker.name, "width" to sticker.width, "height" to sticker.height, sticker.clipUrl?.let { "clip" to it }, sticker.voice?.let { "voice" to it }).toMap(), *at.fields)
    }
    /** То, что уходит в сокет */
    val text: String get() = json.toString()
}

@Serializable(RoomHear.Raw::class) sealed interface RoomHear {
    data class Room(val room: rest.daly.cinema.core.Room) : RoomHear
    data class Pong(val t: Double, val now: ServerTime) : RoomHear
    /** Новые сообщения, а сразу после подключения — все прежние */
    data class Chat(val messages: List<RoomLine>) : RoomHear
    data class React(val by: String, val emoji: String) : RoomHear
    data class Sticker(val thrown: StickerThrow) : RoomHear
    /** Писали слишком часто: текст не отправлен */
    data class Hush(val text: String) : RoomHear
    /** Сервер новее приложения */
    data object Unknown : RoomHear

    object Raw : Reader<RoomHear>("RoomHear", { o ->
        when (o.must<String>("type")) {
            "room" -> Room(o.must("room"))
            "pong" -> Pong(o.must("t"), o.must("now"))
            "chat" -> Chat(o.must("messages"))
            "react" -> React(o.must("by"), o.must("emoji"))
            "sticker" -> Sticker(Wire.json.decodeFromJsonElement(o))
            "hush" -> Hush(o.must("text"))
            else -> Unknown
        }
    })
}

// Приглашение

/** Ссылка та же, что даёт сайт: у кого нет приложения, посмотрит в браузере */
object Invite {
    const val scheme = "dalycinema"
    private val UUID = Regex("[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}")

    fun link(room: rest.daly.cinema.core.Room, base: HttpUrl): HttpUrl =
        base.newBuilder().addPathSegment("watch").addPathSegment(room.title.id).addQueryParameter("room", room.id).build()

    sealed interface Found {
        data class Room(val id: String) : Found
        data object OtherServer : Found
    }
    /** null — это не приглашение. `dalycinema://watch/…?room=…` адреса сервера не несёт: комната — на своём */
    fun parse(text: String, base: HttpUrl?): Found? {
        val s = text.trim()
        val own = s.startsWith("$scheme://", ignoreCase = true)
        // Чужие схемы HttpUrl не разбирает, а устроена наша ссылка так же
        val url = (if (own) "http" + s.drop(scheme.length) else s).toHttpUrlOrNull() ?: return null
        val id = url.queryParameter("room")?.takeIf(UUID::matches) ?: return null
        if (own) return Found.Room(id)
        if (!url.encodedPath.startsWith("/watch/")) return null
        // Порт по умолчанию — не порт: http и https одного сервера — один и тот же сервер
        fun port(u: HttpUrl) = u.port.takeIf { it != HttpUrl.defaultPort(u.scheme) }
        return if (base != null && url.host == base.host && port(url) == port(base)) Found.Room(id) else Found.OtherServer
    }
}
