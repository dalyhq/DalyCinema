package rest.daly.cinema.core

import java.io.IOException
import java.net.ConnectException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import java.time.Instant
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLException
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.serializer
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener

/** Что пошло не так, уже словами для человека */
sealed class ApiError(message: String) : Exception(message) {
    class Unauthorized : ApiError(L("Нужно войти заново"))
    class Server(val status: Int, val code: String, message: String) : ApiError(message)
    class BadResponse : ApiError(L("Сервер ответил непонятно. Возможно, приложение или сервер пора обновить"))
    class Offline(why: String) : ApiError(why)

    /** Раздача отвечает, но медленно: скачанное не пропадает, и такой же запрос продолжит ждать */
    val isTorrentSlow get() = this is Server && code == "torrent_slow"
    /** Плагину нужен аккаунт самого человека */
    val isPluginAccount get() = this is Server && (code == "plugin_account" || code == "plugin_login")
    /** До сервера не дошло: нет связи или за него ответил прокси */
    val isUnreached get() = this is Offline || this is Server && status in 502..504
    val isNotFound get() = this is Server && status == 404
}

object Wire {
    /** Приложение обновляется реже сервера: незнакомое поле пропускаем, незнакомое значение перечисления — запасное */
    val json = Json { ignoreUnknownKeys = true; coerceInputValues = true; explicitNulls = false; isLenient = true; encodeDefaults = true }
}

/** RFC 3339 */
object InstantSerializer : KSerializer<Instant> {
    override val descriptor = PrimitiveSerialDescriptor("Instant", PrimitiveKind.STRING)
    override fun deserialize(decoder: Decoder): Instant =
        decoder.decodeString().let { s -> runCatching { java.time.OffsetDateTime.parse(s).toInstant() }.getOrElse { throw SerializationException("bad date $s") } }
    override fun serialize(encoder: Encoder, value: Instant) = encoder.encodeString(value.toString())
}

/** Тело запроса из пар: `body("name" to "Мира", "langs" to listOf("ru"), "email" to null)` */
fun body(vararg fields: Pair<String, Any?>): JsonObject = JsonObject(fields.associate { (k, v) -> k to element(v) })
private fun element(v: Any?): JsonElement = when (v) {
    null -> JsonNull
    is JsonElement -> v
    is String -> JsonPrimitive(v)
    is Number -> JsonPrimitive(v)
    is Boolean -> JsonPrimitive(v)
    is Map<*, *> -> JsonObject(v.entries.associate { (k, x) -> k.toString() to element(x) })
    is Iterable<*> -> JsonArray(v.map(::element))
    else -> error("не умею класть в JSON ${v::class}")
}

/** Двусторонняя связь: сообщения приходят потоком, пока не закроют */
class Socket(private val ws: WebSocket) {
    fun send(text: String): Boolean = ws.send(text)
    fun close() { ws.close(1000, null) }
}

class Api(val base: HttpUrl, val token: String? = null, val features: Features? = null, val http: OkHttpClient = client) {
    companion object {
        val client: OkHttpClient = OkHttpClient.Builder().connectTimeout(20, TimeUnit.SECONDS).readTimeout(20, TimeUnit.SECONDS).writeTimeout(60, TimeUnit.SECONDS).build()
        /** Ответы, которых ждут от чужих серверов и участников раздачи: до минуты с запасом */
        const val PATIENT = 75_000L
        private val JSON = "application/json".toMediaType()
        private val BYTES = "application/octet-stream".toMediaType()
        private val TMDB = Regex("""(https://image\.tmdb\.org/t/p/)(?:w(?:342|500|780|1280)|original)(/.+\.jpg)""")

        /** «cinema.local:8500» → сначала http, «cinema.example.com» → сначала https. Варианты по порядку попыток */
        fun candidates(input: String): List<HttpUrl> {
            val s = input.trim().trimEnd('/')
            if (s.isEmpty()) return emptyList()
            fun origin(x: String) = x.toHttpUrlOrNull()?.let { HttpUrl.Builder().scheme(it.scheme).host(it.host).port(it.port).build() }
            if (s.startsWith("http://", true) || s.startsWith("https://", true)) return listOfNotNull(origin(s))
            if ("://" in s) return emptyList()
            val name = s.substringBefore('/').substringBefore(':')
            val local = '.' !in name || name.endsWith(".local") || name.all { it.isDigit() || it == '.' }
            return (if (local) listOf("http://", "https://") else listOf("https://", "http://")).mapNotNull { origin(it + s) }
        }
    }

    fun with(token: String? = this.token, features: Features? = this.features) = Api(base, token, features, http)

    /** Адрес из ответа сервера: относительный путь или полный URL */
    fun resolve(path: String): HttpUrl? = base.resolve(path)

    /** Картинка не уже `width` точек экрана. Размер умеют выбирать свой сервер и TMDB; остальное — как есть */
    fun image(path: String?, width: Int): String? {
        val url = path?.let(::resolve) ?: return null
        // `q` меняется вместе со сжатием на сервере: адрес с прежним хранится год
        if (path.startsWith("/api/images/")) return url.newBuilder().addQueryParameter("w", width.toString()).addQueryParameter("q", "2").build().toString()
        val m = TMDB.matchEntire(path) ?: return url.toString()
        return m.groupValues[1] + (listOf(342, 500, 780, 1280).firstOrNull { it >= width }?.let { "w$it" } ?: "original") + m.groupValues[2]
    }
    /** Значок плагина. SVG рисует сервер */
    fun icon(path: String?): String? = path?.let(::resolve)?.let { if (path.startsWith("/api/")) it.newBuilder().addQueryParameter("png", "192").build() else it }?.toString()

    suspend inline fun <reified T> get(path: String, vararg query: Pair<String, Any?>, timeout: Long? = null): T = decode(raw("GET", path, query.toList(), timeout = timeout))
    suspend inline fun <reified T> send(method: String, path: String, body: JsonElement? = null, timeout: Long? = null): T = decode(raw(method, path, body = body, timeout = timeout))
    suspend fun call(method: String, path: String, body: JsonElement? = null) { raw(method, path, body = body) }
    /** Файл с сервера: картинка или звук за входом */
    suspend fun data(path: String): ByteArray = raw("GET", path)
    suspend inline fun <reified T> upload(path: String, file: ByteArray, vararg query: Pair<String, Any?>): T = decode(raw("POST", path, query.toList(), file = file, timeout = PATIENT))

    /** Первый вопрос серверу. Соединение изредка зависает, хотя сервер жив: ждём недолго и спрашиваем ещё раз */
    suspend inline fun <reified T> first(path: String): T = try { get(path, timeout = 6000) } catch (_: ApiError.Offline) { delay(400); get(path) }

    inline fun <reified T> decode(data: ByteArray): T = try { json.decodeFromString(serializer<T>(), data.decodeToString()) } catch (_: IllegalArgumentException) { throw ApiError.BadResponse() }
    @PublishedApi internal val json: Json get() = Wire.json

    fun request(method: String, path: String, query: List<Pair<String, Any?>> = emptyList(), body: RequestBody? = null): Request {
        val url = (resolve(path) ?: throw ApiError.BadResponse()).newBuilder().apply { query.forEach { (k, v) -> if (v != null) addQueryParameter(k, v.toString()) } }.build()
        val empty = if (method == "GET" || method == "HEAD") null else ByteArray(0).toRequestBody()
        return Request.Builder().url(url).method(method, body ?: empty).header("Accept", "application/json").header("Accept-Language", Lang.code)
            // Чужому адресу вход не показываем
            .apply { if (token != null && url.host == base.host && url.port == base.port) header("Authorization", "Bearer $token") }.build()
    }

    suspend fun raw(method: String, path: String, query: List<Pair<String, Any?>> = emptyList(), body: JsonElement? = null, file: ByteArray? = null, timeout: Long? = null): ByteArray {
        val r = request(method, path, query, body?.toString()?.toRequestBody(JSON) ?: file?.toRequestBody(BYTES))
        val c = if (timeout == null) http else http.newBuilder().readTimeout(timeout, TimeUnit.MILLISECONDS).callTimeout(timeout, TimeUnit.MILLISECONDS).build()
        return withContext(Dispatchers.IO) {
            val answer = try { c.newCall(r).await() } catch (e: ApiError) { Steps.api(method, path, 0); throw e }
            answer.use { a ->
                val data = try { a.body.bytes() } catch (e: IOException) { throw offline(e) }
                if (a.isSuccessful) return@use data
                Steps.api(method, path, a.code)
                throw refusal(a.code, path, data)
            }
        }
    }

    /** Живой ответ (SSE): имя события и его JSON. Перестали слушать — сервер бросает работу */
    fun events(path: String, vararg query: Pair<String, Any?>): Flow<Pair<String, String>> = callbackFlow {
        val r = request("GET", path, query.toList()).newBuilder().header("Accept", "text/event-stream").build()
        val call = http.newBuilder().readTimeout(PATIENT, TimeUnit.MILLISECONDS).build().newCall(r)
        // Читаем отдельно: чтение строки не прерывается само, а awaitClose должен оборвать связь сразу, как перестали слушать
        launch(Dispatchers.IO) {
            try {
                call.await().use { a ->
                    // Сервер постарше отвечает на незнакомый адрес страницей сайта
                    if (a.code != 200 || a.header("Content-Type")?.startsWith("text/event-stream") != true) throw ApiError.BadResponse()
                    val s = a.body.source()
                    var name = ""
                    while (true) {
                        val line = s.readUtf8Line() ?: break
                        if (line.startsWith("event:")) name = line.drop(6).trim()
                        if (line.startsWith("data:")) this@callbackFlow.send(name to line.drop(5).trim())
                    }
                }
                this@callbackFlow.close()
            } catch (e: IOException) { this@callbackFlow.close(if (call.isCanceled()) null else offline(e)) } catch (e: ApiError) { this@callbackFlow.close(e) }
        }
        awaitClose { call.cancel() }
    }

    /** Связь с комнатой или чатом. Поток кончается, когда связь закрыта; `open` получает сокет, как только она есть */
    fun socket(path: String, open: (Socket) -> Unit): Flow<String> = callbackFlow {
        val ws = http.newBuilder().readTimeout(0, TimeUnit.MILLISECONDS).pingInterval(20, TimeUnit.SECONDS).build().newWebSocket(request("GET", path), object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) = open(Socket(webSocket))
            override fun onMessage(webSocket: WebSocket, text: String) { trySend(text) }
            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) { webSocket.close(1000, null); close() }
            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                close(response?.let { ApiError.Server(it.code, "socket", L("Ошибка сервера (%@)", it.code)) } ?: offline(t))
            }
        })
        awaitClose { ws.cancel() }
    }
}

private suspend fun Call.await(): Response = suspendCancellableCoroutine { c ->
    c.invokeOnCancellation { cancel() }
    enqueue(object : Callback {
        override fun onResponse(call: Call, response: Response) = c.resume(response) { _, r, _ -> r.close() }
        override fun onFailure(call: Call, e: IOException) = if (call.isCanceled() && !c.isActive) Unit else c.resumeWithException(offline(e))
    })
}

@Serializable private class Failure(val error: E) { @Serializable class E(val code: String, val message: String) }
/** Отказ сервера словами самого сервера */
internal fun refusal(status: Int, path: String, data: ByteArray): ApiError {
    // Неверный пароль — не отозванный вход: сервер сам скажет, что не так
    if (status == 401 && !path.startsWith("/api/auth/")) return ApiError.Unauthorized()
    val e = runCatching { Wire.json.decodeFromString<Failure>(data.decodeToString()).error }.getOrNull()
    return ApiError.Server(status, e?.code ?: "unknown", e?.message ?: L("Ошибка сервера (%@)", status))
}

/** Причина словами. Отмена остаётся отменой */
internal fun offline(e: Throwable): Throwable = when (e) {
    is CancellationException, is ApiError -> e
    is UnknownHostException -> ApiError.Offline(L("Такого адреса нет"))
    is SocketTimeoutException -> ApiError.Offline(L("Сервер не отвечает"))
    is ConnectException -> ApiError.Offline(L("Не удалось подключиться к серверу"))
    is SSLException -> ApiError.Offline(L("Не удалось проверить сертификат сервера"))
    else -> ApiError.Offline(if (e.message == "timeout") L("Сервер не отвечает") else L("Не удалось связаться с сервером"))
}
