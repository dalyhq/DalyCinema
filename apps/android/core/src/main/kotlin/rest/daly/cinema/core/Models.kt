package rest.daly.cinema.core

import java.time.Instant
import java.util.Locale
import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.encodeToJsonElement

// Модели повторяют apps/web/app/api/types.ts и apps/apple/Shared/Core/Models.swift. Терпимый разбор — в Lenient.kt.

/** Дата из ответа сервера */
typealias Date = @Serializable(InstantSerializer::class) Instant

// Перечисления: имя значения — то же, что у сервера

@Serializable(Kind.Raw::class) enum class Kind { movie, series; object Raw : LenientEnum<Kind>(entries, movie) }
@Serializable(Role.Raw::class) enum class Role { viewer, finder, downloader, approver, admin, unknown; object Raw : LenientEnum<Role>(entries, unknown) }
@Serializable(MarkerType.Raw::class) enum class MarkerType { recap, opening, ending, preview, credits, unknown; object Raw : LenientEnum<MarkerType>(entries, unknown) }
@Serializable(SkipMode.Raw::class) enum class SkipMode { ask, auto, never; object Raw : LenientEnum<SkipMode>(entries, ask) }
@Serializable(DubType.Raw::class) enum class DubType { original, dub, multi, two, single, author, unknown; object Raw : LenientEnum<DubType>(entries, unknown) }
@Serializable(SubtitleMode.Raw::class) enum class SubtitleMode { off, forced, auto, always; object Raw : LenientEnum<SubtitleMode>(entries, auto) }
@Serializable(Quality.Raw::class) enum class Quality(val rawValue: String) {
    original("original"), p1080("1080"), p720("720"), p480("480");
    object Raw : LenientEnum<Quality>(entries, original, { it.rawValue })
}
@Serializable(SubtitleFormat.Raw::class) enum class SubtitleFormat { ass, srt, vtt, bitmap; object Raw : LenientEnum<SubtitleFormat>(entries, vtt) }
@Serializable(HDR.Raw::class) enum class HDR { hdr10, hlg, dv, unknown; object Raw : LenientEnum<HDR>(entries, unknown) }
@Serializable(PlayState.Raw::class) enum class PlayState { start, resume, next, rewatch; object Raw : LenientEnum<PlayState>(entries, start) }
@Serializable(WatchStatus.Raw::class) enum class WatchStatus { watching, planned, completed, paused, dropped, unknown; object Raw : LenientEnum<WatchStatus>(entries, unknown) }
@Serializable(StreamMode.Raw::class) enum class StreamMode { direct, hls; object Raw : LenientEnum<StreamMode>(entries, hls) }
@Serializable(DownloadState.Raw::class) enum class DownloadState { metadata, queued, downloading, paused, importing, done, error, watch, unknown; object Raw : LenientEnum<DownloadState>(entries, unknown) }

// Вход

@Serializable data class AuthMethods(
    val serverName: String,
    val version: String,
    /** Язык названий и описаний на сервере */
    val language: String? = null,
    val oidc: OIDC? = null,
    val password: Boolean = false,
    /** Общий вход «Попробовать демо»: каждому свой временный гость */
    val demo: Boolean? = null,
    /** Вход по имени и паролю */
    val local: Boolean? = null,
) {
    @Serializable data class OIDC(val name: String)
}

/** Что включено на сервере. Старый сервер об этом молчит — значит, есть всё */
@Serializable data class Features(
    /** Поиск раздач, слежение, источники и компьютеры для них */
    val downloads: Boolean = true,
    /** Заявки */
    val requests: Boolean = true,
    /** Внешние каталоги. Выключены намеренно — ключ для них не просим */
    val catalogs: Boolean? = null,
    /** Есть что показать в разделе «Аниме» */
    val anime: Boolean? = null,
)

@Serializable data class Me(
    val id: String,
    /** Язык названий и описаний на сервере */
    val language: String? = null,
    val name: String,
    val email: String? = null,
    val avatarUrl: String? = null,
    val roles: Lossy<Role> = emptyList(),
    val settings: UserSettings,
    val limits: Limits? = null,
    /** Можно подключить свой компьютер; старый сервер о таком не знает */
    val ownAgent: Boolean? = null,
    /** Можно ставить себе плагины из каталога; старый сервер о таком не знает */
    val ownPlugins: Boolean? = null,
    /** Скачивать для просмотра без сети; старый сервер этого не умеет */
    val offline: Boolean? = null,
    val features: Features? = null,
    /** Можно удалить себя; старый сервер этого не умеет */
    val canDelete: Boolean? = null,
    /** Сервер принимает жалобы и умеет блокировать */
    val safety: Boolean? = null,
    /** Кто прочтёт «Сообщить о проблеме»: server — администратор, developers — ещё и разработчики. Нет — сообщать некуда */
    val problems: String? = null,
    /** Сбои приложения отправлять разработчикам: включил администратор */
    val errors: Boolean? = null,
) {
    /** 0 — просить нельзя */
    @Serializable data class Limits(val requestsPerWeek: Int? = null)

    /** Модули сервера: `has(Features::downloads)`. Всё, что от них зависит, спрашивает права ниже, а не сами модули */
    fun has(f: (Features) -> Boolean?): Boolean = features?.let(f) ?: true
    /** Оставлять раздачи на сервере, следить за тайтлами */
    val canDownload get() = has(Features::downloads) && roles.any { it == Role.downloader || it == Role.admin }
    val watches get() = Role.viewer in roles || Role.admin in roles
    /** Самому выбирать раздачу и сразу смотреть */
    val canFind get() = canDownload || has(Features::downloads) && Role.finder in roles
    /** Просит тот, кто сам не выбирает */
    val canAsk get() = has(Features::requests) && !canFind && limits?.requestsPerWeek != 0
    /** Решать заявки других */
    val canApprove get() = has(Features::requests) && roles.any { it == Role.approver || it == Role.admin }
    /** Подключить свой компьютер и общий компьютер сервера: они ходят за источниками */
    val canOwnAgent get() = has(Features::downloads) && ownAgent == true
    val canShareAgent get() = has(Features::downloads) && Role.admin in roles
    /** Есть ли человеку что делать на экране заявок */
    val usesRequests get() = canAsk || canApprove
}

@Serializable data class SkipSettings(val recap: SkipMode = SkipMode.ask, val opening: SkipMode = SkipMode.ask, val ending: SkipMode = SkipMode.ask, val credits: SkipMode = SkipMode.ask)

@Serializable data class UserSettings(
    val audioLangs: Lossy<String> = emptyList(),
    val audioStudios: Lossy<String> = emptyList(),
    /** Предлагали в любимые, а человек отказался */
    val dubsDeclined: Lossy<String>? = null,
    val subtitleLang: String? = null,
    val subtitleMode: SubtitleMode = SubtitleMode.auto,
    val skip: SkipSettings = SkipSettings(),
    val autoplayNext: Boolean = false,
    /** Друзья видят, что я смотрю; старый сервер об этом не знает */
    val friendsSee: Boolean? = null,
    /** Пока включена, друзья не видят, что я смотрю сейчас. Нет поля — сервер о ней не знает */
    val privateSession: Boolean? = null,
    /** «Сообщить о проблеме» уходит и разработчикам; старый сервер об этом не знает */
    val shareProblems: Boolean? = null,
    /** Прятать кадр, название и описание неначатых серий */
    val noSpoilers: Boolean? = null,
    /** Плагины ходят только через свой компьютер, без запасного пути */
    val onlyOwnAgent: Boolean? = null,
    val notify: NotifySettings? = null,
    val quality: Quality = Quality.original,
    // Старый сервер этого не присылает
    val player: PlayerSettings? = null,
    val upscale: UpscaleSettings? = null,
    val together: TogetherSettings? = null,
)

/** Свои компьютеры человека и на связи ли общий */
@Serializable data class OwnAgents(val allowed: Boolean = false, val max: Int, val computers: Lossy<Computer> = emptyList(), val shared: Shared? = null) {
    @Serializable data class Computer(val id: String, val name: String, val os: String? = null, val main: Boolean = false, val online: Boolean = false, val lastSeenAt: Date? = null)
    @Serializable data class Shared(val online: Boolean = false)
}

@Serializable data class DeviceStart(val deviceCode: String, val userCode: String, val verifyUrl: String, val intervalMs: Int, val expiresInMs: Int)
@Serializable data class DevicePoll(val status: String, val token: String? = null)
@Serializable data class Device(val id: String, val name: String, val platform: String, val current: Boolean = false, val lastSeenAt: Date)

// Каталог

@Serializable data class Page<T>(val items: Lossy<T> = emptyList(), val nextCursor: String? = null, val total: Int? = null)

@Serializable data class TitleCard(
    val id: String,
    val kind: Kind,
    val anime: Boolean = false,
    val title: String,
    val originalTitle: String? = null,
    val year: Int? = null,
    val rating: Double? = null,
    val ageRating: String? = null,
    val runtimeMs: Int? = null,
    val genres: Lossy<String> = emptyList(),
    val overview: String? = null,
    val poster: String? = null,
    val backdrop: String? = null,
    /** Название картинкой, на прозрачном фоне */
    val logo: String? = null,
    val seasonCount: Int? = null,
    val episodeCount: Int? = null,
    val hasDub: Boolean = false,
    val hasSubs: Boolean = false,
    val height: Int? = null,
    val inList: Boolean = false,
    val liked: Int? = null,
    val watched: Boolean = false,
    val reason: String? = null,
    /** Старый сервер статусов и оценок не знает */
    val myStatus: WatchStatus? = null,
    /** 1…10 */
    val myScore: Int? = null,
    val dub: DubMark? = null,
) {
    /** То, что о тайтле уже известно, пока сервер собирает настоящую страницу */
    constructor(d: DiscoverItem) : this(
        id = d.titleId ?: "", kind = d.kind, anime = d.anime, title = d.title, originalTitle = d.originalTitle, year = d.year, rating = d.rating,
        genres = d.genres, overview = d.overview, poster = d.posterUrl, backdrop = d.backdropUrl, logo = d.logo, reason = d.reason, dub = d.dub,
    )
}

@Serializable data class PlayTarget(
    val titleId: String,
    val episodeId: String? = null,
    val season: Int? = null,
    val episode: Int? = null,
    val episodeTitle: String? = null,
    val positionMs: Int,
    val durationMs: Int,
    val state: PlayState,
    /** Когда смотрел в последний раз, если до этой серии есть что вспомнить. Старый сервер об этом молчит */
    val recall: Date? = null,
) {
    val progress: Double get() = if (durationMs > 0) (positionMs.toDouble() / durationMs).coerceIn(0.0, 1.0) else 0.0
    val leftMs get() = maxOf(0, durationMs - positionMs)
    /** Серия, которую ещё не начинали */
    val unseen get() = episodeId != null && positionMs == 0 && state != PlayState.rewatch
}

@Serializable data class ContinueItem(val title: TitleCard, val target: PlayTarget, val still: String? = null) { val id get() = title.id }

/** Быстрый просмотр карточки */
@Serializable data class Glance(val card: TitleCard, val target: PlayTarget? = null, val trailer: Trailer? = null) {
    @Serializable data class Trailer(val url: String, val durationMs: Int? = null)
}

@Serializable(Shelf.Raw::class) data class Shelf(val id: String, val title: String, val reason: String? = null, val query: String? = null, val items: Items) {
    sealed interface Items {
        data class Resume(val items: List<ContinueItem>) : Items
        data class Titles(val items: List<TitleCard>) : Items
    }
    val isContinue get() = items is Items.Resume
    val isEmpty get() = when (items) { is Items.Resume -> items.items.isEmpty(); is Items.Titles -> items.items.isEmpty() }
    object Raw : Reader<Shelf>("Shelf", { o ->
        Shelf(o.must("id"), o.must("title"), o.maybe("reason"), o.maybe("query"), if (o.must<String>("kind") == "continue") Items.Resume(o.rows("items")) else Items.Titles(o.rows("items")))
    })
}

@Serializable data class Spotlight(val card: TitleCard, val target: PlayTarget) { val id get() = card.id }

/** `recap` — «Итоги года готовы» */
@Serializable(Home.Raw::class) data class Home(val spotlight: List<Spotlight> = emptyList(), val shelves: List<Shelf> = emptyList(), val recap: RecapInvite? = null) {
    // Приглашение — украшение: из-за него главная не пропадает
    object Raw : Reader<Home>("Home", { o -> Home(o.rows("spotlight"), o.rows("shelves"), o.soft("recap")) })
}

@Serializable data class Genre(val name: String, val count: Int) { val id get() = name }

@Serializable data class Person(val id: String, val name: String, val photo: String? = null, val role: String? = null, val job: String? = null)
@Serializable data class PersonDetail(val id: String, val name: String, val photo: String? = null, val bio: String? = null, val titles: Lossy<TitleCard> = emptyList())

@Serializable data class Episode(
    val id: String,
    val season: Int,
    val number: Int,
    val title: String? = null,
    val overview: String? = null,
    val still: String? = null,
    val durationMs: Int? = null,
    val available: Boolean = false,
    val hasDub: Boolean = false,
    val hasSubs: Boolean = false,
    val positionMs: Int? = null,
    val watched: Boolean = false,
    /** «2025-10-01»; у спецвыпусков бывает пустой */
    val airDate: String? = null,
    /** Снята не по первоисточнику; пересказ прежних */
    val filler: Boolean? = null,
    val recap: Boolean? = null,
) {
    /** Без даты считаем вышедшей, как и сайт */
    fun aired(now: Instant = Instant.now()): Boolean = airDate == null || airDate <= now.toString().take(10)
    /** Просмотренное и начатое человек уже видел */
    val unseen get() = !watched && (positionMs ?: 0) == 0
    /** Без того, что выдаёт сюжет */
    val bare get() = copy(title = null, overview = null)
    val progress: Double get() = if (watched || positionMs == null || durationMs == null || durationMs <= 0) 0.0 else minOf(1.0, positionMs.toDouble() / durationMs)
}
@Serializable data class Season(val id: String, val number: Int, val name: String? = null, val year: Int? = null, val episodeCount: Int, val watchedCount: Int? = null)

@Serializable data class AudioTrack(
    val id: String,
    val lang: String? = null,
    val langName: String,
    val studioId: String? = null,
    val studio: String? = null,
    val dubType: DubType,
    val title: String? = null,
    val codec: String,
    val channels: Int,
    val external: Boolean = false,
    val offsetMs: Int? = null,
    val default: Boolean = false,
)

@Serializable data class SubtitleTrack(
    val id: String,
    val lang: String? = null,
    val langName: String,
    val title: String? = null,
    val format: SubtitleFormat,
    val forced: Boolean = false,
    val sdh: Boolean = false,
    val external: Boolean = false,
    val default: Boolean = false,
    /** Есть только в сессии воспроизведения */
    val vttUrl: String? = null,
    /** Файл ещё качается: субтитры отдаются кусками такой длины */
    val partMs: Int? = null,
    /** Загрузил человек, а не нашёл сервер */
    val uploaded: Boolean = false,
    /** Нашёл сам сервер, пока смотрели */
    val found: Boolean? = null,
    /** Сдвиг этого зрителя, плюс — позже. Файл приходит без сдвига, сдвигает плеер */
    val offsetMs: Int? = null,
)

@Serializable data class Version(
    val id: String,
    val label: String,
    val width: Int? = null,
    val height: Int,
    /** Ступень качества: 1920×804 — это 1080 */
    val quality: Int? = null,
    val codec: String,
    val hdr: HDR? = null,
    val sizeBytes: Long,
    val durationMs: Int,
    val audio: Lossy<AudioTrack> = emptyList(),
    val subtitles: Lossy<SubtitleTrack> = emptyList(),
    /** Файл лежит в раздаче, а не в медиатеке */
    val streaming: Boolean = false,
    /** Из какой раздачи: выбор версии переходит по ней на другие серии */
    val release: String? = null,
    val video: Picture? = null,
) {
    /** Подробности о кадре. `stereo` — «sbs» или «ou», `sphere` — 180 или 360: есть, только если об этом говорит имя файла */
    @Serializable data class Picture(val fps: Double? = null, val stereo: String? = null, val half: Boolean? = null, val sphere: Int? = null)
    /** Каким показать кадр в кинозале шлема, пока человек не выбрал сам */
    val form: HallForm get() = HallForm.of(video?.stereo, video?.half, video?.sphere, width ?: 0, height)
}
/** Что запомнено для тайтла. Место дорожки есть только у выбранной человеком: она и основная для всех серий */
@Serializable data class TitlePrefs(val audioIndex: Int? = null)
@Serializable data class Selection(val versionId: String? = null, val audioTrackId: String? = null, val subtitleTrackId: String? = null)
@Serializable data class VersionsResponse(val versions: Lossy<Version> = emptyList(), val selection: Selection = Selection())

@Serializable data class FranchiseItem(
    val titleId: String,
    val title: String,
    val year: Int? = null,
    val relation: String? = null,
    val backdrop: String? = null,
    val current: Boolean = false,
    val watched: Boolean = false,
    val available: Boolean = false,
) { val id get() = titleId }

/** Страница тайтла: у сервера это карточка и остальное одним объектом */
@Serializable(TitleDetail.Raw::class) data class TitleDetail(
    val card: TitleCard,
    val rest: Rest = Rest(),
    /** Есть хотя бы одно видео. Старый сервер поля не знает: судим по тому, есть ли что включить */
    val available: Boolean = false,
    /** Своя заявка, а у загрузчика — и чужая, если она ждёт решения */
    val request: TitleRequest? = null,
    /** Видит только загрузчик */
    val follow: Follow? = null,
    /** Только у аниме, о котором уже спросили AniList */
    val anime: AnimeInfo? = null,
    val dubs: List<DubReach> = emptyList(),
    val premiere: Premiere? = null,
    val saga: SagaRef? = null,
) {
    @Serializable data class Rest(
        val nativeTitle: String? = null,
        val tagline: String? = null,
        val endYear: Int? = null,
        val countries: Lossy<String> = emptyList(),
        val studios: Lossy<String> = emptyList(),
        val target: PlayTarget? = null,
        val seasons: Lossy<Season> = emptyList(),
        val versions: Lossy<Version> = emptyList(),
        val selection: Selection? = null,
        val cast: Lossy<Person> = emptyList(),
        val crew: Lossy<Person> = emptyList(),
        val franchise: Lossy<FranchiseItem> = emptyList(),
        val prefs: TitlePrefs? = null,
        /** Оценки служб: прежний сервер их не присылает */
        val ratings: Lossy<ScoreFrom> = emptyList(),
    )
    val id get() = card.id

    /** Выключенный модуль мог оставить следы в базе: звать сразу после разбора, `api.get<TitleDetail>(…).without(api.features)` */
    fun without(features: Features?): TitleDetail = if (features == null) this else copy(
        card = card.copy(dub = card.dub?.shown(features)),
        request = request.takeIf { features.requests },
        follow = follow.takeIf { features.downloads },
        dubs = if (features.downloads) dubs else dubs.mapNotNull { it.onServer },
    )

    object Raw : Reader<TitleDetail>("TitleDetail", { o ->
        val rest = Wire.json.decodeFromJsonElement<Rest>(o)
        // Страница тайтла важнее отметок о ней
        TitleDetail(
            Wire.json.decodeFromJsonElement(o), rest, o.maybe("available") ?: (rest.target != null), o.soft("request"), o.soft("follow"), o.soft("animeInfo"),
            o.softRows("dubs"), o.soft("premiere"), o.soft("saga"),
        )
    })
}

@Serializable data class FoundEpisode(val titleId: String, val titleName: String, val episode: Episode) { val id get() = episode.id }
@Serializable data class SearchResult(val titles: Lossy<TitleCard> = emptyList(), val episodes: Lossy<FoundEpisode> = emptyList(), val people: Lossy<Person> = emptyList()) {
    val isEmpty get() = titles.isEmpty() && episodes.isEmpty() && people.isEmpty()
}

// Вне библиотеки

@Serializable data class DiscoverItem(
    val provider: String,
    /** Номер у источника описаний: у фильма и сериала может совпасть, поэтому в списках — `key` */
    val id: Int,
    val kind: Kind,
    val anime: Boolean = false,
    val title: String,
    val originalTitle: String? = null,
    val year: Int? = null,
    val overview: String? = null,
    val posterUrl: String? = null,
    val backdropUrl: String? = null,
    val logo: String? = null,
    val rating: Double? = null,
    val genres: Lossy<String> = emptyList(),
    /** Уже заведён на сервере */
    val titleId: String? = null,
    /** На сервере есть что смотреть */
    val available: Boolean = false,
    /** «Потому что вам понравилось: …» */
    val reason: String? = null,
    /** Насколько подходит, 0…100: только когда сервер уверен */
    val match: Int? = null,
    val dub: DubMark? = null,
    /** Фильм ещё не вышел в хорошем качестве */
    val premiere: Premiere? = null,
) {
    /** Почему посоветовали, одной строкой */
    val why: String? get() = listOfNotNull(match?.let { L("Подходит на %@\u00A0%%", it) }, reason).joinToString(" · ").ifEmpty { null }
    val key get() = "$provider/${kind.name}/$id"
}
@Serializable data class DiscoverResult(val items: Lossy<DiscoverItem> = emptyList())
@Serializable data class DiscoveredTitle(val id: String)

/** Раздел витрины. Название — `title`: `name` у перечислений Kotlin занято */
@Serializable enum class Scope {
    all, movies, series, anime;
    val title get() = when (this) { movies -> L("Фильмы"); series -> L("Сериалы"); anime -> L("Аниме"); all -> L("Каталог") }
}

@Serializable data class ExploreShelf(
    val id: String,
    val title: String,
    val reason: String? = null,
    val items: Lossy<DiscoverItem> = emptyList(),
    /** У полки есть своя страница */
    val more: Boolean = false,
    /** Полка с переключателем: первая — она сама */
    val choices: Lossy<ShelfChoice>? = null,
    /** То же по настроению: название и подпись остаются у полки свои */
    val tabs: Lossy<ShelfChoice>? = null,
) {
    /** Что показать переключателем; из одного выбирать нечего */
    val switches: List<ShelfChoice>? get() = listOfNotNull(choices, tabs).firstOrNull { it.size > 1 }
}
@Serializable data class Brand(val id: String, val name: String, val logoUrl: String? = null)

@Serializable data class Explore(
    /** false — нет ключа TMDB, полок меньше или нет совсем */
    val enabled: Boolean = false,
    val spotlight: Lossy<DiscoverItem> = emptyList(),
    val shelves: Lossy<ExploreShelf> = emptyList(),
    val brands: Lossy<Brand> = emptyList(),
    /** Только в разделе «Фильмы» */
    val sagas: Lossy<Saga>? = null,
)
/** Листать по `pages`: страница бывает короткой и пустой. total — сколько нашёл провайдер; его может не быть */
@Serializable data class ExplorePage(val title: String, val items: Lossy<DiscoverItem> = emptyList(), val page: Int, val pages: Int, val total: Int? = null)
@Serializable data class ExploreGenre(val id: String, val name: String)
/** Чем провайдер умеет отбирать каталог раздела; пусто или false — нечем */
@Serializable data class ExploreFields(val genres: Lossy<ExploreGenre> = emptyList(), val countries: Lossy<String> = emptyList(), val status: Boolean = false)
/** Варианты фильтров своего каталога: только те, что приложение показывает */
@Serializable data class Facets(val genres: Lossy<Value> = emptyList(), val countries: Lossy<Value> = emptyList(), val audioLangs: Lossy<Value> = emptyList()) {
    @Serializable data class Value(val value: String, val name: String)
}

@Serializable data class TitleRelease(
    val id: String,
    val title: String,
    val indexer: String,
    val sizeBytes: Long,
    val seeders: Int? = null,
    val height: Int? = null,
    /** Высота не названа, но это обычное, не HD, качество */
    val sd: Boolean? = null,
    /** BDRip, WEB-DL, DVDRip… */
    val rip: String? = null,
    val hdr: String? = null,
    val codec: String? = null,
    val voice: String? = null,
    val original: Boolean? = null,
    val langs: Lossy<String> = emptyList(),
    val subs: Lossy<String>? = null,
    val studios: Lossy<String> = emptyList(),
    val source: String,
    val seasons: Lossy<Int> = emptyList(),
    val episodes: Span? = null,
    val recommended: Boolean = false,
    /** Что внутри на самом деле, если сервер уже заглянул */
    val inside: Inside? = null,
    /** Почему сервер такую не взял бы */
    val rejected: String? = null,
) {
    @Serializable data class Span(val from: Int, val to: Int)
}
/** Что внутри раздачи: `checked` — прочитан сам файл, `silent` — раздающие не откликнулись, остальное — смотреть нечего */
@Serializable data class Inside(
    val state: String,
    val container: String? = null,
    val codec: String? = null,
    val bitrate: Int? = null,
    val audio: Lossy<Sound> = emptyList(),
    val subs: Lossy<Text> = emptyList(),
    /** Сколько видео в раздаче */
    val files: Int? = null,
) {
    /** name — подпись дорожки в файле, outer — отдельным файлом рядом с видео */
    @Serializable data class Sound(val lang: String? = null, val name: String? = null, val studio: String? = null, val voice: String? = null, val channels: Int? = null, val codec: String? = null, val outer: Boolean? = null)
    @Serializable data class Text(val lang: String? = null, val name: String? = null, val forced: Boolean? = null)
}

/** Событие живого ответа; незнакомые пропускаются */
sealed interface LiveEvent<out T> {
    data class Items<T>(val items: List<T>) : LiveEvent<T>
    @Serializable data class Look(val done: Int, val total: Int) : LiveEvent<Nothing>
    @Serializable data class End(val best: String? = null, val order: Lossy<String>? = null) : LiveEvent<Nothing>
    companion object {
        /** `api.events(…).mapNotNull { (name, data) -> LiveEvent.of(name, data, TitleRelease.serializer()) }` */
        fun <T> of(name: String, data: String, item: KSerializer<T>): LiveEvent<T>? = try {
            when (name) {
                "items" -> Items(Wire.json.decodeFromJsonElement(LossyList(item), Wire.json.decodeFromString<JsonObject>(data).getValue("items")))
                "look" -> Wire.json.decodeFromString<Look>(data)
                "end" -> Wire.json.decodeFromString<End>(data)
                else -> null
            }
        } catch (_: IllegalArgumentException) { throw ApiError.BadResponse() } catch (_: NoSuchElementException) { throw ApiError.BadResponse() }
    }
}
/** indexers — сколько источников включено */
@Serializable data class ReleaseList(val items: Lossy<TitleRelease> = emptyList(), val failed: Lossy<Failure> = emptyList(), val indexers: Int? = null) {
    @Serializable data class Failure(val indexer: String, val error: String, val code: String? = null) {
        /** Дело за человеком: подключить свой аккаунт или войти заново */
        val mine get() = code == "plugin_account" || code == "plugin_login"
    }
}

@Serializable data class Download(
    val id: String,
    val state: DownloadState,
    val error: String? = null,
    /** false — только просмотр */
    val keep: Boolean? = null,
    val titleId: String? = null,
    /** Можно ли убрать вместе с файлами */
    val removable: Boolean = false,
)

// Заявки и слежение

@Serializable(RequestState.Raw::class) enum class RequestState { pending, approved, declined, available, unknown; object Raw : LenientEnum<RequestState>(entries, unknown) }
@Serializable data class TitleRequest(
    val id: String,
    val title: TitleCard,
    val user: Author,
    /** Пусто — все сезоны */
    val seasons: Lossy<Int> = emptyList(),
    val note: String? = null,
    val state: RequestState,
    val reason: String? = null,
    val createdAt: Date,
) {
    @Serializable data class Author(val id: String, val name: String, val avatarUrl: String? = null)
}

@Serializable(FollowMode.Raw::class) enum class FollowMode { all, future, missing, season; object Raw : LenientEnum<FollowMode>(entries, all) }
@Serializable(FollowAction.Raw::class) enum class FollowAction { download, watch; object Raw : LenientEnum<FollowAction>(entries, download) }
@Serializable data class Follow(
    val mode: FollowMode,
    val season: Int? = null,
    /** Выбранный сезон и добавленные заявками */
    val seasons: Lossy<Int> = emptyList(),
    val action: FollowAction,
    val profileId: String? = null,
    val checkedAt: Date? = null,
    /** Сколько вышедшего ещё не найдено */
    val missing: Int,
)
@Serializable data class FollowSearch(val taken: Lossy<String> = emptyList(), val message: String)

// Подборки

@Serializable data class CollectionCard(
    val id: String,
    val title: String,
    val shared: Boolean = false,
    val mine: Boolean = false,
    val count: Int,
    val posters: Lossy<String> = emptyList(),
    /** Есть ли в ней тайтл, о котором спросили */
    val has: Boolean? = null,
)
@Serializable(CollectionDetail.Raw::class) data class CollectionDetail(val card: CollectionCard, val items: List<TitleCard> = emptyList()) {
    object Raw : Reader<CollectionDetail>("CollectionDetail", { o -> CollectionDetail(Wire.json.decodeFromJsonElement(o), o.rows("items")) })
}

// Уведомления

@Serializable(NoticeKind.Raw::class) enum class NoticeKind { episode, available, request, approved, declined, problem, friend, invite, advice, released, unknown; object Raw : LenientEnum<NoticeKind>(entries, unknown) }
/** href — страница сайта, к которой ведёт новость */
@Serializable data class Notice(val id: String, val kind: NoticeKind, val title: String, val text: String, val href: String, val image: String? = null, val at: Date, val read: Boolean = false)
@Serializable data class NoticeList(val unread: Int, val items: Lossy<Notice> = emptyList())

/** О чём и когда сообщать на устройства; в колокольчике остаётся всё. Виды — строками: сервер мог узнать новый раньше приложения */
@Serializable data class NotifySettings(val off: Lossy<String>? = null, val quiet: Quiet? = null) {
    /** Не беспокоить: ЧЧ:ММ в поясе человека, offset — его разница с Гринвичем в минутах */
    @Serializable data class Quiet(val from: String, val to: String, val zone: String? = null, val offset: Int? = null)

    fun wants(kinds: List<String>): Boolean = kinds.any { off?.contains(it) != true }
    fun set(kinds: List<String>, on: Boolean): NotifySettings = copy(off = (off ?: emptyList()).filter { it !in kinds } + if (on) emptyList() else kinds)
    companion object {
        fun minutes(clock: String): Int = clock.split(':').mapNotNull { it.toIntOrNull() }.let { if (it.size == 2) it[0] * 60 + it[1] else 0 }
        fun clock(minutes: Int): String = String.format(Locale.ROOT, "%02d:%02d", minutes / 60, minutes % 60)
    }
}
/** Устройство — это вход: вышли, и уведомления кончились. error — почему последнее не дошло */
@Serializable data class PushDevice(val id: String, val name: String, val platform: String, val current: Boolean = false, val lastSeenAt: Date, val error: String? = null)
/** apple — администратор вставил ключ Apple: без него приложению некуда писать */
@Serializable data class PushState(val apple: Boolean = false, val devices: Lossy<PushDevice> = emptyList())

// Воспроизведение

@Serializable data class ClientCaps(
    val platform: String,
    val video: Lossy<String> = emptyList(),
    val audio: Lossy<String> = emptyList(),
    val containers: Lossy<String> = emptyList(),
    val hdr: Boolean = false,
    val maxHeight: Int? = null,
    val maxChannels: Int? = null,
    val ass: Boolean = false,
)

/** Выбор субтитров в запросе: «по настройкам» и «без субтитров» — разные вещи */
sealed interface SubtitleChoice {
    data object ByPreference : SubtitleChoice
    data object Off : SubtitleChoice
    data class Track(val id: String) : SubtitleChoice
}

data class PlaybackRequest(
    val titleId: String,
    val episodeId: String? = null,
    val versionId: String? = null,
    /** Раздача, которую только что выбрали: играет её файл, даже если сервер его ещё не прочитал */
    val releaseId: String? = null,
    val audioTrackId: String? = null,
    val subtitle: SubtitleChoice = SubtitleChoice.ByPreference,
    val quality: Quality? = null,
    val caps: ClientCaps? = null,
) {
    /** Тело запроса. Собрано руками: Wire.json пустых полей не пишет, а `subtitleTrackId: null` значит «без субтитров» */
    val json: JsonObject get() {
        val rest = body("titleId" to titleId, "episodeId" to episodeId, "versionId" to versionId, "releaseId" to releaseId, "audioTrackId" to audioTrackId,
            "quality" to quality?.rawValue, "caps" to caps?.let { Wire.json.encodeToJsonElement(it) }).filterValues { it !is JsonNull }
        return JsonObject(when (subtitle) {
            SubtitleChoice.ByPreference -> rest
            SubtitleChoice.Off -> rest + ("subtitleTrackId" to JsonNull)
            is SubtitleChoice.Track -> rest + ("subtitleTrackId" to JsonPrimitive(subtitle.id))
        })
    }
}

@Serializable data class Marker(val id: String, val type: MarkerType, val startMs: Int, val endMs: Int, val confidence: Double, val verified: Boolean = false)
@Serializable data class Storyboard(val url: String, val width: Int, val height: Int, val columns: Int, val rows: Int, val intervalMs: Int, val count: Int)

@Serializable data class PlaybackSession(
    val id: String,
    val title: TitleCard,
    val episode: Episode? = null,
    val next: Episode? = null,
    val prev: Episode? = null,
    val mode: StreamMode,
    val url: String,
    val decision: Decision? = null,
    val quality: Quality,
    val qualities: Lossy<Quality> = emptyList(),
    val durationMs: Int,
    val positionMs: Int,
    val version: Version,
    val versions: Lossy<Version> = emptyList(),
    val selection: Selection,
    /** Играет озвучка, которую человек сделал основной */
    val audioKept: Boolean? = null,
    val subtitles: Lossy<SubtitleTrack> = emptyList(),
    val burnedSubtitleId: String? = null,
    val markers: Lossy<Marker> = emptyList(),
    val skip: SkipSettings = SkipSettings(),
    val storyboard: Storyboard? = null,
    val streaming: Boolean = false,
) {
    @Serializable data class Decision(val video: String, val audio: String, val reason: String? = null)
}

// Аниме

/** Сведения с AniList: следующая серия, персонажи, первоисточник */
@Serializable data class AnimeInfo(
    /** TV, TV_SHORT, MOVIE, ONA, OVA, SPECIAL */
    val format: String? = null,
    /** MANGA, LIGHT_NOVEL, ORIGINAL… */
    val source: String? = null,
    /** RELEASING, FINISHED, HIATUS, NOT_YET_RELEASED, CANCELLED */
    val status: String? = null,
    val announced: Boolean = false,
    val studios: Lossy<String> = emptyList(),
    val episodes: Int? = null,
    val next: Next? = null,
    val characters: Lossy<Character> = emptyList(),
    /** Сколько серий — филлеры и пересказы */
    val fillers: Int? = null,
) {
    /** season: null — такой серии у нас ещё не заведено */
    @Serializable data class Next(val airsAt: Date, val season: Int? = null, val episode: Int)
    @Serializable data class Actor(val personId: String? = null, val name: String, val photoUrl: String? = null)
    @Serializable data class Character(val name: String, val imageUrl: String? = null, val main: Boolean = false, val actor: Actor? = null)
}

/** Серия из расписания всего аниме: mine — в списке, смотрю или слежу; here — уже есть на сервере */
@Serializable data class Airing(val airsAt: Date, val episode: Int, val format: String? = null, val item: DiscoverItem, val mine: Boolean = false, val here: Boolean = false)
@Serializable data class AnimeSchedule(val ready: Boolean = false, val items: Lossy<Airing> = emptyList())
