import Foundation
import Observation

/// Данные страницы тайтла: общие для всех платформ.
@MainActor @Observable
final class TitleModel {
    /// Пустой, пока сервер заводит тайтл из витрины
    private(set) var id: String
    /// Что известно о недоступном тайтле с карточки витрины
    let seed: DiscoverItem?
    private(set) var detail = Loader<TitleDetail>()
    private(set) var similar = Loader<[TitleCard]>()
    private(set) var episodes: [Int: [Episode]] = [:]
    private(set) var episodesError: String?
    var season: Int?
    var inList = false
    private(set) var liked = 0
    private(set) var score: Int?
    /// Кто из друзей смотрел: и строка о них, и средняя оценка
    private(set) var friends: [TitleFriend] = []
    private(set) var soundtrack: Soundtrack?
    /// Версия, выбранная здесь: важна, когда у двух версий одна высота
    private(set) var versionId: String?
    /// Раздача, которую открыли из списка: играть её, а не ту, что крупнее
    private var releaseId: String?
    /// Начатая отсюда загрузка: ждём, когда появится что смотреть
    private(set) var download: String?
    /// Просят показать раздачи; пока тайтл заводится, просьба ждёт
    var wantsReleases = false {
        didSet { if !wantsReleases, oldValue { sought = wantsEpisode; wantsEpisode = nil } }
    }
    /// Серия, ради которой ищут раздачу
    var wantsEpisode: Int?
    @ObservationIgnored private var sought: Int?
    /// Окна заявки и слежения
    var wantsAsk = false
    var wantsFollow = false
    private(set) var asking = false

    init(id: String, seed: DiscoverItem? = nil) {
        self.id = id
        self.seed = seed
    }

    /// Смотреть нечего. О тайтле витрины это известно до ответа сервера
    var missing: Bool { value.map { !$0.available } ?? (seed != nil) }

    var value: TitleDetail? { detail.value }

    /// Просит зритель, и только то, о чём ещё не просил. Кому открыт выбор раздач, ищет сам
    func canAsk(_ app: AppModel) -> Bool {
        guard app.me?.canAsk == true else { return false }
        return ![.pending, .approved, .declined].contains(value?.request?.state)
    }
    /// Вышло, но на сервере этого сезона ещё нет или он неполный
    func lacksEpisodes(now: Date = .now) -> Bool {
        guard value?.available == true, let season, let list = episodes[season] else { return false }
        return list.isEmpty || list.contains { !$0.available && $0.aired(now) }
    }
    /// Фильм просят сразу, у сериала спрашивают сезоны
    func ask(_ app: AppModel) {
        guard !asking else { return }
        if (value?.card.kind ?? seed?.kind) == .series { wantsAsk = true; return }
        asking = true
        Task {
            if await settle(app) { _ = await app.ask(id, seasons: [], note: "") }
            asking = false
        }
    }
    var version: Version? {
        guard let r = value?.rest else { return nil }
        return r.versions.first { $0.id == (versionId ?? r.selection?.versionId) } ?? r.versions.first
    }
    var audio: AudioTrack? {
        let tracks = version?.audio ?? []
        return tracks.first { $0.id == value?.rest.selection?.audioTrackId } ?? tracks.first { $0.default } ?? tracks.first
    }
    var subtitle: SubtitleTrack? { version?.subtitles.first { $0.id == value?.rest.selection?.subtitleTrackId } }

    func load(_ app: AppModel) async {
        await detail.load(app) { [id, seed] in
            let id = if id.isEmpty, let seed { try await app.adopt(seed) } else { id }
            return try await $0.get("/api/titles/\(id)")
        }
        guard let d = value else { return }
        id = d.id
        inList = d.card.inList
        (liked, score) = (d.card.liked ?? 0, d.card.myScore)
        if season == nil || !d.rest.seasons.contains(where: { $0.number == season }) {
            season = d.rest.target?.season ?? d.rest.seasons.first?.number
        }
        episodes = [:]
        await loadEpisodes(app)
        // Старый сервер о друзьях не знает: строка не обязательна
        if let list: [TitleFriend] = try? await app.api?.get("/api/titles/\(id)/friends") { friends = list }
        if similar.value == nil { await similar.load(app) { [id] in try await $0.get("/api/titles/\(id)/similar") } }
    }

    /// Спрашивает экран, на котором саундтрек есть чем открыть. Не ответили — кнопки просто нет
    func loadSoundtrack(_ app: AppModel) async {
        guard soundtrack == nil, let id = value?.id, let a: Soundtrack.Answer = try? await app.api?.get("/api/titles/\(id)/soundtrack") else { return }
        soundtrack = a.soundtrack
    }

    func loadEpisodes(_ app: AppModel) async { await loadEpisodes(app, season) }
    func loadEpisodes(_ app: AppModel, _ season: Int?) async {
        guard let api = app.api, let season, episodes[season] == nil, value?.card.kind == .series else { return }
        do {
            episodes[season] = try await api.get("/api/titles/\(id)/episodes", ["season": String(season)])
            episodesError = nil
        } catch is CancellationError {} catch { episodesError = error.localizedDescription }
    }

    func play(_ app: AppModel) {
        guard let t = value?.rest.target else { return app.play(PlaybackRequest(titleId: id, versionId: versionId, releaseId: releaseId)) }
        app.play(PlaybackRequest(titleId: id, episodeId: t.episodeId, versionId: versionId, releaseId: releaseId))
    }
    /// После листа раздач: та серия, за которой пришли, иначе следующая
    func playSought(_ app: AppModel) {
        let e = season.flatMap { episodes[$0] }?.first { $0.number == sought && $0.available }
        if let e { play(app, e) } else { play(app) }
    }
    /// Серия на сервере играет, остальную загрузчик может найти
    func canStart(_ app: AppModel, _ e: Episode, now: Date = .now) -> Bool { e.available || (app.me?.canFind == true && e.aired(now)) }
    func start(_ app: AppModel, _ e: Episode) {
        guard !e.available else { return play(app, e) }
        guard canStart(app, e) else { return }
        wantsEpisode = e.number
        wantsReleases = true
    }
    func play(_ app: AppModel, _ e: Episode) { app.play(PlaybackRequest(titleId: id, episodeId: e.id, releaseId: releaseId)) }

    // MARK: Раздачи

    /// Отдаёт раздачу серверу. Для просмотра ждёт, пока он узнает список файлов и заведёт серии.
    func open(_ app: AppModel, _ r: TitleRelease, season: Int?, episode: Int?, keep: Bool) async throws {
        guard let api = app.api else { throw CancellationError() }
        var body: [String: JSONBody.Value] = ["source": .string(r.source), "keep": .bool(keep), "titleId": .string(id)]
        if let season { body["season"] = .int(season) }
        if let episode { body["episode"] = .int(episode) }
        let d: Download = try await api.send("POST", "/api/downloads", JSONBody(body), timeout: APIClient.patient)
        if keep { download = d.id } else {
            try await waitForVideo(app, d.id, season: season, episode: episode)
            (versionId, releaseId) = (nil, d.id)
        }
        if let season { self.season = season }
    }
    /// Смотреть можно и во время загрузки: страница обновится сама.
    func followDownload(_ app: AppModel) async {
        guard let download else { return }
        do { try await waitForVideo(app, download) } catch { if !Task.isCancelled { app.handle(error) } }
        if !Task.isCancelled { self.download = nil }
    }
    private func waitForVideo(_ app: AppModel, _ download: String, season: Int? = nil, episode: Int? = nil) async throws {
        guard let api = app.api else { throw CancellationError() }
        for _ in 0..<60 {
            let t: TitleDetail = try await api.get("/api/titles/\(id)")
            if t.rest.target != nil {
                guard let season, let episode else { return await load(app) }
                let list: [Episode] = try await api.get("/api/titles/\(id)/episodes", ["season": String(season)])
                if list.contains(where: { $0.number == episode && $0.available }) {
                    self.season = season
                    return await load(app)
                }
            }
            let all: [Download] = try await api.get("/api/downloads")
            if let d = all.first(where: { $0.id == download }), d.state == .error {
                throw APIError.server(status: 0, code: "download", message: d.error ?? L("Раздача не открылась"))
            }
            try await Task.sleep(for: .seconds(2))
        }
        throw APIError.offline(L("Раздача пока не отвечает. Попробуйте другую или зайдите позже"))
    }

    /// Кнопки работают сразу: действие дождётся, пока тайтл заведут
    private func settle(_ app: AppModel) async -> Bool {
        guard id.isEmpty, let seed else { return true }
        do { id = try await app.adopt(seed); return true } catch { app.handle(error); return false }
    }
    func toggleList(_ app: AppModel) async {
        inList.toggle()
        let on = inList
        guard await settle(app) else { inList = !on; return }
        inList = await app.setInList(id, on)
    }
    /// nil — убрать. Видно сразу, а не приняли — возвращается прежнее
    func setScore(_ app: AppModel, _ n: Int?) async {
        guard await settle(app) else { return }
        let old = (liked, score)
        (liked, score) = (Score.liked(n), n)
        if !(await app.score(id, n)) { (liked, score) = old }
    }
    func toggleWatched(_ app: AppModel) async {
        guard await settle(app) else { return }
        await app.setWatched(id, !(value?.card.watched ?? false))
    }

    // Выбор дорожки запоминается для всего тайтла, а не для одного файла
    func choose(_ app: AppModel, audio a: AudioTrack) async {
        await prefs(app, a.prefs(in: version?.audio ?? []))
    }
    /// nil — не сериал: помнить не для чего
    var audioKept: Bool? { value?.card.kind == .series ? value?.rest.prefs?.audioIndex != nil : nil }
    func keepAudio(_ app: AppModel) { if let audio { Task { await choose(app, audio: audio) } } }
    func choose(_ app: AppModel, subtitle s: SubtitleTrack?) async {
        await prefs(app, ["subtitleMode": .string(s == nil ? "off" : s!.forced ? "forced" : "always"), "subtitleLang": .maybe(s?.lang)])
    }
    func choose(_ app: AppModel, version v: Version) async {
        (versionId, releaseId) = (v.id, nil)
        await prefs(app, ["versionHeight": .int(v.height), "release": .maybe(v.release)])
    }
    private func prefs(_ app: AppModel, _ body: [String: JSONBody.Value]) async {
        do {
            try await app.api?.call("PUT", "/api/titles/\(id)/prefs", JSONBody(body))
            await detail.load(app) { [id] in try await $0.get("/api/titles/\(id)") }
        } catch { app.handle(error) }
    }
}
