package rest.daly.cinema.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.io.IOException
import java.util.Locale
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.GifAccess
import rest.daly.cinema.core.GifKind
import rest.daly.cinema.core.KlipyPage
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Sticker
import rest.daly.cinema.core.Wire
import rest.daly.cinema.core.body

/** Поиск гифок. Ходит в KLIPY прямо с устройства: через свой сервер служба не разрешает */
class GifSearch {
    var access by mutableStateOf<GifAccess?>(null)
        private set
    /** null — показаны свои стикеры */
    var kind by mutableStateOf<GifKind?>(null)
    var q by mutableStateOf("")
    var found by mutableStateOf<List<Sticker>>(emptyList())
        private set
    var busy by mutableStateOf(false)
        private set
    var trouble by mutableStateOf<String?>(null)
        private set
    private var page = 0
    private var last = false
    private var run = 0

    suspend fun allow(api: Api?) { access = api?.let { access(it) } }

    /** Новый запрос: ждём, пока перестанут печатать */
    suspend fun look() {
        run++
        page = 0; last = false; trouble = null; found = emptyList(); busy = false
        if (kind == null) return
        if (q.isNotBlank()) { busy = true; delay(400); busy = false }
        more()
    }
    suspend fun more() {
        val a = access ?: return
        val k = kind ?: return
        val own = run
        val ask = q.trim()
        if (busy || last) return
        val url = KlipyPage.url(a, k, ask, page + 1, Locale.getDefault().country.ifEmpty { "ru" }.lowercase()) ?: return
        busy = true
        trouble = null
        val got = withContext(Dispatchers.IO) { try { outside.newCall(Request.Builder().url(url).build()).execute().use { r -> r.code to r.body.string() } } catch (_: IOException) { null } }
        if (own != run) return
        busy = false
        when (got?.first) {
            200 -> {
                val p = try { Wire.json.decodeFromString<KlipyPage>(got.second) } catch (_: IllegalArgumentException) { trouble = L("Гифки не загрузились"); return }
                page++
                last = p.data?.hasNext != true
                val known = found.mapTo(HashSet()) { it.id }
                found = found + p.gifs(k, ask).filter { known.add(it.id) }
            }
            429 -> trouble = L("Слишком часто ищем: лимит службы гифок кончился. Подождите немного")
            401, 403, 404 -> trouble = L("Служба гифок не приняла ключ. Скажите администратору")
            else -> trouble = L("Гифки не загрузились")
        }
    }
    companion object {
        /** Чужой службе — ни ключа, ни входа от нашего сервера */
        private val outside = OkHttpClient.Builder().callTimeout(12, TimeUnit.SECONDS).build()
        private suspend fun access(api: Api): GifAccess? = try { api.raw("GET", "/api/gifs").takeIf { it.isNotEmpty() }?.let { api.decode<GifAccess?>(it) } } catch (_: ApiError) { null }

        /** Служба просит отмечать, чем поделились: так она учится показывать нужное */
        suspend fun shared(s: Sticker, api: Api) {
            val g = s.gif ?: return
            val a = access(api) ?: return
            val url = a.api.toHttpUrlOrNull()?.newBuilder()?.addPathSegment(g.kind.name)?.addPathSegment("share")?.addPathSegment(g.slug)?.build() ?: return
            val r = Request.Builder().url(url).post(body("customer_id" to a.who, "q" to g.q).toString().toRequestBody("application/json".toMediaType())).build()
            withContext(Dispatchers.IO) { runCatching { outside.newCall(r).execute().close() } }
        }
    }
}
