package rest.daly.cinema.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.time.Instant
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.serialization.json.JsonObject
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.AudioTrack
import rest.daly.cinema.core.DiscoverItem
import rest.daly.cinema.core.Download
import rest.daly.cinema.core.DownloadState
import rest.daly.cinema.core.Episode
import rest.daly.cinema.core.Kind
import rest.daly.cinema.core.L
import rest.daly.cinema.core.PlaybackRequest
import rest.daly.cinema.core.RequestState
import rest.daly.cinema.core.Score
import rest.daly.cinema.core.Soundtrack
import rest.daly.cinema.core.SubtitleTrack
import rest.daly.cinema.core.TitleCard
import rest.daly.cinema.core.TitleDetail
import rest.daly.cinema.core.TitleFriend
import rest.daly.cinema.core.TitleRelease
import rest.daly.cinema.core.Version
import rest.daly.cinema.core.body

/** Данные страницы тайтла: общие для всех устройств. `seed` — что известно о недоступном тайтле с карточки витрины */
class TitleModel(id: String, val seed: DiscoverItem? = null) {
    /** Пустой, пока сервер заводит тайтл из витрины */
    var id by mutableStateOf(id)
        private set
    val detail = Loader<TitleDetail>()
    val similar = Loader<List<TitleCard>>()
    val episodes = mutableStateMapOf<Int, List<Episode>>()
    var episodesError by mutableStateOf<String?>(null)
        private set
    var season by mutableStateOf<Int?>(null)
    var inList by mutableStateOf(false)
        private set
    var liked by mutableStateOf(0)
        private set
    var score by mutableStateOf<Int?>(null)
        private set
    /** Кто из друзей смотрел: и строка о них, и средняя оценка */
    var friends by mutableStateOf<List<TitleFriend>>(emptyList())
        private set
    var soundtrack by mutableStateOf<Soundtrack?>(null)
        private set
    /** Версия, выбранная здесь: важна, когда у двух версий одна высота */
    var versionId by mutableStateOf<String?>(null)
        private set
    /** Раздача, которую открыли из списка: играть её, а не ту, что крупнее */
    private var releaseId: String? = null
    /** Начатая отсюда загрузка: ждём, когда появится что смотреть */
    var download by mutableStateOf<String?>(null)
        private set
    /** Просят показать раздачи; пока тайтл заводится, просьба ждёт */
    var wantsReleases by mutableStateOf(false)
        private set
    /** Серия, ради которой ищут раздачу */
    var wantsEpisode by mutableStateOf<Int?>(null)
        private set
    private var sought: Int? = null
    /** Окна заявки и слежения */
    var wantsAsk by mutableStateOf(false)
    var wantsFollow by mutableStateOf(false)
    var asking by mutableStateOf(false)
        private set

    fun openReleases(episode: Int? = null) { wantsEpisode = episode; wantsReleases = true }
    fun closeReleases() { sought = wantsEpisode; wantsEpisode = null; wantsReleases = false }

    /** Смотреть нечего. О тайтле витрины это известно до ответа сервера */
    val missing: Boolean get() = value?.let { !it.available } ?: (seed != null)
    val value: TitleDetail? get() = detail.value

    /** Просит зритель, и только то, о чём ещё не просил. Кому открыт выбор раздач, ищет сам */
    fun canAsk(app: AppModel): Boolean = app.me?.canAsk == true && value?.request?.state !in listOf(RequestState.pending, RequestState.approved, RequestState.declined)
    /** Вышло, но на сервере этого сезона ещё нет или он неполный */
    fun lacksEpisodes(now: Instant = Instant.now()): Boolean {
        val list = episodes[season ?: return false] ?: return false
        return value?.available == true && (list.isEmpty() || list.any { !it.available && it.aired(now) })
    }
    /** Фильм просят сразу, у сериала спрашивают сезоны */
    fun ask(app: AppModel) {
        if (asking) return
        if ((value?.card?.kind ?: seed?.kind) == Kind.series) { wantsAsk = true; return }
        asking = true
        app.go { if (settle(app)) app.ask(id, emptyList(), ""); asking = false }
    }
    val version: Version? get() = value?.rest?.let { r -> r.versions.firstOrNull { it.id == (versionId ?: r.selection?.versionId) } ?: r.versions.firstOrNull() }
    val audio: AudioTrack? get() { val all = version?.audio.orEmpty(); return all.firstOrNull { it.id == value?.rest?.selection?.audioTrackId } ?: all.firstOrNull { it.default } ?: all.firstOrNull() }
    val subtitle: SubtitleTrack? get() = version?.subtitles?.firstOrNull { it.id == value?.rest?.selection?.subtitleTrackId }

    private suspend fun fetch(app: AppModel, api: Api) = api.get<TitleDetail>("/api/titles/$id").without(app.me?.features)
    /** После какой перемены страница загружена: вернулись на неё — заново не грузим */
    private var fresh: Any? = null
    suspend fun refresh(app: AppModel) {
        val now = app.revision to app.turns[id]
        if (fresh == now && value != null) return
        load(app)
        fresh = now
    }
    suspend fun load(app: AppModel) {
        detail.load(app) { if (id.isEmpty() && seed != null) id = app.adopt(seed); fetch(app, it) }
        val d = value ?: return
        id = d.id
        inList = d.card.inList; liked = d.card.liked ?: 0; score = d.card.myScore
        if (season == null || d.rest.seasons.none { it.number == season }) season = d.rest.target?.season ?: d.rest.seasons.firstOrNull()?.number
        // Открытый сезон меняется на месте: пропади он на миг, страница прыгнула бы под пальцем
        episodes.keys.toList().forEach { if (it != season) episodes.remove(it) }
        loadEpisodes(app, again = true)
        // Старый сервер о друзьях не знает: строка не обязательна
        try { app.api?.get<List<TitleFriend>>("/api/titles/$id/friends")?.let { friends = it } } catch (_: ApiError) {}
        if (similar.value == null) similar.load(app) { it.get("/api/titles/$id/similar") }
    }
    /** Спрашивает экран, на котором саундтрек есть чем открыть. Не ответили — кнопки просто нет */
    suspend fun loadSoundtrack(app: AppModel) {
        if (soundtrack != null || value == null) return
        try { soundtrack = app.api?.get<Soundtrack.Answer>("/api/titles/$id/soundtrack")?.soundtrack } catch (_: ApiError) {}
    }
    suspend fun loadEpisodes(app: AppModel, season: Int? = this.season, again: Boolean = false) {
        val api = app.api ?: return
        if (season == null || !again && season in episodes || value?.card?.kind != Kind.series) return
        try { episodes[season] = api.get("/api/titles/$id/episodes", "season" to season); episodesError = null } catch (e: ApiError) { episodesError = e.words }
    }

    fun play(app: AppModel) = app.play(PlaybackRequest(titleId = id, episodeId = value?.rest?.target?.episodeId, versionId = versionId, releaseId = releaseId))
    fun play(app: AppModel, e: Episode) = app.play(PlaybackRequest(titleId = id, episodeId = e.id, releaseId = releaseId))
    /** После листа раздач: та серия, за которой пришли, иначе следующая */
    fun playSought(app: AppModel) {
        val e = episodes[season]?.firstOrNull { it.number == sought && it.available }
        if (e != null) play(app, e) else play(app)
    }
    /** Серия на сервере играет, остальную загрузчик может найти */
    fun canStart(app: AppModel, e: Episode, now: Instant = Instant.now()): Boolean = e.available || app.me?.canFind == true && e.aired(now)
    fun start(app: AppModel, e: Episode) { if (e.available) play(app, e) else if (canStart(app, e)) openReleases(e.number) }

    // Раздачи

    /** Отдаёт раздачу серверу. Для просмотра ждёт, пока он узнает список файлов и заведёт серии */
    suspend fun open(app: AppModel, r: TitleRelease, season: Int?, episode: Int?, keep: Boolean) {
        val api = app.api ?: throw CancellationException()
        val b = listOfNotNull("source" to r.source, "keep" to keep, "titleId" to id, season?.let { "season" to it }, episode?.let { "episode" to it })
        val d: Download = api.send("POST", "/api/downloads", body(*b.toTypedArray()), timeout = Api.PATIENT)
        if (keep) download = d.id else { waitForVideo(app, d.id, season, episode); versionId = null; releaseId = d.id }
        if (season != null) this.season = season
    }
    /** Смотреть можно и во время загрузки: страница обновится сама */
    suspend fun followDownload(app: AppModel) {
        try { waitForVideo(app, download ?: return) } catch (e: ApiError) { app.handle(e) }
        download = null
    }
    private suspend fun waitForVideo(app: AppModel, download: String, season: Int? = null, episode: Int? = null) {
        val api = app.api ?: throw CancellationException()
        repeat(60) {
            if (api.get<TitleDetail>("/api/titles/$id").rest.target != null) {
                if (season == null || episode == null) return load(app)
                if (api.get<List<Episode>>("/api/titles/$id/episodes", "season" to season).any { it.number == episode && it.available }) { this.season = season; return load(app) }
            }
            val d = api.get<List<Download>>("/api/downloads").firstOrNull { it.id == download }
            if (d?.state == DownloadState.error) throw ApiError.Server(0, "download", d.error ?: L("Раздача не открылась"))
            delay(2000)
        }
        throw ApiError.Offline(L("Раздача пока не отвечает. Попробуйте другую или зайдите позже"))
    }

    /** Кнопки работают сразу: действие дождётся, пока тайтл заведут */
    private suspend fun settle(app: AppModel): Boolean {
        if (id.isNotEmpty() || seed == null) return true
        return try { id = app.adopt(seed); true } catch (e: ApiError) { app.handle(e); false }
    }
    suspend fun toggleList(app: AppModel) {
        inList = !inList
        val on = inList
        inList = if (settle(app)) app.setInList(id, on) else !on
    }
    /** null — убрать. Видно сразу, а не приняли — возвращается прежнее */
    suspend fun setScore(app: AppModel, n: Int?) {
        if (!settle(app)) return
        val old = liked to score
        liked = Score.liked(n); score = n
        if (!app.score(id, n)) { liked = old.first; score = old.second }
    }
    suspend fun toggleWatched(app: AppModel) { if (settle(app)) app.setWatched(id, value?.card?.watched != true) }

    // Выбор дорожки запоминается для всего тайтла, а не для одного файла
    suspend fun choose(app: AppModel, audio: AudioTrack) = prefs(app, audio.prefs(version?.audio.orEmpty()))
    /** null — не сериал: помнить не для чего */
    val audioKept: Boolean? get() = if (value?.card?.kind == Kind.series) value?.rest?.prefs?.audioIndex != null else null
    fun keepAudio(app: AppModel) { audio?.let { app.go { choose(app, it) } } }
    /** null — без субтитров */
    suspend fun chooseSubtitle(app: AppModel, s: SubtitleTrack?) = prefs(app, body("subtitleMode" to if (s == null) "off" else if (s.forced) "forced" else "always", "subtitleLang" to s?.lang))
    suspend fun choose(app: AppModel, version: Version) { versionId = version.id; releaseId = null; prefs(app, body("versionHeight" to version.height, "release" to version.release)) }
    private suspend fun prefs(app: AppModel, b: JsonObject) {
        try { app.api?.call("PUT", "/api/titles/$id/prefs", b); detail.load(app) { fetch(app, it) } } catch (e: ApiError) { app.handle(e) }
    }
}

/** Что запомнить о выбранной дорожке */
fun AudioTrack.prefs(all: List<AudioTrack>): JsonObject = body("audioLang" to lang, "audioStudioId" to studioId, "dubType" to dubType.name, "audioName" to title, "audioIndex" to all.indexOfFirst { it.id == id }.takeIf { it >= 0 })
