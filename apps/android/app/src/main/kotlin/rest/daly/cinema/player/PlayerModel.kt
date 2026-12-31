@file:androidx.annotation.OptIn(UnstableApi::class)

package rest.daly.cinema.player

import android.net.Uri
import android.os.Build
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.Format as TrackFormat
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.SeekParameters
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.exoplayer.upstream.DefaultBandwidthMeter
import java.io.File
import java.util.Locale
import java.util.UUID
import java.util.concurrent.TimeUnit
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.prefs
import rest.daly.cinema.app.words
import rest.daly.cinema.core.*
import rest.daly.cinema.ui.pictureStep

/** Переключатель совместного просмотра: один на все устройства человека */
class Flag(private val app: AppModel, private val name: String, private val read: (TogetherSettings) -> Boolean) {
    var on: Boolean get() = read(app.settings?.together ?: TogetherSettings())
        set(v) { app.updateSettings(body("together" to mapOf(name to v))) }
}

/**
 * Одна «посадка в кресло»: сессия сервера, ExoPlayer, дорожки, отметки, следующая серия. Поворот и сворачивание переживает: живёт в AppModel.
 *
 * Скачанное играет так же: `PlayerModel(app, api, PlaybackRequest(titleId, episodeId))` сначала спрашивает `Downloads.open`
 * и, если копия есть, на сервер не ходит.
 */
class PlayerModel(val app: AppModel, val api: Api, private var request: PlaybackRequest) {

    sealed interface Phase { data object Loading : Phase; data object Ready : Phase; data class Failed(val why: String) : Phase }
    /** Подсказка поверх кадра: что случилось и что с этим сделать */
    data class Tip(val text: String, val action: String? = null, val undoToMs: Int? = null, val enableAuto: MarkerType? = null, val id: UUID = UUID.randomUUID())
    /** Таймер сна: через сколько минут остановиться или после этой серии */
    sealed interface Sleep { data object Off : Sleep; data class Minutes(val n: Int) : Sleep; data object End : Sleep }
    companion object {
        val speeds = listOf(0.5f, 0.75f, 1f, 1.25f, 1.5f, 1.75f, 2f)
        val sleeps = listOf(Sleep.Off, Sleep.Minutes(15), Sleep.Minutes(30), Sleep.Minutes(45), Sleep.Minutes(60), Sleep.Minutes(90), Sleep.End)
        private val nowMs: Double get() = System.currentTimeMillis().toDouble()
    }

    /** Живёт дольше экрана, но не дольше просмотра */
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private val meter = DefaultBandwidthMeter.Builder(app.context).build()
    val exo: ExoPlayer = ExoPlayer.Builder(app.context, DefaultRenderersFactory(app.context).setEnableDecoderFallback(true))
        // Кусок медленной раздачи сервер готовит до полутора минут
        .setMediaSourceFactory(DefaultMediaSourceFactory(DefaultDataSource.Factory(app.context, OkHttpDataSource.Factory(Api.client.newBuilder().readTimeout(100, TimeUnit.SECONDS).build()))))
        .setLoadControl(DefaultLoadControl.Builder().setBufferDurationsMs(30_000, 60_000, 1000, 2000).setPrioritizeTimeOverSizeThresholds(true).build())
        .setBandwidthMeter(meter).setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), true)
        .setHandleAudioBecomingNoisy(true).setWakeMode(C.WAKE_MODE_NETWORK).setSeekBackIncrementMs(10_000).setSeekForwardIncrementMs(10_000).build()
    /** Сеть, которая дорисовывает кадр: «Улучшение» */
    val enhancer by lazy { Enhancer(this) }
    var remote: Remote? = null
        private set

    var phase by mutableStateOf<Phase>(Phase.Loading)
        private set
    /** Файл в раздаче, и сервер ждёт участников: до минуты */
    var findingPeers by mutableStateOf(false)
        private set
    var session by mutableStateOf<PlaybackSession?>(null)
        private set
    /** Человек смотрит, а не поставил на паузу; подгрузка — тоже «смотрит» */
    var isPlaying by mutableStateOf(false)
        private set
    var isBuffering by mutableStateOf(false)
        private set
    var positionMs by mutableIntStateOf(0)
        private set
    var bufferedMs by mutableIntStateOf(0)
        private set
    var audioId by mutableStateOf<String?>(null)
        private set
    var subtitleId by mutableStateOf<String?>(null)
        private set
    /** Субтитры выбрал или выключил сам человек: найденные позже его не перебивают */
    private var choseSubtitle = false
    /** Дорожка, которую человек сделал основной для сериала */
    private var mainAudio by mutableStateOf<String?>(null)
    /** null — не сериал */
    val audioKept: Boolean? get() = if (session?.episode == null) null else mainAudio != null && mainAudio == audioId
    var cues by mutableStateOf<List<Cue>>(emptyList())
        private set
    var rate by mutableFloatStateOf(app.settings?.startSpeed ?: 1f)
        private set
    /** Своя скорость до комнаты: вышли — вернулись к ней */
    private var ownRate: Float? = null
    /** Палец держит кадр: идём вдвое быстрее, пока не отпустит */
    var rushing by mutableStateOf(false)
        private set
    var offer by mutableStateOf<Playback.Offer>(Playback.Offer.None)
        private set
    /** Кнопка «Пропустить» только что появилась: видна и без управления */
    var offerFresh by mutableStateOf(false)
        private set
    var nextLeftMs by mutableStateOf<Int?>(null)
        private set
    var notice by mutableStateOf<Tip?>(null)
        private set
    /** Смотрим вместе: пауза, перемотка и серия — общие */
    var together by mutableStateOf<Together?>(null)
        private set
    /** Сдвиги, поменянные в этом просмотре: дорожка — мс */
    private val shifts = mutableStateMapOf<String, Int>()
    var creditsDismissed by mutableStateOf(false)
    var sleep by mutableStateOf<Sleep>(Sleep.Off)
        private set
    var sleepLeftMs by mutableStateOf<Int?>(null)
        private set
    private var sleeping: Job? = null
    /** Сведения о том, как идёт видео, — поверх кадра */
    var showStats by mutableStateOf(false)
    val volume = 1f
    /** Картинка заполняет экран, края обрезаны */
    var filled by mutableStateOf(false)
    /** Стороны самой картинки: по ним кладём кадр, и стикеры у всех попадают в одно место */
    var pictureAspect by mutableStateOf(16.0 / 9)
        private set
    private var small by mutableStateOf(false)
    var pictureInPicture: Boolean get() = small
        set(on) { small = on; enhancer.refresh() }
    /** Сами открыли чужое окно — фото или «Поделиться»: это не уход домой */
    var stepsOut = false
    val chatOver = Flag(app, "chatOver") { it.chatOver }
    val stickers = Flag(app, "stickers") { it.stickers }
    val stickerSound = Flag(app, "stickerSound") { it.stickerSound }

    private val health = Health(nowMs)
    /** О каком сеансе уже рассказали, что это за устройство */
    private var introduced: String? = null
    private var allCues = emptyList<Cue>()
    private var cueJob: Job? = null
    private var cuePart: Int? = null
    private val cueParts = HashSet<Int>()
    private var lastReport = 0L
    private var seekTargetMs: Int? = null
    private val undone = HashSet<String>()
    private var nextShownAtMs: Int? = null
    private val manualSkips = HashMap<MarkerType, Int>()
    private var closed = false
    /** Последнее открытие: ответы прежних не в счёт */
    private var opening = 0
    private var saving: Job? = null
    /** Что мы сами просили у плеера и когда: по этому видно, что паузу нажали мимо нас */
    var asked = true
        private set
    var askedAt = 0.0
        private set
    /** Сеть моргнула: сколько раз подряд уже пробовали продолжить */
    private var tries = 0
    private var again: Job? = null
    /** Кодеки, которые устройство назвало своими, но не потянуло: просим сервер без них */
    private val refused = HashSet<String>()
    private var reopened = false
    private var lastError: String? = null

    // Удобное для экрана

    val durationMs: Int get() = session?.durationMs ?: 0
    val title: String get() = session?.title?.title ?: ""
    val subtitle: String? get() = session?.episode?.let(Format::episode)
    val audio: AudioTrack? get() = session?.version?.audio?.firstOrNull { it.id == audioId }
    val subtitleTrack: SubtitleTrack? get() = session?.subtitles?.firstOrNull { it.id == subtitleId }

    // Начало и смена серии

    suspend fun start(room: Pair<String, Boolean>?, at: Int? = null) {
        exo.addListener(listener)
        exo.setSeekParameters(SeekParameters(0, 250_000))
        remote = Remote(app.context, this)
        scope.launch { while (true) { tick(); delay(100) } }
        scope.launch { keepUp() }
        if (room != null) {
            ownRate = rate
            val t = Together(room.first, room.second, this, app.me?.id)
            together = t
            t.join()
            // Пока входили, серию могли сменить
            val e = t.room?.episode?.id
            if (together != null && e != null && e != request.episodeId) request = PlaybackRequest(titleId = request.titleId, episodeId = e)
        }
        if (closed || session != null || phase != Phase.Loading || opening != 0) return
        open(request, at)
    }
    /** Настройки поменяли, хоть и на другом устройстве, — действует сразу. Звук, качество и скорость посреди серии не трогаем */
    private suspend fun keepUp() {
        var was = app.settings
        snapshotFlow { app.settings }.collect { now ->
            val old = was; was = now
            if (now == null || old == null) return@collect
            if (now.skip != old.skip) session = session?.let { it.copy(skip = it.skip.follow(old.skip, now.skip)) }
            if (now.upscale != old.upscale) enhancer.refresh()
        }
    }
    suspend fun retry() { tries = 0; reopened = false; open(request, session?.let { positionMs }) }

    /** `at` — продолжить отсюда, а не с места, которое знает сервер */
    private suspend fun open(ask: PlaybackRequest, at: Int? = null) {
        val caps = capsNow(app)
        val r = ask.copy(caps = caps.copy(video = caps.video - refused))
        request = r
        phase = Phase.Loading
        offer = Playback.Offer.None
        nextLeftMs = null; nextShownAtMs = null
        creditsDismissed = false
        notice = null
        again?.cancel()
        val own = ++opening
        // Прежняя серия не должна звучать, пока открывается другая
        exo.pause()
        session?.let { stop(it) }
        // Скачанное играет без сервера, если не просят чего-то другого
        if (together == null && r.versionId == null && r.releaseId == null && r.audioTrackId == null && r.quality == null && r.subtitle == SubtitleChoice.ByPreference) {
            val here = app.downloads.open(r)
            if (here != null) return install(here, at)
        }
        val wait = scope.launch { explainWait(r) }
        try {
            val s = create(r, own)
            if (closed || own != opening) { stop(s); return }
            install(s, at)
        } catch (e: ApiError) {
            if (e is ApiError.Unauthorized) app.handle(e) else if (own == opening) phase = Phase.Failed(e.words)
        } finally { wait.cancel(); if (own == opening) findingPeers = false }
    }

    /** Медленной раздаче даём несколько минут: каждый следующий запрос продолжает с того, что уже пришло */
    private suspend fun create(r: PlaybackRequest, own: Int): PlaybackSession {
        repeat(5) { try { return api.send("POST", "/api/playback", r.json, timeout = Api.PATIENT) } catch (e: ApiError) { if (!e.isTorrentSlow || closed || own != opening) throw e } }
        return api.send("POST", "/api/playback", r.json, timeout = Api.PATIENT)
    }
    /** Из библиотеки видео открывается сразу. Задержались — узнаём, не из раздачи ли файл */
    private suspend fun explainWait(r: PlaybackRequest) {
        delay(1500)
        if (app.me?.has(Features::downloads) == false) return
        val v: VersionsResponse = try { api.get("/api/titles/${r.titleId}/versions", "episode" to r.episodeId) } catch (_: ApiError) { return }
        val id = r.versionId ?: v.selection.versionId
        findingPeers = (v.versions.firstOrNull { it.id == id } ?: v.versions.firstOrNull())?.streaming ?: false
    }

    private fun install(s: PlaybackSession, at: Int?) {
        val url = if (s.isLocal) Uri.parse(s.url) else api.resolve(s.url)?.let { Uri.parse(it.toString()) }
        if (url == null) { phase = Phase.Failed(L("Сервер прислал неверный адрес")); return }
        session = s
        undone.clear()
        health.fresh(nowMs)
        val w = s.version.width ?: 0
        if (w > 0 && s.version.height > 0) pictureAspect = w.toDouble() / s.version.height
        // В чужой комнате место — её, а не своё прежнее
        val from = together?.takeIf { !it.leading && it.room != null }?.position?.toInt() ?: at?.coerceAtMost(maxOf(0, s.durationMs - 5000)) ?: s.positionMs
        positionMs = from
        bufferedMs = 0
        seekTargetMs = null
        audioId = s.selection.audioTrackId ?: s.version.audio.firstOrNull()?.id
        subtitleId = s.selection.subtitleTrackId ?: s.burnedSubtitleId
        if (s.audioKept == true) mainAudio = audioId
        loadCues()
        exo.trackSelectionParameters = exo.trackSelectionParameters.buildUpon().clearOverrides().setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true).build()
        exo.setMediaItem(MediaItem.Builder().setUri(url).setMediaId(s.id).setMimeType(if (s.mode == StreamMode.hls) MimeTypes.APPLICATION_M3U8 else null).setMediaMetadata(facts(s)).build(), if (from > 1000) from.toLong() else 0L)
        exo.playbackParameters = PlaybackParameters(rate)
        // В комнате запускает она: когда готовы все
        askedAt = nowMs
        asked = together == null
        exo.playWhenReady = asked
        exo.prepare()
        lastReport = System.currentTimeMillis()
        remote?.update()
    }
    /** Для шторки, экрана блокировки и наушников */
    private fun facts(s: PlaybackSession) = MediaMetadata.Builder().setTitle(s.episode?.title ?: s.title.title).setDurationMs(s.durationMs.toLong())
        .setArtist(s.episode?.let { L("%@ · %@ сезон, %@ серия", s.title.title, it.season, it.number) })
        .setArtworkUri((s.title.poster ?: s.title.backdrop)?.takeIf { !s.isLocal }?.let { p -> api.image(p, pictureStep(600f))?.let(Uri::parse) })
        .setMediaType(if (s.episode == null) MediaMetadata.MEDIA_TYPE_MOVIE else MediaMetadata.MEDIA_TYPE_TV_SHOW).build()

    private val listener = object : Player.Listener {
        override fun onEvents(player: Player, events: Player.Events) {
            if (events.containsAny(Player.EVENT_PLAYBACK_STATE_CHANGED, Player.EVENT_PLAY_WHEN_READY_CHANGED, Player.EVENT_IS_PLAYING_CHANGED, Player.EVENT_PLAYBACK_SUPPRESSION_REASON_CHANGED)) statusChanged()
        }
        override fun onPlaybackStateChanged(state: Int) {
            if (closed) return
            if (state == Player.STATE_READY) {
                tries = 0
                if (seekTargetMs != null) { seekTargetMs = null; askedAt = nowMs }
                if (phase == Phase.Loading) { phase = Phase.Ready; askedAt = nowMs }
            }
            if (state == Player.STATE_ENDED && phase == Phase.Ready) { seekTargetMs = null; ended() }
        }
        // Перекодированное видео могло сменить стороны: верим тому, что показывает плеер
        override fun onVideoSizeChanged(size: VideoSize) { if (size.width > 0 && size.height > 0) pictureAspect = size.width * size.pixelWidthHeightRatio.toDouble() / size.height }
        override fun onTracksChanged(tracks: Tracks) { if (!tracks.isEmpty) applyAudio() }
        override fun onPlayerError(error: PlaybackException) = failed(error)
    }

    /** Сеть моргнула — продолжаем сами; сеанс на сервере кончился — открываем новый с того же места; декодер не справился — просим попроще */
    private fun failed(e: PlaybackException) {
        lastError = "${e.errorCodeName} ${e.cause?.message ?: ""}".trim()
        val s = session
        val why = L("Не удалось открыть видео")
        if (closed || s == null) { phase = Phase.Failed(why); return }
        val here = positionMs
        when (e.errorCode) {
            PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED, PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT, PlaybackException.ERROR_CODE_IO_UNSPECIFIED, PlaybackException.ERROR_CODE_TIMEOUT -> if (!s.isLocal && tries < 6) {
                isBuffering = true
                again?.cancel()
                again = scope.launch { delay(Reconnect.delayMs(tries++).toLong()); exo.prepare() }
                return
            }
            PlaybackException.ERROR_CODE_IO_BAD_HTTP_STATUS, PlaybackException.ERROR_CODE_IO_FILE_NOT_FOUND -> if (!s.isLocal && !reopened) { reopened = true; scope.launch { open(request, here) }; return }
            PlaybackException.ERROR_CODE_DECODER_INIT_FAILED, PlaybackException.ERROR_CODE_DECODING_FAILED, PlaybackException.ERROR_CODE_DECODING_FORMAT_UNSUPPORTED, PlaybackException.ERROR_CODE_DECODING_FORMAT_EXCEEDS_CAPABILITIES ->
                if (!s.isLocal && s.version.codec != "h264" && refused.add(s.version.codec)) { scope.launch { open(request, here) }; return }
        }
        phase = Phase.Failed(why)
    }

    private fun statusChanged() {
        if (closed) return
        val was = isPlaying
        isPlaying = !halted && exo.playbackState != Player.STATE_ENDED
        isBuffering = isPlaying && exo.playbackState == Player.STATE_BUFFERING
        health.state(running, isBuffering && seekTargetMs == null, nowMs)
        if (was != isPlaying && phase == Phase.Ready) report(if (isPlaying) "playing" else "paused")
    }

    // Время

    private fun tick() {
        val s = session ?: return
        if (phase != Phase.Ready || seekTargetMs != null) return
        val ms = exo.currentPosition.toInt()
        val c = activeCues(ms)
        if (c != cues) cues = c
        // Экран перерисовывается четыре раза в секунду, субтитры — точнее
        val behind = exo.bufferedPosition.toInt()
        if (abs(behind - bufferedMs) >= 1000) bufferedMs = behind
        if (abs(ms - positionMs) < 240) return
        positionMs = ms
        loadCuePart()
        updateOffer(s)
        if (isPlaying && System.currentTimeMillis() - lastReport >= 10_000) report("playing")
    }

    private fun updateOffer(s: PlaybackSession) {
        var o = Playback.offer(positionMs, s.markers, s.skip, s.durationMs, s.next?.available == true)
        if (o is Playback.Offer.AutoSkip) {
            val m = o.marker
            // В комнате сами не прыгаем: перемотка там общая
            o = if (m.id in undone || together != null) Playback.Offer.Skip(m) else {
                undone += m.id
                seek(m.endMs)
                show(Tip(L("%@: пропустили", Format.marker(m.type)), L("Вернуть"), undoToMs = m.startMs))
                Playback.Offer.None
            }
        }
        if (o is Playback.Offer.Next) {
            if (creditsDismissed) o = Playback.Offer.None else {
                val from = nextShownAtMs ?: positionMs
                nextShownAtMs = from
                val auto = app.settings?.autoplayNext != false && sleep != Sleep.End
                val left = Playback.countdownMs - (positionMs - from)
                nextLeftMs = if (auto) maxOf(0, left) else null
                if (auto && left <= 0) scope.launch { playNext() }
            }
        } else { nextShownAtMs = null; nextLeftMs = null }
        offer = o
        offerFresh = o is Playback.Offer.Skip && positionMs - o.marker.startMs < Playback.freshMs
    }

    // Управление

    fun toggle() = if (halted || atEnd) play() else pause()
    fun play() {
        together?.let { if (it.room != null) return it.play() }
        if (atEnd) place(0)
        run()
    }
    fun pause() { together?.let { if (it.room != null) return it.pause() }; halt() }

    fun seek(ms: Int) {
        together?.let { if (it.room != null) return it.seek(ms.coerceIn(0, maxOf(0, durationMs - 500)).toDouble()) }
        place(ms)
    }
    /** Перематывает только здесь. quiet — поправка места, а не решение человека: серверу о ней знать незачем */
    fun place(ms: Int, quiet: Boolean = false) {
        val s = session ?: return
        val target = ms.coerceIn(0, maxOf(0, durationMs - 500))
        seekTargetMs = target
        positionMs = target
        health.seek(nowMs)
        cues = activeCues(target)
        loadCuePart()
        nextShownAtMs = null
        Playback.tailStart(s.markers, s.durationMs)?.let { if (target < it) creditsDismissed = false }
        askedAt = nowMs
        exo.setSeekParameters(if (quiet) SeekParameters.EXACT else SeekParameters(0, 250_000))
        exo.seekTo(target.toLong())
        updateOffer(s)
        if (!quiet) report(if (isPlaying) "playing" else "paused")
    }
    fun jump(seconds: Int) = seek(positionMs + seconds * 1000)

    /** В комнате скорость одна на всех, и в свои она не попадает */
    fun changeRate(r: Float) {
        together?.let { return it.changeRate(r.toDouble()) }
        pace(r)
        if (app.settings?.player?.rememberSpeed == true) app.updateSettings(body("player" to mapOf("speed" to r)))
    }
    fun pace(r: Float) { rate = r; exo.playbackParameters = PlaybackParameters(r) }
    fun rush(on: Boolean) {
        // Чужой просмотр одним пальцем не ускоряем
        if (on == rushing || on && (!isPlaying || together != null)) return
        rushing = on
        exo.playbackParameters = PlaybackParameters(if (on) 2f else rate)
    }

    // Таймер сна

    fun changeSleep(s: Sleep) {
        sleeping?.cancel()
        sleep = s
        sleepLeftMs = null
        exo.volume = volume
        if (s !is Sleep.Minutes) return
        val until = System.currentTimeMillis() + s.n * 60_000L
        sleepLeftMs = s.n * 60_000
        sleeping = scope.launch {
            while (true) {
                delay(500)
                val left = (until - System.currentTimeMillis()).toInt()
                if (left <= 0) break
                // Экран перерисовывается раз в секунду, а звук в конце уходит плавно
                if (left / 1000 != (sleepLeftMs ?: 0) / 1000) sleepLeftMs = left
                if (left < 8000) exo.volume = volume * left / 8000
            }
            pause()
            // Не `changeSleep`: он отменил бы эту же работу
            sleep = Sleep.Off; sleepLeftMs = null; exo.volume = volume
            show(Tip(L("Таймер сна остановил просмотр")), 60)
        }
    }

    // Как идёт видео

    val stats: List<Pair<String, String>> get() {
        val s = session ?: return emptyList()
        fun mbit(bps: Double) = String.format(Locale.ROOT, "%.1f", bps / 1e6).replace(".", Format.comma) + L("\u00A0Мбит/с")
        val v = s.version
        return buildList {
            add(L("Как идёт") to if (s.decision?.video == "transcode") L("сервер перекодирует видео") else if (s.decision?.audio == "transcode") L("сервер перекодирует звук") else L("без изменений"))
            s.decision?.reason?.let { add(L("Почему") to it) }
            add(L("Файл") to listOfNotNull(v.label, Format.size(v.sizeBytes), if (v.durationMs > 0) mbit(v.sizeBytes * 8000.0 / v.durationMs) else null).joinToString(" · "))
            add(L("Видео") to listOfNotNull(Format.codec(v.codec), v.width?.let { "$it×${v.height}" }).joinToString(" · "))
            exo.videoFormat?.let { f -> if (f.width > 0) add(L("На экране") to "${f.width}×${f.height}") }
            enhancer.about?.let { add(L("Улучшение") to it) }
            audio?.let { add(L("Звук") to "${Format.audioName(it)} · ${Format.codec(it.codec)}") }
            add(L("Запас") to L("%@\u00A0с", maxOf(0, bufferedMs - positionMs) / 1000))
            if (!s.isLocal) add(L("Сеть") to mbit(meter.bitrateEstimate.toDouble()))
            add(L("Потеряно кадров") to "$dropped")
        }
    }
    private val dropped: Int get() = exo.videoDecoderCounters?.let { it.ensureUpdated(); it.droppedBufferCount } ?: 0

    fun skip() {
        val m = (offer as? Playback.Offer.Skip)?.marker ?: return
        undone += m.id
        seek(m.endMs)
        if (m.type == MarkerType.preview) return
        val n = (manualSkips[m.type] ?: 0) + 1
        manualSkips[m.type] = n
        // Третий пропуск подряд — предлагаем делать это самим, но не меняем настройку без согласия
        if (n == 3 && session?.let { Playback.mode(m.type, it.skip) } == SkipMode.ask)
            show(Tip(L("Пропускать «%@» автоматически в «%@»?", Format.marker(m.type).lowercase(), title), L("Пропускать"), enableAuto = m.type), 9)
    }
    fun act(n: Tip) {
        notice = null
        n.undoToMs?.let(::seek)
        val t = n.enableAuto ?: return
        val id = session?.title?.id ?: return
        scope.launch {
            try { api.call("PUT", "/api/titles/$id/prefs", body("skip" to mapOf(t.name to "auto"))); show(Tip(L("Готово: изменить можно в настройках"))) } catch (e: ApiError) { problem(e) }
        }
    }

    // Вместе

    /** Открывает комнату на том, что идёт сейчас */
    suspend fun startRoom() {
        val s = session ?: return
        if (together != null) return
        try {
            val r: Room = api.send("POST", "/api/rooms", s.episode?.let { body("titleId" to s.title.id, "episodeId" to it.id) } ?: body("titleId" to s.title.id))
            if (closed) return api.call("DELETE", "/api/rooms/${r.id}")
            ownRate = rate
            // Просмотр общий: таймер одного остановил бы всех
            changeSleep(Sleep.Off)
            val t = Together(r.id, true, this, app.me?.id)
            together = t
            t.join()
        } catch (e: ApiError) { problem(e) }
    }
    /** Дальше смотрим сами, с того же места */
    fun leaveRoom() {
        together?.leave()
        together = null
        pace(ownRate ?: 1f)
        ownRate = null
    }
    suspend fun closeRoom() {
        val id = together?.id ?: return
        try { api.call("DELETE", "/api/rooms/$id"); roomClosed() } catch (e: ApiError) { problem(e) }
    }
    fun roomClosed() {
        if (together == null) return
        leaveRoom()
        tell(L("Комната закрыта"))
    }
    /** Серию сменил кто-то в комнате, возможно и мы сами */
    fun follow(e: Episode) {
        val s = session ?: return
        if (s.episode?.id == e.id) return
        // Иначе комната позовёт снова раньше, чем начнётся открытие
        phase = Phase.Loading
        scope.launch { open(PlaybackRequest(titleId = s.title.id, episodeId = e.id, quality = request.quality)) }
    }
    fun tell(text: String) = show(Tip(text))
    /** Плеер закрывает весь экран, поэтому об ошибке говорит сам */
    fun problem(e: Throwable) { if (e is ApiError.Unauthorized) app.handle(e) else if (e !is CancellationException) tell(e.words) }

    val exactMs: Double get() = exo.currentPosition.toDouble()
    val seeking: Boolean get() = seekTargetMs != null
    /** Звук забрал звонок — тоже остановка, хотя плеер и собирается продолжить */
    val halted: Boolean get() = !exo.playWhenReady || exo.playbackSuppressionReason != Player.PLAYBACK_SUPPRESSION_REASON_NONE
    val running: Boolean get() = exo.isPlaying
    val atEnd: Boolean get() = durationMs > 0 && exactMs >= durationMs - 500 || exo.playbackState == Player.STATE_ENDED
    /** Есть с чем идти дальше: по этому комната решает, ждать ли нас */
    val canRun: Boolean get() = !seeking && (exo.playbackState == Player.STATE_READY || atEnd)
    fun run() { asked = true; askedAt = nowMs; exo.play() }
    fun halt() {
        if (!asked && halted) return
        asked = false; askedAt = nowMs
        exo.pause()
    }
    /** Соглашаемся с тем, что плеером уже распорядились мимо нас */
    fun agree() { asked = !halted }
    /** Догоняющая скорость, на выбор человека не влияет: `k` — поправка к скорости комнаты. От мелких поправок звук только дрожал бы */
    fun chase(k: Float) {
        val r = rate * k
        val now = exo.playbackParameters.speed
        if (!halted && now != r && (k == 1f || abs(now - r) > 0.011f)) exo.playbackParameters = PlaybackParameters(r)
    }

    private fun show(n: Tip, seconds: Int = 5) {
        notice = n
        scope.launch { delay(seconds * 1000L); if (notice?.id == n.id) notice = null }
    }

    suspend fun playNext() { session?.next?.takeIf { it.available }?.let { play(it) } }
    suspend fun play(e: Episode) {
        val s = session ?: return
        if (e.id == s.episode?.id || phase == Phase.Loading) return
        together?.let { if (it.room != null) return it.episode(e.id) }
        open(PlaybackRequest(titleId = s.title.id, episodeId = e.id, quality = request.quality))
    }

    private fun ended() {
        positionMs = durationMs
        report("ended")
        if (session?.next?.available == true && app.settings?.autoplayNext != false && !creditsDismissed && sleep != Sleep.End) scope.launch { playNext() }
        else app.go { app.closePlayer() }
    }

    // Дорожки

    /** `quiet` — выбрал не этот человек: остальным в комнате не повторяем */
    fun choose(a: AudioTrack, quiet: Boolean = false) {
        if (a.id == audioId) return
        audioId = a.id
        if (!quiet) { together?.voice(a.id); keepAudio() }
        if (applyAudio()) report(if (isPlaying) "playing" else "paused") else scope.launch { reopen { it.copy(audioTrackId = a.id) } }
    }
    /** Делает нынешнюю озвучку основной: с ней откроются и остальные серии */
    fun keepAudio() {
        val s = session ?: return
        val a = audio ?: return
        mainAudio = a.id
        if (s.isLocal) return
        scope.launch { try { api.call("PUT", "/api/titles/${s.title.id}/prefs", a.prefs(s.version.audio)) } catch (e: ApiError) { mainAudio = null; problem(e) } }
    }
    /** Переключает звук внутри открытого потока; false — нужна новая сессия. NAME в манифесте — это id дорожки */
    private fun applyAudio(): Boolean {
        val s = session ?: return true
        val id = audioId ?: return true
        val all = exo.currentTracks.groups.filter { it.type == C.TRACK_TYPE_AUDIO }.flatMap { g -> List(g.length) { n -> g to n } }
        if (all.isEmpty()) return true
        fun name(f: TrackFormat) = f.label ?: f.id?.substringAfterLast(':') ?: ""
        val (group, n) = Playback.audioIndex(id, s.version.audio, all.map { (g, n) -> name(g.getTrackFormat(n)) })?.let(all::get) ?: return s.version.audio.size <= 1
        if (!group.isTrackSelected(n)) exo.trackSelectionParameters = exo.trackSelectionParameters.buildUpon().setOverrideForType(TrackSelectionOverride(group.mediaTrackGroup, n)).build()
        return true
    }

    /** null — без субтитров */
    fun choose(t: SubtitleTrack?) {
        if (t?.id == subtitleId) return
        val s = session ?: return
        // Графические субтитры живут в самом кадре: включить и выключить их может только сервер
        if (t?.format == SubtitleFormat.bitmap || s.burnedSubtitleId != null) {
            if (s.isLocal) return tell(L("В\u00A0скачанном эти субтитры — часть кадра"))
            scope.launch { reopen { it.copy(subtitle = t?.let { x -> SubtitleChoice.Track(x.id) } ?: SubtitleChoice.Off) } }
            return
        }
        choseSubtitle = true
        subtitleId = t?.id
        loadCues()
        report(if (isPlaying) "playing" else "paused")
    }

    // Сдвиг виден сразу, сохраняется, когда перестали нажимать
    val subtitleOffset: Int get() = subtitleTrack?.let { shifts[it.id] ?: it.offsetMs } ?: 0
    /** Графические сервер впечатывает в кадр: их уже не сдвинуть */
    val canShiftSubtitles: Boolean get() = subtitleTrack?.let { it.format != SubtitleFormat.bitmap && it.id != session?.burnedSubtitleId } ?: false
    fun shiftSubtitles(to: Int) {
        val s = session ?: return
        val t = subtitleTrack ?: return
        val ms = to.coerceIn(-600_000, 600_000)
        shifts[t.id] = ms
        loadCuePart()
        cues = activeCues(positionMs)
        saving?.cancel()
        saving = scope.launch {
            delay(700)
            try { api.call("PUT", "/api/versions/${s.version.id}/subtitle-offset", body("trackId" to t.id, "ms" to ms)) } catch (e: ApiError) { if (!s.isLocal) problem(e) }
        }
    }
    private fun activeCues(ms: Int) = if (allCues.isEmpty()) emptyList() else VTT.active(allCues, ms - subtitleOffset)

    fun choose(v: Version) { scope.launch { reopen { it.copy(versionId = v.id, quality = Quality.original, audioTrackId = null, subtitle = SubtitleChoice.ByPreference) } } }
    fun choose(q: Quality) { scope.launch { reopen { it.copy(quality = q) } } }

    /** Новая сессия с того же места */
    private suspend fun reopen(change: (PlaybackRequest) -> PlaybackRequest) {
        val s = session ?: return
        val here = positionMs
        // Место просмотра сервер берёт из последнего отчёта
        sendReport("paused")
        open(change(PlaybackRequest(titleId = s.title.id, episodeId = s.episode?.id, versionId = s.version.id, audioTrackId = audioId,
            subtitle = subtitleId?.let { SubtitleChoice.Track(it) } ?: SubtitleChoice.Off, quality = s.quality)), here)
    }

    private fun loadCues() {
        cueJob?.cancel()
        allCues = emptyList(); cues = emptyList()
        cuePart = null; cueParts.clear()
        val track = subtitleTrack ?: return
        val path = track.vttUrl ?: return
        if (track.partMs != null) return loadCuePart()
        cueJob = scope.launch { fetchCues(path)?.let(::addCues) ?: show(Tip(L("Субтитры не загрузились"))) }
    }
    /** Файл ещё качается: берём кусок под текущим местом и следующий за ним */
    private fun loadCuePart() {
        val track = subtitleTrack ?: return
        val partMs = track.partMs?.takeIf { it > 0 } ?: return
        val path = track.vttUrl ?: return
        val now = maxOf(0, positionMs - subtitleOffset) / partMs
        if (now == cuePart) return
        cuePart = now
        cueJob?.cancel()
        cueJob = scope.launch {
            for (n in now..now + 1) if (n.toLong() * partMs < durationMs && n !in cueParts) {
                val parsed = fetchCues(path, n)
                if (parsed == null) {
                    // Кусок ещё не скачан: спросим снова, если за это время никуда не ушли
                    delay(5000)
                    cuePart = null
                    return@launch
                }
                cueParts += n
                addCues(parsed)
            }
        }
    }
    private fun addCues(parsed: List<Cue>) {
        allCues = VTT.merge(allCues, parsed)
        // На паузе время не идёт: показать реплику сразу
        cues = activeCues(positionMs)
    }
    private suspend fun fetchCues(path: String, part: Int? = null): List<Cue>? {
        val data = try { if (path.startsWith("file:")) withContext(Dispatchers.IO) { runCatching { File(Uri.parse(path).path!!).readBytes() }.getOrNull() } else api.raw("GET", path, listOf("part" to part)) } catch (_: ApiError) { null }
        return withContext(Dispatchers.Default) { data?.let { VTT.parse(it.decodeToString()) } }
    }

    // Отчёты

    private fun report(state: String) { scope.launch { sendReport(state) } }
    /** Пустой ответ — обычный: сказать серверу нечего */
    @Serializable private class Answer(val subtitles: Lossy<SubtitleTrack>? = null)
    private suspend fun sendReport(state: String) {
        val s = session ?: return
        lastReport = System.currentTimeMillis()
        if (remember(state)) return
        val b = body("positionMs" to positionMs, "state" to state, "audioTrackId" to audioId, "subtitleTrackId" to subtitleId, "health" to takeHealth()).toMutableMap()
        if (introduced != s.id) { introduced = s.id; b["about"] = about }
        val data = try { api.raw("POST", "/api/playback/${s.id}/progress", body = JsonObject(b)) } catch (_: ApiError) { return }
        if (data.isEmpty()) return
        try { api.decode<Answer>(data).subtitles?.let { joined(s.id, it) } } catch (_: ApiError) {}
    }
    /** Сервер нашёл субтитры, пока человек смотрел. Включаются сами, если он ничего не выбирал */
    private fun joined(id: String, found: List<SubtitleTrack>) {
        val s = session?.takeIf { it.id == id } ?: return
        val fresh = found.filter { x -> s.subtitles.none { it.id == x.id } }
        val one = fresh.firstOrNull() ?: return
        session = s.copy(subtitles = s.subtitles + fresh)
        if (subtitleId == null && !choseSubtitle) { subtitleId = one.id; loadCues() }
        tell(L("Нашлись субтитры: %@", Format.subtitleName(one)))
    }
    /** Что было с прошлого отчёта: выброшенные кадры и скорость сети считает сам плеер */
    private fun takeHealth(): JsonObject = health.take(nowMs, Health.Counted(dropped, meter.bitrateEstimate.toDouble(), lastError), bufferedMs - positionMs, rate, together?.takeIf { it.room != null }?.drift, pictureInPicture || !app.playerVisible)
    private val about = body("engine" to "ExoPlayer", "ua" to "DalyCinema, ${app.platform} ${Build.VERSION.RELEASE}, ${Build.MODEL}", "cores" to Runtime.getRuntime().availableProcessors())
    /** Скачанное запоминает место на устройстве */
    private fun remember(state: String): Boolean {
        val s = session?.takeIf { it.isLocal } ?: return false
        app.downloads.watched(s, positionMs, state)
        return true
    }
    private suspend fun stop(s: PlaybackSession) {
        if (s.isLocal) { remember("stopped"); return }
        try { api.call("POST", "/api/playback/${s.id}/stop", body("positionMs" to positionMs, "health" to takeHealth())) } catch (_: ApiError) {}
    }

    /** Дальше только титры, и следующей серии нет: досмотрел */
    val over: Boolean get() {
        val s = session ?: return false
        return s.next?.available != true && durationMs > 0 && positionMs >= (Playback.tailStart(s.markers, durationMs) ?: durationMs)
    }

    suspend fun close() {
        if (closed) return
        closed = true
        together?.leave()
        val s = session
        val last = s?.takeIf { !it.isLocal }?.let { takeHealth() }
        remote?.release(); remote = null
        exo.release()
        enhancer.close()
        scope.cancel()
        if (s == null) return
        if (s.isLocal) remember("stopped")
        else try { api.call("POST", "/api/playback/${s.id}/stop", body("positionMs" to positionMs, "health" to last)) } catch (_: ApiError) {}
    }
}
