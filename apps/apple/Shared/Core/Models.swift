import Foundation

// Модели повторяют apps/web/app/api/types.ts. Приложение обновляется реже сервера, поэтому разбор
// терпимый: незнакомое значение перечисления становится запасным, пропавший список — пустым.

/// Перечисление, которое не роняет разбор на новом значении сервера.
protocol LenientEnum: RawRepresentable, Codable, Hashable, Sendable where RawValue == String {
    static var fallback: Self { get }
}

extension LenientEnum {
    init(from decoder: any Decoder) throws {
        let raw = try decoder.singleValueContainer().decode(String.self)
        self = Self(rawValue: raw) ?? Self.fallback
    }
}

/// Элемент списка, который не разобрался, пропускается, а не портит весь ответ.
private struct Lossy<T: Decodable>: Decodable {
    let value: T?
    init(from decoder: any Decoder) throws { value = try? T(from: decoder) }
}

// Синтезированный Codable выбирает эти перегрузки как более точные
extension KeyedDecodingContainer {
    func decode<T: Decodable>(_ type: [T].Type, forKey key: Key) throws -> [T] {
        guard contains(key), try !decodeNil(forKey: key) else { return [] }
        return try decodeIfPresent([Lossy<T>].self, forKey: key)?.compactMap(\.value) ?? []
    }
    func decode(_ type: Bool.Type, forKey key: Key) throws -> Bool {
        (try? decodeIfPresent(Bool.self, forKey: key)) ?? false
    }
}

// MARK: Перечисления

enum Kind: String, LenientEnum { case movie, series; static let fallback = Kind.movie }
enum Role: String, LenientEnum { case viewer, finder, downloader, approver, admin, unknown; static let fallback = Role.unknown }
enum MarkerType: String, LenientEnum { case recap, opening, ending, preview, credits, unknown; static let fallback = MarkerType.unknown }
enum SkipMode: String, LenientEnum, CaseIterable { case ask, auto, never; static let fallback = SkipMode.ask }
enum DubType: String, LenientEnum { case original, dub, multi, two, single, author, unknown; static let fallback = DubType.unknown }
enum SubtitleMode: String, LenientEnum, CaseIterable { case off, forced, auto, always; static let fallback = SubtitleMode.auto }
enum Quality: String, LenientEnum, CaseIterable { case original, p1080 = "1080", p720 = "720", p480 = "480"; static let fallback = Quality.original }
enum SubtitleFormat: String, LenientEnum { case ass, srt, vtt, bitmap; static let fallback = SubtitleFormat.vtt }
enum HDR: String, LenientEnum { case hdr10, hlg, dv, unknown; static let fallback = HDR.unknown }
enum PlayState: String, LenientEnum { case start, resume, next, rewatch; static let fallback = PlayState.start }
enum WatchStatus: String, LenientEnum, CaseIterable { case watching, planned, completed, paused, dropped, unknown; static let fallback = WatchStatus.unknown }
enum StreamMode: String, LenientEnum { case direct, hls; static let fallback = StreamMode.hls }
enum DownloadState: String, LenientEnum { case metadata, queued, downloading, paused, importing, done, error, watch, unknown; static let fallback = DownloadState.unknown }

// MARK: Вход

struct AuthMethods: Codable, Hashable, Sendable {
    struct OIDC: Codable, Hashable, Sendable { var name: String }
    var serverName: String
    var version: String
    /// Язык названий и описаний на сервере
    var language: String?
    var oidc: OIDC?
    var password: Bool
    /// Общий вход «Попробовать демо»: каждому свой временный гость
    var demo: Bool?
    /// Вход по имени и паролю
    var local: Bool?
}

/// Что включено на сервере. Старый сервер об этом молчит — значит, есть всё.
struct Features: Codable, Hashable, Sendable {
    /// Поиск раздач, слежение, источники и компьютеры для них
    var downloads: Bool
    /// Заявки
    var requests: Bool
    /// Внешние каталоги. Выключены намеренно — ключ для них не просим
    var catalogs: Bool?
    /// Есть что показать в разделе «Аниме»
    var anime: Bool?
}
extension CodingUserInfoKey { static let features = CodingUserInfoKey(rawValue: "features")! }
extension Decoder {
    /// Выключенный модуль мог оставить следы в базе: в ответах сервера их пропускаем
    func has(_ f: KeyPath<Features, Bool>) -> Bool { (userInfo[.features] as? Features)?[keyPath: f] ?? true }
}

struct Me: Codable, Hashable, Sendable, Identifiable {
    var id: String
    /// Язык названий и описаний на сервере
    var language: String?
    var name: String
    var email: String?
    var avatarUrl: String?
    var roles: [Role]
    var settings: UserSettings
    var limits: Limits?
    /// Можно подключить свой компьютер; старый сервер о таком не знает
    var ownAgent: Bool?
    /// Можно ставить себе плагины из каталога; старый сервер о таком не знает
    var ownPlugins: Bool?
    struct Limits: Codable, Hashable, Sendable {
        /// 0 — просить нельзя
        var requestsPerWeek: Int?
    }
    /// Скачивать для просмотра без сети; старый сервер этого не умеет
    var offline: Bool?
    var features: Features?
    /// Можно удалить себя; старый сервер этого не умеет
    var canDelete: Bool?
    /// Гость демо-сервера: его вход живёт сутки
    var guest: Bool?
    /// Сервер принимает жалобы и умеет блокировать
    var safety: Bool?
    /// Кто прочтёт «Сообщить о проблеме»: `server` — администратор, `developers` — ещё и разработчики. Нет — сообщать некуда
    var problems: String?
    /// Сбои приложения отправлять разработчикам: включил администратор
    var errors: Bool?
    /// Модули сервера. Всё, что от них зависит, спрашивает права ниже, а не сами модули
    func has(_ f: KeyPath<Features, Bool>) -> Bool { features?[keyPath: f] ?? true }
    func has(_ f: KeyPath<Features, Bool?>) -> Bool { features?[keyPath: f] ?? true }
    /// Роль выдана, смотреть можно
    var enters: Bool { roles.contains { $0 == .viewer || $0 == .admin } }
    /// Оставлять раздачи на сервере, следить за тайтлами
    var canDownload: Bool { has(\.downloads) && roles.contains { $0 == .downloader || $0 == .admin } }
    /// Самому выбирать раздачу и сразу смотреть
    var canFind: Bool { canDownload || has(\.downloads) && roles.contains(.finder) }
    /// Просит тот, кто сам не выбирает
    var canAsk: Bool { has(\.requests) && !canFind && limits?.requestsPerWeek != 0 }
    /// Решать заявки других
    var canApprove: Bool { has(\.requests) && roles.contains { $0 == .approver || $0 == .admin } }
    /// Подключить свой компьютер и общий компьютер сервера: они ходят за источниками
    var canOwnAgent: Bool { has(\.downloads) && ownAgent == true }
    var canShareAgent: Bool { has(\.downloads) && roles.contains(.admin) }
    /// Есть ли человеку что делать на экране заявок
    var usesRequests: Bool { canAsk || canApprove }
}

struct SkipSettings: Codable, Hashable, Sendable {
    var recap: SkipMode = .ask
    var opening: SkipMode = .ask
    var ending: SkipMode = .ask
    var credits: SkipMode = .ask
}

struct UserSettings: Codable, Hashable, Sendable {
    var audioLangs: [String]
    var audioStudios: [String]
    /// Предлагали в любимые, а человек отказался
    var dubsDeclined: [String]?
    var subtitleLang: String?
    var subtitleMode: SubtitleMode
    var skip: SkipSettings
    var autoplayNext: Bool
    /// Друзья видят, что я смотрю; старый сервер об этом не знает
    var friendsSee: Bool?
    /// Пока включена, друзья не видят, что я смотрю сейчас. Нет поля — сервер о ней не знает
    var privateSession: Bool?
    /// «Сообщить о проблеме» уходит и разработчикам; старый сервер об этом не знает
    var shareProblems: Bool?
    /// Прятать кадр, название и описание неначатых серий
    var noSpoilers: Bool?
    /// Плагины ходят только через свой компьютер, без запасного пути
    var onlyOwnAgent: Bool?
    var notify: NotifySettings?
    var quality: Quality
    var upscale: UpscaleSettings?
    var together: TogetherSettings?
    var player: SpeedSettings?
}
/// Улучшение аниме: желание на все устройства. Чего не тянет это, помнит оно само
struct UpscaleSettings: Codable, Hashable, Sendable {
    var mode = UpscaleMode.off
    var clean = false
}

/// «Смотреть вместе»: чего человек не выбирал, то включено
struct TogetherSettings: Codable, Hashable, Sendable {
    var stickers: Bool?
    var stickerSound: Bool?
    /// Последние слова чата поверх видео
    var chatOver: Bool?
}
/// Из настроек плеера приложению нужна только скорость
struct SpeedSettings: Codable, Hashable, Sendable {
    var rememberSpeed: Bool?
    var speed: Double?
    /// С какой начинать просмотр
    var first: Float { rememberSpeed == true ? Float(min(4, max(0.25, speed ?? 1))) : 1 }
}
extension UserSettings {
    /// Своё правило тайтла остаётся в силе, меняется только то, что было общим
    static func skip(_ here: SkipSettings, was: SkipSettings, now: SkipSettings) -> SkipSettings {
        let one = { (k: KeyPath<SkipSettings, SkipMode>) in here[keyPath: k] == was[keyPath: k] ? now[keyPath: k] : here[keyPath: k] }
        return SkipSettings(recap: one(\.recap), opening: one(\.opening), ending: one(\.ending), credits: one(\.credits))
    }
}

/// Свои компьютеры человека и на связи ли общий
struct OwnAgents: Codable, Hashable, Sendable {
    struct Computer: Codable, Hashable, Sendable, Identifiable {
        var id: String
        var name: String
        var os: String?
        var main: Bool
        var online: Bool
        var lastSeenAt: Date?
    }
    struct Shared: Codable, Hashable, Sendable { var online: Bool }
    var allowed: Bool
    var max: Int
    var computers: [Computer]
    var shared: Shared?
}

struct DeviceStart: Codable, Hashable, Sendable {
    var deviceCode: String
    var userCode: String
    var verifyUrl: String
    var intervalMs: Int
    var expiresInMs: Int
}
struct DevicePoll: Codable, Sendable { var status: String; var token: String? }

struct Device: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var name: String
    var platform: String
    var current: Bool
    var lastSeenAt: Date
}

// MARK: Каталог

struct Page<T: Codable & Sendable>: Codable, Sendable {
    var items: [T]
    var nextCursor: String?
    var total: Int?
}

struct TitleCard: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var kind: Kind
    var anime: Bool
    var title: String
    var originalTitle: String?
    var year: Int?
    var rating: Double?
    var ageRating: String?
    var runtimeMs: Int?
    var genres: [String]
    var overview: String?
    var poster: String?
    var backdrop: String?
    /// Название картинкой, на прозрачном фоне
    var logo: String?
    var seasonCount: Int?
    var episodeCount: Int?
    var hasDub: Bool
    var hasSubs: Bool
    var height: Int?
    var inList: Bool
    var liked: Int?
    var watched: Bool
    var reason: String?
    /// Старый сервер статусов и оценок не знает
    var myStatus: WatchStatus?
    /// 1…10
    var myScore: Int?
    var dub: DubMark?
}

struct PlayTarget: Codable, Hashable, Sendable {
    var titleId: String
    var episodeId: String?
    var season: Int?
    var episode: Int?
    var episodeTitle: String?
    var positionMs: Int
    var durationMs: Int
    var state: PlayState
    /// Когда смотрел в последний раз, если до этой серии есть что вспомнить. Старый сервер об этом молчит
    var recall: Date? = nil

    var progress: Double { durationMs > 0 ? min(1, max(0, Double(positionMs) / Double(durationMs))) : 0 }
    var leftMs: Int { max(0, durationMs - positionMs) }
    /// Серия, которую ещё не начинали
    var unseen: Bool { episodeId != nil && positionMs == 0 && state != .rewatch }
}

struct ContinueItem: Codable, Hashable, Sendable, Identifiable {
    var title: TitleCard
    var target: PlayTarget
    var still: String?
    var id: String { title.id }
}

/// Быстрый просмотр карточки
struct Glance: Codable, Hashable, Sendable {
    struct Trailer: Codable, Hashable, Sendable { var url: String; var durationMs: Int? }
    var card: TitleCard
    var target: PlayTarget?
    var trailer: Trailer?
}

struct Shelf: Decodable, Hashable, Sendable, Identifiable {
    enum Items: Hashable, Sendable { case resume([ContinueItem]), titles([TitleCard]) }
    var id: String
    var title: String
    var reason: String?
    var query: String?
    var items: Items

    enum CodingKeys: CodingKey { case id, kind, title, reason, query, items }
    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        title = try c.decode(String.self, forKey: .title)
        reason = try c.decodeIfPresent(String.self, forKey: .reason)
        query = try c.decodeIfPresent(String.self, forKey: .query)
        items = try c.decode(String.self, forKey: .kind) == "continue"
            ? .resume(try c.decode([ContinueItem].self, forKey: .items))
            : .titles(try c.decode([TitleCard].self, forKey: .items))
    }
    var isContinue: Bool { if case .resume = items { true } else { false } }
    var isEmpty: Bool {
        switch items { case .resume(let i): i.isEmpty; case .titles(let i): i.isEmpty }
    }
}

struct Spotlight: Codable, Hashable, Sendable, Identifiable {
    var card: TitleCard
    var target: PlayTarget
    var id: String { card.id }
}

struct Home: Decodable, Hashable, Sendable {
    var spotlight: [Spotlight]
    var shelves: [Shelf]
    /// «Итоги года готовы»
    var recap: RecapInvite?

    private enum Key: CodingKey { case spotlight, shelves, recap }
    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        spotlight = try c.decode([Spotlight].self, forKey: .spotlight)
        shelves = try c.decode([Shelf].self, forKey: .shelves)
        // Приглашение — украшение: из-за него главная не пропадает
        recap = try? c.decodeIfPresent(RecapInvite.self, forKey: .recap)
    }
}

struct Genre: Codable, Hashable, Sendable, Identifiable { var name: String; var count: Int; var id: String { name } }

struct Person: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var name: String
    var photo: String?
    var role: String?
    var job: String?
}
struct PersonDetail: Codable, Hashable, Sendable { var id: String; var name: String; var photo: String?; var bio: String?; var titles: [TitleCard] }

struct Episode: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var season: Int
    var number: Int
    var title: String?
    var overview: String?
    var still: String?
    var durationMs: Int?
    var available: Bool
    var hasDub: Bool
    var hasSubs: Bool
    var positionMs: Int?
    var watched: Bool
    /// «2025-10-01»; у спецвыпусков бывает пустой
    var airDate: String?
    /// Снята не по первоисточнику; пересказ прежних
    var filler: Bool? = nil
    var recap: Bool? = nil

    /// Без даты считаем вышедшей, как и сайт
    func aired(_ now: Date) -> Bool { airDate.map { $0 <= now.formatted(.iso8601.year().month().day()) } ?? true }
    /// Просмотренное и начатое человек уже видел
    var unseen: Bool { !watched && (positionMs ?? 0) == 0 }
    /// Без того, что выдаёт сюжет
    var bare: Episode {
        var e = self
        (e.title, e.overview) = (nil, nil)
        return e
    }
    var progress: Double {
        guard !watched, let d = durationMs, d > 0, let p = positionMs else { return 0 }
        return min(1, Double(p) / Double(d))
    }
}
struct Season: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var number: Int
    var name: String?
    var year: Int?
    var episodeCount: Int
    var watchedCount: Int?
}

struct AudioTrack: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var lang: String?
    var langName: String
    var studioId: String?
    var studio: String?
    var dubType: DubType
    var title: String?
    var codec: String
    var channels: Int
    var external: Bool
    var offsetMs: Int?
    var `default`: Bool
}

struct SubtitleTrack: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var lang: String?
    var langName: String
    var title: String?
    var format: SubtitleFormat
    var forced: Bool
    var sdh: Bool
    var external: Bool
    var `default`: Bool
    /// Есть только в сессии воспроизведения
    var vttUrl: String?
    /// Файл ещё качается: субтитры отдаются кусками такой длины
    var partMs: Int?
    /// Загрузил человек, а не нашёл сервер
    var uploaded: Bool
    /// Нашёл сам сервер, пока смотрели
    var found: Bool?
    /// Сдвиг этого зрителя, плюс — позже. Файл приходит без сдвига, сдвигает плеер
    var offsetMs: Int?
}

struct Version: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var label: String
    var width: Int?
    var height: Int
    /// Ступень качества: 1920×804 — это 1080
    var quality: Int?
    var codec: String
    var hdr: HDR?
    var sizeBytes: Int
    var durationMs: Int
    var audio: [AudioTrack]
    var subtitles: [SubtitleTrack]
    /// Файл лежит в раздаче, а не в медиатеке
    var streaming: Bool
    /// Из какой раздачи: выбор версии переходит по ней на другие серии
    var release: String?
}
/// Что запомнено для тайтла. Место дорожки есть только у выбранной человеком: она и основная для всех серий.
struct TitlePrefs: Codable, Hashable, Sendable { var audioIndex: Int? }

struct Selection: Codable, Hashable, Sendable {
    var versionId: String?
    var audioTrackId: String?
    var subtitleTrackId: String?
}
struct VersionsResponse: Codable, Sendable { var versions: [Version]; var selection: Selection }

struct FranchiseItem: Codable, Hashable, Sendable, Identifiable {
    var titleId: String
    var title: String
    var year: Int?
    var relation: String?
    var backdrop: String?
    var current: Bool
    var watched: Bool
    var available: Bool
    var id: String { titleId }
}

/// TitleDetail extends TitleCard: карточка разбирается из того же объекта.
struct TitleDetail: Decodable, Hashable, Sendable, Identifiable {
    struct Rest: Codable, Hashable, Sendable {
        var nativeTitle: String?
        var tagline: String?
        var endYear: Int?
        var countries: [String]
        var studios: [String]
        var target: PlayTarget?
        var seasons: [Season]
        var versions: [Version]
        var selection: Selection?
        var cast: [Person]
        var crew: [Person]
        var franchise: [FranchiseItem]
        var prefs: TitlePrefs?
        /// Оценки служб: прежний сервер их не присылает
        var ratings: [ScoreFrom]
    }
    var card: TitleCard
    var rest: Rest
    /// Есть хотя бы одно видео. Старый сервер поля не знает: судим по тому, есть ли что включить
    var available: Bool
    /// Своя заявка, а у загрузчика — и чужая, если она ждёт решения
    var request: TitleRequest?
    /// Видит только загрузчик
    var follow: Follow?
    /// Только у аниме, о котором уже спросили AniList
    var anime: AnimeInfo?
    var dubs: [DubReach]
    var premiere: Premiere?
    var saga: SagaRef?
    var id: String { card.id }
    private enum CodingKeys: String, CodingKey { case available, request, follow, dubs, anime = "animeInfo", premiere, saga }
    init(from decoder: any Decoder) throws {
        card = try TitleCard(from: decoder)
        rest = try Rest(from: decoder)
        let c = try decoder.container(keyedBy: CodingKeys.self)
        available = try c.decodeIfPresent(Bool.self, forKey: .available) ?? (rest.target != nil)
        // Страница тайтла важнее отметок о ней
        request = decoder.has(\.requests) ? try? c.decodeIfPresent(TitleRequest.self, forKey: .request) : nil
        follow = decoder.has(\.downloads) ? try? c.decodeIfPresent(Follow.self, forKey: .follow) : nil
        anime = try? c.decodeIfPresent(AnimeInfo.self, forKey: .anime)
        dubs = (try? c.decode([DubReach].self, forKey: .dubs)) ?? []
        if !decoder.has(\.downloads) { dubs = dubs.compactMap(\.onServer) }
        premiere = try? c.decodeIfPresent(Premiere.self, forKey: .premiere)
        saga = try? c.decodeIfPresent(SagaRef.self, forKey: .saga)
    }
}

struct FoundEpisode: Codable, Hashable, Sendable, Identifiable { var titleId: String; var titleName: String; var episode: Episode; var id: String { episode.id } }
struct SearchResult: Codable, Hashable, Sendable {
    var titles: [TitleCard]
    var episodes: [FoundEpisode]
    var people: [Person]
    var isEmpty: Bool { titles.isEmpty && episodes.isEmpty && people.isEmpty }
}

// MARK: Вне библиотеки

struct DiscoverItem: Codable, Hashable, Sendable {
    var provider: String
    /// Номер у источника описаний: у фильма и сериала может совпасть, поэтому в списках — `key`
    var id: Int
    var kind: Kind
    var anime: Bool
    var title: String
    var originalTitle: String?
    var year: Int?
    var overview: String?
    var posterUrl: String?
    var backdropUrl: String?
    var logo: String?
    var rating: Double?
    var genres: [String] = []
    /// Уже заведён на сервере
    var titleId: String?
    /// На сервере есть что смотреть
    var available: Bool
    /// «Потому что вам понравилось: …»
    var reason: String?
    /// Насколько подходит, 0…100: только когда сервер уверен
    var match: Int?
    var dub: DubMark?
    /// Фильм ещё не вышел в хорошем качестве
    var premiere: Premiere?
    /// Почему посоветовали, одной строкой
    var why: String? {
        let s = [match.map { L("Подходит на \($0)\u{00A0}%") }, reason].compactMap(\.self).joined(separator: " · ")
        return s.isEmpty ? nil : s
    }
    var key: String { "\(provider)/\(kind.rawValue)/\(id)" }
}
struct DiscoverResult: Codable, Sendable { var items: [DiscoverItem] }
struct DiscoveredTitle: Codable, Sendable { var id: String }

extension TitleCard {
    /// То, что о тайтле уже известно, пока сервер собирает настоящую страницу
    init(_ d: DiscoverItem) {
        self.init(id: d.titleId ?? "", kind: d.kind, anime: d.anime, title: d.title, originalTitle: d.originalTitle, year: d.year, rating: d.rating,
                  genres: d.genres, overview: d.overview, poster: d.posterUrl, backdrop: d.backdropUrl, logo: d.logo, hasDub: false, hasSubs: false, inList: false,
                  watched: false, reason: d.reason, dub: d.dub)
    }
}

/// Раздел витрины
enum Scope: String, Codable, Hashable, Sendable {
    case all, movies, series, anime
    var name: String { switch self { case .movies: L("Фильмы"); case .series: L("Сериалы"); case .anime: L("Аниме"); case .all: L("Каталог") } }
}

struct ExploreShelf: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var title: String
    var reason: String?
    var items: [DiscoverItem]
    /// У полки есть своя страница
    var more: Bool
    /// Полка с переключателем: первая — она сама
    var choices: [ShelfChoice]?
    /// То же по настроению: название и подпись остаются у полки свои
    var tabs: [ShelfChoice]?
    /// Что показать переключателем; из одного выбирать нечего
    var switches: [ShelfChoice]? { [choices, tabs].compactMap(\.self).first { $0.count > 1 } }
}
struct Brand: Codable, Hashable, Sendable, Identifiable { var id: String; var name: String; var logoUrl: String? }

struct Explore: Codable, Hashable, Sendable {
    /// false — нет ключа TMDB, полок меньше или нет совсем
    var enabled: Bool
    var spotlight: [DiscoverItem]
    var shelves: [ExploreShelf]
    var brands: [Brand]
    /// Только в разделе «Фильмы»
    var sagas: [Saga]?
}
/// Листать по `pages`: страница бывает короткой и пустой.
/// total — сколько нашёл провайдер; его может не быть.
struct ExplorePage: Codable, Sendable { var title: String; var items: [DiscoverItem]; var page: Int; var pages: Int; var total: Int? }
struct ExploreGenre: Codable, Hashable, Sendable, Identifiable { var id: String; var name: String }
/// Чем провайдер умеет отбирать каталог раздела; пусто или false — нечем
struct ExploreFields: Codable, Hashable, Sendable { var genres: [ExploreGenre]; var countries: [String]; var status: Bool }
/// Варианты фильтров своего каталога: только те, что приложение показывает
struct Facets: Codable, Hashable, Sendable {
    struct Value: Codable, Hashable, Sendable { var value: String; var name: String }
    var genres: [Value]
    var countries: [Value]
    var audioLangs: [Value]
}

struct TitleRelease: Codable, Hashable, Sendable, Identifiable {
    struct Span: Codable, Hashable, Sendable { var from: Int; var to: Int }
    var id: String
    var title: String
    var indexer: String
    var sizeBytes: Int
    var seeders: Int?
    var height: Int?
    /// Высота не названа, но это обычное, не HD, качество
    var sd: Bool?
    /// BDRip, WEB-DL, DVDRip…
    var rip: String?
    var hdr: String?
    var codec: String?
    var voice: String?
    var original: Bool?
    var langs: [String]
    var subs: [String]?
    var studios: [String]
    var source: String
    var seasons: [Int]
    var episodes: Span?
    var recommended: Bool
    /// Что внутри на самом деле, если сервер уже заглянул
    var inside: Inside?
    /// Почему сервер такую не взял бы
    var rejected: String?
}
/// Что внутри раздачи: `checked` — прочитан сам файл, `silent` — раздающие не откликнулись, остальное — смотреть нечего.
struct Inside: Codable, Hashable, Sendable {
    struct Sound: Codable, Hashable, Sendable {
        var lang: String?
        /// Подпись дорожки в файле
        var name: String?
        var studio: String?
        var voice: String?
        var channels: Int?
        var codec: String?
        /// Отдельным файлом рядом с видео
        var outer: Bool?
    }
    struct Text: Codable, Hashable, Sendable { var lang: String?; var name: String?; var forced: Bool? }
    var state: String
    var container: String?
    var codec: String?
    var bitrate: Int?
    var audio: [Sound]
    var subs: [Text]
    /// Сколько видео в раздаче
    var files: Int?
}
/// Событие живого ответа; незнакомые пропускаются.
enum LiveEvent<T: Decodable & Sendable>: Sendable {
    struct Progress: Decodable, Hashable, Sendable { var done: Int; var total: Int }
    struct End: Decodable, Sendable { var best: String?; var order: [String]? }
    private struct Items: Decodable { var items: [T] }
    case items([T]), look(Progress), end(End)
    init?(_ name: String, _ data: Data) throws {
        switch name {
        case "items": self = .items(try APIClient.decoder.decode(Items.self, from: data).items)
        case "look": self = .look(try APIClient.decoder.decode(Progress.self, from: data))
        case "end": self = .end(try APIClient.decoder.decode(End.self, from: data))
        default: return nil
        }
    }
}
struct ReleaseList: Codable, Sendable {
    struct Failure: Codable, Hashable, Sendable {
        var indexer: String
        var error: String
        var code: String?
        /// Дело за человеком: подключить свой аккаунт или войти заново
        var mine: Bool { code == "plugin_account" || code == "plugin_login" }
    }
    var items: [TitleRelease]
    var failed: [Failure]
    /// Сколько источников включено
    var indexers: Int?
}

struct Download: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var state: DownloadState
    var error: String?
    /// false — только просмотр
    var keep: Bool?
    var titleId: String?
    /// Можно ли убрать вместе с файлами
    var removable: Bool
}

// MARK: Заявки и слежение

enum RequestState: String, LenientEnum { case pending, approved, declined, available, unknown; static let fallback = RequestState.unknown }
struct TitleRequest: Codable, Hashable, Sendable, Identifiable {
    struct Author: Codable, Hashable, Sendable { var id: String; var name: String; var avatarUrl: String? }
    var id: String
    var title: TitleCard
    var user: Author
    /// Пусто — все сезоны
    var seasons: [Int]
    var note: String?
    var state: RequestState
    var reason: String?
    var createdAt: Date
}

enum FollowMode: String, LenientEnum { case all, future, missing, season; static let fallback = FollowMode.all }
enum FollowAction: String, LenientEnum { case download, watch; static let fallback = FollowAction.download }
struct Follow: Codable, Hashable, Sendable {
    var mode: FollowMode
    var season: Int?
    /// Выбранный сезон и добавленные заявками
    var seasons: [Int]
    var action: FollowAction
    var profileId: String?
    var checkedAt: Date?
    /// Сколько вышедшего ещё не найдено
    var missing: Int
}
struct FollowSearch: Codable, Sendable { var taken: [String]; var message: String }

// MARK: Подборки

struct CollectionCard: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var title: String
    var shared: Bool
    var mine: Bool
    var count: Int
    var posters: [String]
    /// Есть ли в ней тайтл, о котором спросили
    var has: Bool?
}
struct CollectionDetail: Decodable, Hashable, Sendable {
    var card: CollectionCard
    var items: [TitleCard]
    private enum CodingKeys: CodingKey { case items }
    init(from decoder: any Decoder) throws {
        card = try CollectionCard(from: decoder)
        items = try decoder.container(keyedBy: CodingKeys.self).decode([TitleCard].self, forKey: .items)
    }
    init(card: CollectionCard, items: [TitleCard]) { self.card = card; self.items = items }
}

// MARK: Уведомления

enum NoticeKind: String, LenientEnum { case episode, available, request, approved, declined, problem, friend, invite, advice, released, unknown; static let fallback = NoticeKind.unknown }
struct Notice: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var kind: NoticeKind
    var title: String
    var text: String
    /// Страница сайта, к которой ведёт новость
    var href: String
    var image: String?
    var at: Date
    var read: Bool
}
struct NoticeList: Codable, Sendable { var unread: Int; var items: [Notice] }

/// О чём и когда сообщать на устройства; в колокольчике остаётся всё. Виды — строками: сервер мог узнать новый раньше приложения.
struct NotifySettings: Codable, Hashable, Sendable {
    /// Не беспокоить: ЧЧ:ММ в поясе человека, offset — его разница с Гринвичем в минутах
    struct Quiet: Codable, Hashable, Sendable { var from: String; var to: String; var zone: String?; var offset: Int? }
    var off: [String]?
    var quiet: Quiet?

    func wants(_ kinds: [String]) -> Bool { kinds.contains { off?.contains($0) != true } }
    mutating func set(_ kinds: [String], on: Bool) { off = (off ?? []).filter { !kinds.contains($0) } + (on ? [] : kinds) }
    static func minutes(_ clock: String) -> Int {
        let p = clock.split(separator: ":").compactMap { Int($0) }
        return p.count == 2 ? p[0] * 60 + p[1] : 0
    }
    static func clock(_ minutes: Int) -> String { String(format: "%02d:%02d", minutes / 60, minutes % 60) }
}
/// Устройство — это вход: вышли, и уведомления кончились.
struct PushDevice: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var name: String
    var platform: String
    var current: Bool
    var lastSeenAt: Date
    /// Почему последнее не дошло
    var error: String?
}
/// apple — администратор вставил ключ Apple: без него приложению некуда писать.
struct PushState: Codable, Hashable, Sendable { var apple: Bool; var devices: [PushDevice] }

// MARK: Воспроизведение

struct ClientCaps: Codable, Hashable, Sendable {
    var platform: String
    var video: [String]
    var audio: [String]
    var containers: [String]
    var hdr: Bool
    var maxHeight: Int?
    var maxChannels: Int?
    var ass: Bool
}

/// Выбор субтитров в запросе: «по настройкам» и «без субтитров» — разные вещи.
enum SubtitleChoice: Hashable, Sendable { case byPreference, off, track(String) }

struct PlaybackRequest: Encodable, Hashable, Sendable {
    var titleId: String
    var episodeId: String?
    var versionId: String?
    /// Раздача, которую только что выбрали: играет её файл, даже если сервер его ещё не прочитал
    var releaseId: String?
    var audioTrackId: String?
    var subtitle: SubtitleChoice = .byPreference
    var quality: Quality?
    var caps: ClientCaps?

    enum CodingKeys: CodingKey { case titleId, episodeId, versionId, releaseId, audioTrackId, subtitleTrackId, quality, caps }
    func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(titleId, forKey: .titleId)
        try c.encodeIfPresent(episodeId, forKey: .episodeId)
        try c.encodeIfPresent(versionId, forKey: .versionId)
        try c.encodeIfPresent(releaseId, forKey: .releaseId)
        try c.encodeIfPresent(audioTrackId, forKey: .audioTrackId)
        try c.encodeIfPresent(quality, forKey: .quality)
        try c.encodeIfPresent(caps, forKey: .caps)
        switch subtitle {
        case .byPreference: break
        case .off: try c.encodeNil(forKey: .subtitleTrackId)
        case .track(let id): try c.encode(id, forKey: .subtitleTrackId)
        }
    }
}

struct Marker: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var type: MarkerType
    var startMs: Int
    var endMs: Int
    var confidence: Double
    var verified: Bool
}

struct Storyboard: Codable, Hashable, Sendable {
    var url: String
    var width: Int
    var height: Int
    var columns: Int
    var rows: Int
    var intervalMs: Int
    var count: Int
}

struct PlaybackSession: Codable, Hashable, Sendable, Identifiable {
    struct Decision: Codable, Hashable, Sendable { var video: String; var audio: String; var reason: String? }
    var id: String
    var title: TitleCard
    var episode: Episode?
    var next: Episode?
    var prev: Episode?
    var mode: StreamMode
    var url: String
    var decision: Decision?
    var quality: Quality
    var qualities: [Quality]
    var durationMs: Int
    var positionMs: Int
    var version: Version
    var versions: [Version]
    var selection: Selection
    /// Играет озвучка, которую человек сделал основной
    var audioKept: Bool?
    var subtitles: [SubtitleTrack]
    var burnedSubtitleId: String?
    var markers: [Marker]
    var skip: SkipSettings
    var storyboard: Storyboard?
    var streaming: Bool
}

// MARK: Аниме

/// Сведения с AniList: следующая серия, персонажи, первоисточник.
struct AnimeInfo: Codable, Hashable, Sendable {
    struct Next: Codable, Hashable, Sendable {
        var airsAt: Date
        /// Нет — такой серии у нас ещё не заведено
        var season: Int?
        var episode: Int
    }
    struct Actor: Codable, Hashable, Sendable { var personId: String?; var name: String; var photoUrl: String? }
    struct Character: Codable, Hashable, Sendable {
        var name: String
        var imageUrl: String?
        var main: Bool
        var actor: Actor?
    }
    /// TV, TV_SHORT, MOVIE, ONA, OVA, SPECIAL
    var format: String?
    /// MANGA, LIGHT_NOVEL, ORIGINAL…
    var source: String?
    /// RELEASING, FINISHED, HIATUS, NOT_YET_RELEASED, CANCELLED
    var status: String?
    var announced: Bool
    var studios: [String]
    var episodes: Int?
    var next: Next?
    var characters: [Character]
    /// Сколько серий — филлеры и пересказы
    var fillers: Int?
}

/// Серия из расписания всего аниме.
struct Airing: Codable, Hashable, Sendable {
    var airsAt: Date
    var episode: Int
    var format: String?
    var item: DiscoverItem
    /// В списке, смотрю или слежу
    var mine: Bool
    /// Эта серия уже есть на сервере
    var here: Bool
}
struct AnimeSchedule: Codable, Sendable { var ready: Bool; var items: [Airing] }
