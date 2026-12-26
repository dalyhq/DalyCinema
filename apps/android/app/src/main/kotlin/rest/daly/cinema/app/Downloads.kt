package rest.daly.cinema.app

import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import java.io.File
import java.io.IOException
import java.time.Duration
import java.time.Instant
import java.util.UUID
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.encodeToJsonElement
import okhttp3.Request
import rest.daly.cinema.core.*
import rest.daly.cinema.core.SavedVideo.State
import rest.daly.cinema.player.capsNow
import rest.daly.cinema.ui.Metrics

/** Что собрались скачать: лист спросит качество и озвучку. `season` пуст — только эта серия */
data class DownloadAsk(val card: TitleCard, val episode: Episode?, val season: List<Episode> = emptyList())

/**
 * Скачанное на устройство: очередь, файлы, место остановки. Качает само приложение, а `DownloadWorker` держит его живым,
 * когда экран закрыт, и поднимает снова, если его убили. Всё состояние — в главной нити, на диск и в сеть ходим из фоновых.
 */
class Downloads(private val app: AppModel) {
    var items by mutableStateOf<List<SavedVideo>>(emptyList())
        private set
    /** Чьё это; по нему же приложение узнаёт настройки человека без сети */
    var owner by mutableStateOf<Me?>(null)
        private set
    private data class Net(val up: Boolean, val cellular: Boolean)
    private var network by mutableStateOf(Net(up = true, cellular = false))
    /** Сеть есть, а сервер молчит */
    private var silent by mutableStateOf(false)
    var freeBytes by mutableStateOf<Long?>(null)
        private set
    /** Лист выбора качества и серий; показывает его `Root` */
    var asking by mutableStateOf<DownloadAsk?>(null)

    private var wifiOnlyNow by mutableStateOf(app.prefs.getBoolean("offlineWifiOnly", true))
    var wifiOnly: Boolean
        get() = wifiOnlyNow
        set(v) {
            if (v == wifiOnlyNow) return
            wifiOnlyNow = v
            app.prefs.edit { putBoolean("offlineWifiOnly", v) }
            // Системе тоже нужно новое правило
            booked = false
            settle()
        }
    private var dropWatchedNow by mutableStateOf(app.prefs.getBoolean("offlineDropWatched", false))
    var dropWatched: Boolean
        get() = dropWatchedNow
        set(v) { dropWatchedNow = v; app.prefs.edit { putBoolean("offlineDropWatched", v) }; sweep() }

    private val base = File(app.context.noBackupFilesDir, "offline")
    private var root: File? = null
    private var server: String? = null
    private var prepared = false
    /** Вход отозвали: ждём, пока сервер снова назовёт человека */
    private var stopped = false
    /** Вход с диска: приложение поднято без экрана, и `launch` ещё не звали */
    private var spare: Api? = null
    private val jobs = HashMap<String, Job>()
    /** Прежняя загрузка того же видео ещё дописывает или убирает за собой */
    private val leaving = HashMap<String, Job>()
    private val tries = HashMap<String, Int>()
    private var again: Job? = null
    /** `DownloadWorker` работает сейчас; его уже заказали у системы */
    private var carrying = false
    private var booked = false
    /** Запись и удаление — по одному и по порядку */
    private val disk = Dispatchers.IO.limitedParallelism(1)
    private fun onDisk(work: suspend CoroutineScope.() -> Unit): Job = app.scope.launch(disk, block = work)

    /** Просмотр, который идёт сейчас: запись в истории и когда о нём слышали */
    private class Viewing(val id: String, val log: String, var heard: Instant? = null)
    private var viewing: Viewing? = null
    private var syncing: Job? = null
    private var syncedAt = Instant.EPOCH

    @Serializable private class Index(val owner: Me, val server: String, val items: Lossy<SavedVideo> = emptyList())

    private val api: Api? get() = (app.api ?: spare)?.takeIf { it.token != null }
    private val online: Boolean get() = network.up && api != null && !stopped
    /** Дорого: мобильная сеть, а человек просил только Wi-Fi */
    private val costly: Boolean get() = wifiOnly && network.cellular

    val usedBytes: Long get() = items.sumOf { if (it.state == State.done) it.total else it.bytes }
    val done: Boolean get() = items.any { it.state == State.done }
    private val busy: Boolean get() = jobs.isNotEmpty() || items.any { it.active || it.state == State.waiting }
    fun item(titleId: String, episodeId: String?): SavedVideo? = SavedVideo.id(titleId, episodeId).let { id -> items.firstOrNull { it.id == id } }
    /** Чего ждёт очередь */
    val held: String? get() = if (!online || silent) L("Ждёт связи") else if (costly) L("Ждёт Wi-Fi") else null

    // Жизнь

    /** До ответа сервера: скачанное должно открыться и без него. Дважды не вредит */
    fun prepare() {
        // На телевизоре смотрят дома: качать незачем
        if (prepared || Metrics.tv) return
        prepared = true
        app.prefs.getString("offlineUser", null)?.let(::load)
        val m = app.context.getSystemService(ConnectivityManager::class.java)
        if (m.activeNetwork == null) network = Net(up = false, cellular = false)
        m.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(n: Network, c: NetworkCapabilities) = changed(Net(true, c.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)))
            override fun onLost(n: Network) = changed(Net(up = false, cellular = false))
        }, Handler(Looper.getMainLooper()))
        app.front.listen(::scene)
    }

    /** Сервер ответил и назвал человека */
    fun connected(me: Me) {
        if (Metrics.tv) return
        prepare()
        val host = api?.base?.toString() ?: return
        if (owner?.id != me.id || server != host) load(me.id)
        server = host; stopped = false; silent = false
        keep(me)
        // Чужое с этого устройства: прежний человек уже вышел. Недокачанное и забытое — тоже
        val mine = root; val known = items.map { safe(it.id) }.toSet()
        onDisk {
            base.listFiles()?.filter { it != mine }?.forEach { it.deleteRecursively() }
            mine?.listFiles()?.filter { it.isDirectory && it.name !in known }?.forEach { it.deleteRecursively() }
        }
        sync(force = true)
        for (d in items) if (d.state == State.done && d.copyId != null) app.go { finish(d.id) }
        pump()
    }
    fun keep(me: Me) {
        if (root == null) return
        owner = me
        save()
    }

    /** Имена с сервера в путь как есть не идут */
    private fun safe(name: String) = name.map { if (it.isLetterOrDigit() || it == '-') it else '_' }.joinToString("")
    private fun load(user: String) {
        val dir = File(base, safe(user)).apply { mkdirs() }
        app.prefs.edit { putString("offlineUser", user) }
        val host = (app.api ?: spare ?: app.stored())?.base?.toString()
        // Тот же человек, но другой сервер — другая медиатека
        val index = runCatching { Wire.json.decodeFromString<Index>(File(dir, "index.json").readText()) }.getOrNull()?.takeIf { it.server == host }
        root = dir; server = host; owner = index?.owner
        items = index?.items.orEmpty().map { d ->
            val at = File(dir, safe(d.id))
            when {
                d.state == State.done && !File(at, VIDEO).exists() -> d.copy(state = State.waiting, copyId = null, bytes = 0)
                d.state == State.done -> d
                // Начатое до перезапуска продолжится с того же места
                else -> d.copy(state = if (d.active) State.waiting else d.state, bytes = File(at, PART).length())
            }
        }
        measure()
    }
    private fun save() {
        val file = File(root ?: return, "index.json")
        val index = Index(owner ?: return, server ?: return, items)
        onDisk { write(file, Wire.json.encodeToString(Index.serializer(), index).toByteArray()) }
    }
    /** Появляется целиком или никак */
    private fun write(to: File, data: ByteArray) {
        val draft = File("${to.path}.new")
        try { draft.writeBytes(data); draft.renameTo(to) } catch (_: IOException) { draft.delete() }
    }
    private fun measure() { freeBytes = app.context.noBackupFilesDir.usableSpace }

    /** Вход отозвали: качать нечем, а скачанное дождётся того же человека */
    fun halt() {
        stopped = true
        rest()
        save()
    }
    private fun rest() { for (d in items) if (d.active) hold(d.id, State.waiting) }
    /** Выход: на устройстве ничего не остаётся */
    fun wipe() {
        val old = root; val all = jobs.values.toList()
        halt()
        app.prefs.edit { remove("offlineUser") }
        items = emptyList(); owner = null; root = null; server = null; viewing = null; asking = null
        onDisk { all.forEach { it.join() }; old?.deleteRecursively() }
    }

    private fun changed(now: Net) {
        if (now == network) return
        val back = now.up && !network.up
        network = now
        if (back) silent = false
        if (back && app.phase is AppModel.Phase.Offline) app.go { app.launch() }
        if (back) { app.online(); sync(force = true) }
        settle()
    }
    /** Правила поменялись: лишнее остановить, остальное начать */
    private fun settle() {
        if (!online || costly) rest()
        pump()
    }
    /** Приложение открыли или свернули */
    private fun scene(on: Boolean) {
        if (!on) return
        silent = false
        if (app.phase is AppModel.Phase.Offline) app.go { app.launch() } else sync(force = true)
        pump()
    }

    // Очередь

    fun add(card: TitleCard, episodes: List<Episode?>, quality: Quality, audio: String?) {
        items = items + episodes.filter { item(card.id, it?.id) == null }.map { SavedVideo(card, it, quality, audio) }
        save()
        pump()
    }
    fun resume(id: String) {
        tries.remove(id)
        silent = false
        set(id) { it.copy(state = State.waiting, error = null) }
        pump()
    }
    fun pause(id: String) { hold(id, State.paused); pump() }
    /** Останавливает, сохраняя скачанное */
    private fun hold(id: String, state: State) {
        set(id) { it.copy(state = state) }
        jobs.remove(id)?.let { it.cancel(); leaving[id] = it }
    }
    fun remove(ids: List<String>) {
        for (id in ids) {
            val job = jobs.remove(id)
            job?.cancel()
            tries.remove(id)
            items.firstOrNull { it.id == id }?.copyId?.let(::release)
            val dir = folder(id)
            leaving[id] = onDisk { job?.join(); dir?.deleteRecursively(); withContext(Dispatchers.Main) { measure() } }
        }
        items = items.filter { it.id !in ids }
        save()
        pump()
    }
    /** Серверу копия больше не нужна; не дозвонились — он уберёт её сам */
    private fun release(copy: String) { val api = api ?: return; app.go { try { api.call("DELETE", "/api/offline/$copy") } catch (_: ApiError) {} } }

    private fun set(id: String, change: (SavedVideo) -> SavedVideo) {
        items = items.map { if (it.id == id) change(it) else it }
        save()
    }

    private fun pump() {
        book()
        // Без экрана и без работы у системы процесс вот-вот заснёт: начинать нечего
        if (!online || costly || !app.front.on && !carrying) return
        for (id in Offline.next(items)) {
            set(id) { it.copy(state = State.preparing, error = null) }
            val before = leaving.remove(id)
            jobs[id] = app.go {
                before?.join()
                val me = coroutineContext.job
                try { work(id) } finally { if (jobs[id] === me) jobs.remove(id) }
                pump()
            }
        }
    }
    private fun later(ms: Long = 20_000) {
        if (again?.isActive == true && ms >= 20_000) return
        again?.cancel()
        again = app.go { delay(ms); pump() }
    }
    private fun fail(id: String, why: String) = set(id) { it.copy(state = State.failed, error = why) }
    private fun find(id: String) = items.firstOrNull { it.id == id }

    /** Одно видео от просьбы к серверу до файла на месте */
    private suspend fun work(id: String) {
        val api = api ?: return set(id) { it.copy(state = State.waiting) }
        var part: File? = null
        var had = 0L
        try {
            val copy = order(api, id) ?: return
            silent = false
            coroutineScope {
                val extra = async { gather(api, id) }
                ready(api, id, copy)
                val to = folder(id)?.let { File(it, PART) } ?: throw DiskError(false, IOException())
                part = to; had = to.length()
                file(api, id, to)
                extra.await()
            }
            finish(id)
        } catch (_: ApiError.Unauthorized) {
            // Без экрана вход не меняем: при следующем запуске приложение разберётся само
            set(id) { it.copy(state = State.waiting) }
            if (app.api != null) app.handle(ApiError.Unauthorized()) else halt()
        } catch (e: DiskError) {
            fail(id, if (e.full) lacks(id) else L("Не\u00A0удалось сохранить файл"))
        } catch (e: ApiError.Offline) {
            val got = part?.length() ?: 0
            if (part == null) silent = true
            // Обрыв посреди файла: пока он растёт, пробуем сколько угодно
            else if (got > had) tries.remove(id) else tries[id] = (tries[id] ?: 0) + 1
            if ((tries[id] ?: 0) > 5) { tries.remove(id); return fail(id, e.words) }
            set(id) { it.copy(state = State.waiting, bytes = got.takeIf { n -> n > 0 } ?: it.bytes) }
            later(if (part != null && got > had) 1000 else 20_000)
        } catch (e: ApiError.Server) {
            val n = tries[id] ?: 0
            when {
                e.code == "offline_many" -> { set(id) { it.copy(state = State.waiting) }; later() }
                // Копии уже нет: просим новую
                e.status == 404 && part != null && n < 3 -> { tries[id] = n + 1; set(id) { it.copy(state = State.waiting, copyId = null) }; later(1000) }
                e.status == 403 -> fail(id, L("Скачивать на\u00A0устройство вам не\u00A0открыто"))
                part != null && e.code != "offline_failed" -> fail(id, L("Сервер не\u00A0отдал файл (%@)", e.status))
                else -> fail(id, e.words.sentence)
            }
        } catch (e: ApiError) { fail(id, e.words) }
    }
    /** Просит у сервера копию. Та же просьба второй раз даёт ту же копию */
    private suspend fun order(api: Api, id: String): OfflineCopy? {
        val d = find(id) ?: return null
        val c: OfflineCopy = api.send("POST", "/api/offline", Wire.json.encodeToJsonElement(OfflineOrder(d.card.id, d.episode?.id, d.audioTrackId, d.quality, capsNow(app))), timeout = Api.PATIENT)
        if (find(id) == null) { release(c.id); return null }
        // Прежней копии уже нет: её начало к новой не подойдёт
        val anew = d.copyId != null && c.id != d.copyId
        if (anew) withContext(disk) { folder(id)?.let { File(it, PART) }?.run { delete(); forgetMark() } }
        set(id) {
            val s = c.session ?: it.session
            it.copy(copyId = c.id, total = c.sizeBytes, prepared = c.progress, session = s, card = s?.title ?: it.card, episode = s?.episode ?: it.episode, bytes = if (anew) 0 else it.bytes)
        }
        return c
    }
    /** Ждёт, пока сервер соберёт копию */
    private suspend fun ready(api: Api, id: String, first: OfflineCopy) {
        var c = first
        while (c.state != OfflineCopy.State.ready) {
            if (c.state == OfflineCopy.State.failed) throw ApiError.Server(409, "offline_failed", L("Сервер не\u00A0смог подготовить это видео"))
            set(id) { it.copy(prepared = c.progress) }
            delay(if (app.front.on) 2000 else 8000)
            c = api.get("/api/offline/${c.id}")
        }
        set(id) { it.copy(total = c.sizeBytes, prepared = 1.0) }
    }
    private suspend fun file(api: Api, id: String, part: File) {
        val url = find(id)?.session?.url ?: throw ApiError.BadResponse()
        measure()
        if (missing(id, part) > 0) throw DiskError(true, IOException())
        set(id) { it.copy(state = State.loading, bytes = part.length()) }
        while (true) {
            var said = 0L
            try {
                api.fetch(url, part) { n, all ->
                    // Кольцо перерисовывается на каждый процент, а не на каждый кусок
                    if (n - said > maxOf(all, 1) / 200 || n == all) { said = n; app.go { moved(id, n) } }
                }
                break
            } catch (e: ApiError.Server) {
                // Ещё готовится
                if (e.status != 503) throw e
                set(id) { it.copy(state = State.preparing) }
                delay(5000)
                set(id) { it.copy(state = State.loading) }
            }
        }
        val size = withContext(disk) {
            val to = File(part.parentFile, VIDEO)
            if (!part.renameTo(to)) throw DiskError(false, IOException())
            part.forgetMark()
            to.length()
        }
        tries.remove(id)
        set(id) { it.copy(state = State.done, bytes = size, total = size, prepared = null) }
        measure()
    }
    private fun moved(id: String, n: Long) { items = items.map { if (it.id == id && it.state == State.loading) it.copy(bytes = n) else it } }
    /** Сколько байт не хватает, чтобы скачать и оставить запас; меньше нуля — хватает */
    private fun missing(id: String, part: File): Long = (find(id)?.total ?: 0) - part.length() + Offline.spareBytes - (freeBytes ?: Long.MAX_VALUE)
    private fun lacks(id: String): String { measure(); return L("Не\u00A0хватает места: нужно ещё %@", Format.size(maxOf(1_000_000, missing(id, File(folder(id), PART))))) }

    // Рядом с видео

    private fun folder(id: String): File? = root?.let { File(it, safe(id)).apply { mkdirs() } }
    /** Видео уже здесь. Субтитры сервер отдаёт, пока копия за нами: отпускаем её, когда забрали всё */
    private suspend fun finish(id: String) {
        val api = api ?: return
        if (!gather(api, id)) return
        val copy = find(id)?.copyId ?: return
        set(id) { it.copy(copyId = null) }
        release(copy)
    }
    /**
     * Субтитры, картинки и кадры для перемотки. false — связь оборвалась, спросим при следующей.
     * Отказ сервера и недоступная картинка копию не держат: их на сервере у устройства немного
     */
    private suspend fun gather(api: Api, id: String): Boolean {
        val d = find(id) ?: return false
        val s = d.session ?: return false
        var whole = true
        suspend fun take(name: String, load: suspend () -> ByteArray) {
            if (find(id) == null) return
            val to = File(folder(id) ?: return, name)
            if (to.exists()) return
            try { val data = load(); withContext(disk) { if (to.parentFile?.exists() == true) write(to, data) } }
            catch (_: ApiError.Offline) { whole = false } catch (_: ApiError) {} catch (_: IOException) {}
        }
        for (t in s.subtitles) t.vttUrl?.let { u -> take(vtt(t)) { api.data(u) } }
        for ((name, p, width) in listOf(Triple(POSTER, d.card.poster, 480), Triple(BACKDROP, d.card.backdrop, 960), Triple(STILL, d.episode?.still, 480)))
            api.image(p, width)?.let { u -> take(name) { picture(u) } }
        s.storyboard?.let { b ->
            val per = maxOf(1, b.columns * b.rows)
            for (n in 0 until (b.count + per - 1) / per) take("board-$n.jpg") { api.data(b.url.replace("{n}", "$n")) }
        }
        return whole
    }
    private suspend fun picture(url: String): ByteArray = withContext(Dispatchers.IO) {
        Api.client.newCall(Request.Builder().url(url).build()).execute().use { if (it.isSuccessful) it.body.bytes() else throw IOException("${it.code}") }
    }
    private fun vtt(t: SubtitleTrack) = "${safe(t.id)}.vtt"
    private fun saved(id: String, name: String): String? = root?.let { File(File(it, safe(id)), name) }?.takeIf { it.exists() }?.let { Uri.fromFile(it).toString() }
    /** Картинка с устройства, а пока её нет — с сервера */
    fun picture(d: SavedVideo): String? = saved(d.id, if (d.episode == null) POSTER else STILL) ?: if (d.episode == null) d.card.poster else d.episode?.still ?: d.card.backdrop

    // Просмотр

    /** Скачанное целиком: фильм или серия. null — играть с сервера */
    fun saved(titleId: String, episodeId: String?): SavedVideo? = item(titleId, episodeId)?.takeIf { it.state == State.done }

    /** Сеанс из сохранённого рядом: плеер не отличит его от сеанса сервера, адреса в нём — `file:`. null — не скачано */
    fun open(r: PlaybackRequest): PlaybackSession? {
        val d = saved(r.titleId, r.episodeId) ?: return null
        val s = d.session ?: return null
        val video = saved(d.id, VIDEO) ?: return null
        viewing = Viewing(d.id, UUID.randomUUID().toString())
        // Следующая — скачанная; с сервера — только если он на связи
        val next = Offline.after(d, items)?.episode?.copy(available = true) ?: s.next?.takeIf { app.me != null && network.up }
        return s.copy(
            url = video, mode = StreamMode.direct, positionMs = if (d.positionMs > s.durationMs - 5000) 0 else d.positionMs, next = next, prev = null,
            title = s.title.copy(poster = saved(d.id, POSTER) ?: s.title.poster, backdrop = saved(d.id, BACKDROP) ?: s.title.backdrop),
            subtitles = s.subtitles.map { it.copy(vttUrl = saved(d.id, vtt(it)) ?: it.vttUrl) },
            storyboard = s.storyboard?.let { b -> saved(d.id, "board-0.jpg")?.let { b.copy(url = it.replace("board-0", "board-{n}")) } },
        )
    }
    /** Субтитры и листы кадров скачанного: то же, что `api.data`, но с диска */
    suspend fun read(url: String): ByteArray = withContext(Dispatchers.IO) { File(Uri.parse(url).path!!).readBytes() }

    /** Плеер сообщает место: запоминаем здесь, серверу — когда получится. `state` — playing, paused, stopped, ended */
    fun watched(s: PlaybackSession, ms: Int, state: String) {
        val v = viewing?.takeIf { it.id == SavedVideo.id(s.title.id, s.episode?.id) } ?: return
        val now = Instant.now()
        val spent = v.heard?.let { Duration.between(it, now).toMillis().coerceIn(0, 15_000).toInt() } ?: 0
        v.heard = if (state == "playing") now else null
        set(v.id) { Offline.moved(it, ms, ended = state == "ended", watchedMs = spent, logId = v.log, now = now) }
        sync(force = state != "playing")
    }
    /** Плеер закрыли: место должно уйти раньше, чем обновятся страницы */
    suspend fun closed() {
        if (viewing == null) return
        viewing = null
        syncing?.join()
        sync(force = true)
        syncing?.join()
        sweep()
    }

    @Serializable private class Place(val positionMs: Int, val durationMs: Int, val watched: Boolean, val agoMs: Long, val versionId: String, val logId: String, val watchedMs: Int, val platform: String)
    @Serializable private class Seen(val titleId: String, val episodeId: String?, val place: Place?)
    @Serializable private class Report(val items: List<Seen>)

    /** Обмен местами остановки. Свежее побеждает — здесь и там */
    private fun sync(force: Boolean) {
        val now = Instant.now()
        if (!online || syncing?.isActive == true || !force && Duration.between(syncedAt, now).seconds < 60) return
        val api = api ?: return
        val sent = items.filter { it.state == State.done }
        if (sent.isEmpty()) return
        syncedAt = now
        syncing = app.go {
            val report = Report(sent.map { d ->
                Seen(d.card.id, d.episode?.id, d.place?.takeIf { !it.sent }?.let {
                    Place(it.positionMs, it.durationMs, it.finished, maxOf(0, Duration.between(it.at, now).toMillis()), d.session?.version?.id ?: "", it.logId, it.watchedMs, app.platform)
                })
            })
            val answer: List<OfflineNow> = try { api.send("POST", "/api/offline/sync", Wire.json.encodeToJsonElement(report), timeout = 10_000) } catch (_: ApiError) { return@go }
            if (answer.size != sent.size) return@go
            val by = sent.zip(answer).associateBy { it.first.id }
            items = items.map { d -> by[d.id]?.takeIf { !it.second.closed }?.let { (was, n) -> d.copy(place = Offline.merged(d.place, was.place, n, Instant.now())) } ?: d }
            save()
            // Пока идёт просмотр, из-под ног файл не убираем
            val gone = by.values.filter { it.second.closed && it.first.id != viewing?.id }.map { it.first }
            gone.firstOrNull()?.let { d -> remove(gone.map { it.id }); app.say(L("«%@» вам больше не\u00A0открыт: скачанное убрано", d.card.title)) }
            sweep()
        }
    }
    private fun sweep() {
        if (!dropWatched) return
        Offline.stale(items, viewing?.id).takeIf { it.isNotEmpty() }?.let(::remove)
    }

    // Система

    /** Заказывает у системы работу, которая не даст закачке прерваться вместе с экраном */
    private fun book() {
        if (carrying || booked || !busy || stopped || Metrics.tv) return
        booked = true
        // VPN поверх Wi-Fi — тоже Wi-Fi, а домашний сервер бывает виден и без интернета: обычные «любая» и «безлимитная» сети строже
        val net = NetworkRequest.Builder().removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
            .apply { if (wifiOnly) { addTransportType(NetworkCapabilities.TRANSPORT_WIFI); addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET) } }.build()
        val rules = Constraints.Builder().setRequiredNetworkRequest(net, if (wifiOnly) NetworkType.UNMETERED else NetworkType.CONNECTED).build()
        WorkManager.getInstance(app.context).enqueueUniqueWork(
            "offline", ExistingWorkPolicy.REPLACE, OneTimeWorkRequestBuilder<DownloadWorker>().setConstraints(rules).setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS).build(),
        )
    }
    /** Держит приложение живым, пока очередь не кончится. false — сервер молчит, пусть система разбудит позже */
    suspend fun carry(show: suspend () -> Unit): Boolean {
        prepare()
        if (app.api == null) spare = app.stored()
        var over = false
        carrying = true
        try {
            var idle = 0
            pump()
            while (busy && !stopped) {
                idle = if (held == null) 0 else idle + 1
                if (idle > 30) return false
                show()
                delay(2000)
            }
            over = true
            return true
        } finally {
            carrying = false
            booked = !over
            // Система отняла работу: недокачанное дождётся следующей, если на экране нас уже нет
            if (!over && !app.front.on) rest()
        }
    }

    private companion object { const val VIDEO = "video.mp4"; const val PART = "video.part"; const val POSTER = "poster.jpg"; const val BACKDROP = "backdrop.jpg"; const val STILL = "still.jpg" }
}
