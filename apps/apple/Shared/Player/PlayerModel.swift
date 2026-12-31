import AVFoundation
import AVKit
import Foundation
import Observation
import OSLog

/// Одна «посадка в кресло»: сессия сервера, AVPlayer, дорожки, отметки, следующая серия.
@MainActor @Observable
final class PlayerModel {
    enum Phase: Equatable { case loading, ready, failed(String) }

    struct Tip: Equatable {
        var text: String
        var action: String?
        var undoToMs: Int?
        var enableAuto: MarkerType?
        var id = UUID()
    }

    @ObservationIgnored weak var app: AppModel?
    @ObservationIgnored let api: APIClient
    @ObservationIgnored let player = AVPlayer()
    @ObservationIgnored private var request: PlaybackRequest

    private(set) var phase: Phase = .loading
    /// Файл в раздаче, и сервер ждёт участников: до минуты
    private(set) var findingPeers = false
    private(set) var session: PlaybackSession?
    private(set) var isPlaying = false
    private(set) var isBuffering = false
    private(set) var positionMs = 0
    private(set) var bufferedMs = 0
    private(set) var audioId: String?
    private(set) var subtitleId: String?
    /// Субтитры выбрал или выключил сам человек: найденные позже его не перебивают
    private var choseSubtitle = false
    /// Дорожка, которую человек сделал основной для сериала
    private var mainAudio: String?
    /// nil — не сериал
    var audioKept: Bool? { session?.episode == nil ? nil : mainAudio != nil && mainAudio == audioId }
    private(set) var cues: [Cue] = []
    private(set) var rate: Float = 1
    static let speeds: [Float] = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2]
    /// Своя скорость до комнаты: вышли — вернулись к ней
    private var ownRate: Float?
    private(set) var offer: Playback.Offer = .none
    /// Кнопка «Пропустить» только что появилась: видна и без управления
    private(set) var offerFresh = false
    private(set) var nextLeftMs: Int?
    private(set) var notice: Tip?
    private(set) var externalPlayback = false
    /// Смотрим вместе: пауза, перемотка и серия — общие
    private(set) var together: Together?
    /// Сдвиги, поменянные в этом просмотре: дорожка — мс
    private var shifts: [String: Int] = [:]
    /// Видео показывает система, а не наш экран: реплики рисует тоже она
    var pictureInPicture = false { didSet { if oldValue != pictureInPicture { upscale.refresh(); Task { await applyCaptions() } } } }
    var creditsDismissed = false
    /// Таймер сна: через сколько минут остановиться или после этой серии
    enum Sleep: Hashable { case off, minutes(Int), end }
    static let sleeps: [Sleep] = [.off, .minutes(15), .minutes(30), .minutes(45), .minutes(60), .minutes(90), .end]
    private(set) var sleep = Sleep.off
    private(set) var sleepLeftMs: Int?
    @ObservationIgnored private var sleeping: Task<Void, Never>?
    /// Сведения о том, как идёт видео, — поверх кадра
    var showStats = false
    var volume: Float = 1 { didSet { player.volume = volume } }

    /// Картинка заполняет экран, края обрезаны
    var filled = false
    /// Стороны самой картинки: по ним стикеры у всех попадают в одно место
    private(set) var pictureAspect = 16.0 / 9

    @ObservationIgnored private(set) lazy var upscale = Upscaler(self)
    @ObservationIgnored private var health = Health(PlayerModel.nowMs)
    /// О каком сеансе уже рассказали, что это за устройство
    @ObservationIgnored private var introduced: String?
    @ObservationIgnored private var allCues: [Cue] = []
    @ObservationIgnored private var observers: [NSKeyValueObservation] = []
    @ObservationIgnored private var itemObservers: [NSKeyValueObservation] = []
    @ObservationIgnored private var timeToken: Any?
    @ObservationIgnored private var endTask: Task<Void, Never>?
    @ObservationIgnored private var cueTask: Task<Void, Never>?
    @ObservationIgnored private var cuePart: Int?
    @ObservationIgnored private var cueParts: Set<Int> = []
    @ObservationIgnored private var lastReport = Date.distantPast
    @ObservationIgnored private var pendingStartMs: Int?
    /// Место из ссылки: действует на первое открытие
    @ObservationIgnored private var startAt: Int?
    @ObservationIgnored private var seekTargetMs: Int?
    @ObservationIgnored private var undone: Set<String> = []
    @ObservationIgnored private var nextShownAtMs: Int?
    @ObservationIgnored private var manualSkips: [MarkerType: Int] = [:]
    @ObservationIgnored private var closed = false
    /// Последнее открытие: ответы прежних не в счёт
    @ObservationIgnored private var opening = 0
    @ObservationIgnored private var saving: Task<Void, Never>?
    /// Что мы сами просили у плеера и когда: по этому видно, что паузу нажали мимо нас
    @ObservationIgnored private(set) var asked = true
    @ObservationIgnored private(set) var askedAt = 0.0
    @ObservationIgnored private var masterLoader: MasterLoader?
    @ObservationIgnored private var onReady: [CheckedContinuation<Void, Never>] = []
    #if !os(tvOS) && !os(visionOS)
    @ObservationIgnored lazy var surface = PlayerSurfaceView(model: self)
    @ObservationIgnored private var remote: RemoteCommands?
    #endif

    init(api: APIClient, request: PlaybackRequest) {
        self.api = api
        self.request = request
        #if !os(visionOS)
        player.allowsExternalPlayback = true
        #endif
        player.automaticallyWaitsToMinimizeStalling = true
        #if os(iOS)
        player.audiovisualBackgroundPlaybackPolicy = .continuesIfPossible
        #endif
    }

    // MARK: Удобное для экрана

    var durationMs: Int { session?.durationMs ?? 0 }
    var title: String { session?.title.title ?? "" }
    var subtitle: String? { session?.episode.map(Format.episode) }
    var audio: AudioTrack? { session?.version.audio.first { $0.id == audioId } }
    var subtitleTrack: SubtitleTrack? { session?.subtitles.first { $0.id == subtitleId } }
    /// Версия с субтитрами сессии: у них есть адреса
    var version: Version? { session.map { s in var v = s.version; v.subtitles = s.subtitles; return v } }
    var currentMarker: Marker? { Playback.marker(at: positionMs, in: session?.markers ?? []) }

    // MARK: Начало и смена серии

    func start(room: (id: String, mine: Bool)? = nil, at: Int? = nil) async {
        #if !os(macOS)
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        #endif
        rate = app?.settings?.player?.first ?? 1
        observePlayer()
        #if !os(tvOS) && !os(visionOS)
        remote = RemoteCommands(model: self)
        #endif
        if let room {
            ownRate = rate
            let t = Together(id: room.id, leading: room.mine, player: self, me: app?.me?.id)
            together = t
            await t.join()
            // Пока входили, серию могли сменить
            if together != nil, let e = t.room?.episode?.id, e != request.episodeId { request = PlaybackRequest(titleId: request.titleId, episodeId: e) }
        }
        guard !closed, session == nil, phase == .loading, opening == 0 else { return }
        startAt = at
        await open(request)
    }

    func retry() async { await open(request) }

    private func open(_ r: PlaybackRequest) async {
        var r = r
        r.caps = Caps.current()
        request = r
        phase = .loading
        offer = .none
        nextLeftMs = nil
        nextShownAtMs = nil
        creditsDismissed = false
        notice = nil
        opening += 1
        let own = opening
        // Прежняя серия не должна звучать, пока открывается общая
        if together != nil { halt() }
        if let old = session { await stop(old) }
        #if !os(tvOS)
        // Скачанное играет без сервера, если не просят чего-то другого
        if together == nil, r.versionId == nil, r.releaseId == nil, r.audioTrackId == nil, r.quality == nil, r.subtitle == .byPreference,
           let s = app?.downloads.open(r) { return install(s) }
        #endif
        let wait = Task { await explainWait(r) }
        defer { wait.cancel(); if own == opening { findingPeers = false } }
        do {
            let s = try await create(r, own)
            guard !closed, own == opening else { await stop(s); return }
            install(s)
        } catch is CancellationError {} catch APIError.unauthorized { app?.handle(APIError.unauthorized) } catch {
            if own == opening { phase = .failed(error.localizedDescription) }
        }
    }

    /// Медленной раздаче даём несколько минут: каждый следующий запрос продолжает с того, что уже пришло.
    private func create(_ r: PlaybackRequest, _ own: Int) async throws -> PlaybackSession {
        for _ in 1..<6 {
            do { return try await api.send("POST", "/api/playback", r, timeout: APIClient.patient) }
            catch let e as APIError where e.isTorrentSlow && !closed && own == opening { try Task.checkCancellation() }
        }
        return try await api.send("POST", "/api/playback", r, timeout: APIClient.patient)
    }

    /// Из библиотеки видео открывается сразу. Задержались — узнаём, не из раздачи ли файл.
    private func explainWait(_ r: PlaybackRequest) async {
        try? await Task.sleep(for: .seconds(1.5))
        guard !Task.isCancelled, app?.me?.has(\.downloads) != false,
              let v: VersionsResponse = try? await api.get("/api/titles/\(r.titleId)/versions", ["episode": r.episodeId]), !Task.isCancelled else { return }
        let id = r.versionId ?? v.selection.versionId
        findingPeers = (v.versions.first { $0.id == id } ?? v.versions.first)?.streaming ?? false
    }

    private func install(_ s: PlaybackSession) {
        guard let url = api.resolve(s.url) else { phase = .failed(L("Сервер прислал неверный адрес")); return }
        session = s
        upscale.fresh()
        undone = []
        health.fresh(Self.nowMs)
        if let w = s.version.width, w > 0, s.version.height > 0 { pictureAspect = Double(w) / Double(s.version.height) }
        // В чужой комнате место — её, а не своё прежнее
        let from = together.flatMap { $0.leading || $0.room == nil ? nil : Int($0.position) } ?? startAt.map { min($0, max(0, s.durationMs - 5000)) } ?? s.positionMs
        startAt = nil
        positionMs = from
        bufferedMs = 0
        audioId = s.selection.audioTrackId ?? s.version.audio.first?.id
        subtitleId = s.selection.subtitleTrackId ?? s.burnedSubtitleId
        if s.audioKept == true { mainAudio = audioId }
        loadCues()

        var asset = AVURLAsset(url: url)
        #if os(tvOS)
        // Системное меню Apple TV показывает NAME дорожек человеку — подставляем подписи
        if s.mode == .hls, let loader = MasterLoader(url: url, names: Dictionary(s.version.audio.map { ($0.id, "\(Format.audioName($0)) · \(Format.audioMeta($0))") }, uniquingKeysWith: { a, _ in a })) {
            masterLoader = loader
            asset = loader.asset
        }
        #elseif os(visionOS)
        // Метки 180° и 360°, какие ставят камеры и видеосервисы: по ним система окружает фильмом зрителя
        if s.mode != .hls { asset = AVURLAsset(url: url, options: [AVURLAssetShouldParseExternalSphericalTagsKey: true]) }
        // Реплики рисует система: в том виде и размере, какой человек выбрал в настройках шлема
        if s.mode == .hls, var c = URLComponents(url: url, resolvingAgainstBaseURL: true) {
            c.queryItems = (c.queryItems ?? []) + [URLQueryItem(name: "captions", value: "1")]
            if let u = c.url, let loader = MasterLoader(url: u, names: Self.names(s)) {
                masterLoader = loader
                asset = loader.asset
            }
        }
        systemCaptions = false
        captionsReady = false
        #else
        if s.mode == .hls, var c = URLComponents(url: url, resolvingAgainstBaseURL: true) {
            c.queryItems = (c.queryItems ?? []) + [URLQueryItem(name: "captions", value: "1")]
            if let u = c.url { asset = AVURLAsset(url: u) }
        }
        #endif
        let item = AVPlayerItem(asset: asset)
        item.preferredForwardBufferDuration = 30
        #if os(tvOS) || os(visionOS)
        item.externalMetadata = Self.metadata(s)
        #endif
        observe(item)
        pendingStartMs = from > 1000 ? from : nil
        if let p = pendingStartMs { item.seek(to: Self.time(p), toleranceBefore: .zero, toleranceAfter: .positiveInfinity, completionHandler: nil) }
        player.defaultRate = rate
        // В комнате запускает она: когда готовы все
        let alone = together == nil
        askedAt = Self.nowMs
        asked = alone
        #if DEBUG
        if UserDefaults.standard.bool(forKey: "silent") {
            // Звук надо снять до старта: иначе плеер встанет на открытии звуковой очереди
            Task {
                if let g = try? await asset.loadMediaSelectionGroup(for: .audible) { item.select(nil, in: g) }
                player.replaceCurrentItem(with: item)
                if alone { player.play() }
            }
            lastReport = .now
            return
        }
        #endif
        player.replaceCurrentItem(with: item)
        if alone { player.play() }
        updateNowPlaying()
        lastReport = .now
    }

    private func observePlayer() {
        guard observers.isEmpty else { return }
        observers = [player.observe(\.timeControlStatus) { [weak self] _, _ in Task { @MainActor in self?.statusChanged() } }]
        #if !os(visionOS)
        observers.append(player.observe(\.isExternalPlaybackActive) { [weak self] p, _ in
            let on = p.isExternalPlaybackActive
            Task { @MainActor in
                self?.externalPlayback = on
                self?.upscale.refresh()
                await self?.applyCaptions()
            }
        })
        #endif
        timeToken = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 10), queue: .main) { [weak self] t in
            MainActor.assumeIsolated { self?.tick(Self.ms(t)) }
        }
    }

    private func observe(_ item: AVPlayerItem) {
        itemObservers = [
            item.observe(\.status) { [weak self] i, _ in
                let status = i.status
                let why = i.error?.localizedDescription
                Task { @MainActor in self?.itemChanged(status, why) }
            },
        ]
        endTask?.cancel()
        endTask = Task { [weak self] in
            for await _ in NotificationCenter.default.notifications(named: AVPlayerItem.didPlayToEndTimeNotification, object: item).map({ _ in () }) {
                self?.ended()
            }
        }
    }

    private func itemChanged(_ status: AVPlayerItem.Status, _ why: String?) {
        guard let item = player.currentItem else { return }
        switch status {
        case .readyToPlay:
            phase = .ready
            // Перекодированное видео могло сменить стороны: верим тому, что показывает плеер
            let shown = item.presentationSize
            if shown.width > 0, shown.height > 0 { pictureAspect = shown.width / shown.height }
            if let p = pendingStartMs, abs(Self.ms(item.currentTime()) - p) > 5000 { place(p) }
            askedAt = Self.nowMs
            pendingStartMs = nil
            upscale.refresh()
            Task { await applyAudio(); await applyCaptions() }
        case .failed:
            // Причину система называет на своём языке и для разработчика: ей место в журнале
            Logger(subsystem: "rest.daly.cinema", category: "player").error("item failed: \(why ?? "-", privacy: .public)")
            phase = .failed(L("Попробуйте ещё раз или выберите другое качество"))
        default: break
        }
    }

    private func statusChanged() {
        let was = isPlaying
        isPlaying = player.timeControlStatus != .paused
        isBuffering = player.timeControlStatus == .waitingToPlayAtSpecifiedRate
        health.state(playing: running, waiting: isBuffering && player.reasonForWaitingToPlay == .toMinimizeStalls, Self.nowMs)
        if was != isPlaying, phase == .ready { report(isPlaying ? "playing" : "paused") }
        updateNowPlaying()
    }

    // MARK: Время

    private func tick(_ ms: Int) {
        guard phase == .ready, let s = session, seekTargetMs == nil else { return }
        let c = activeCues(ms)
        if c != cues { cues = c }
        // Экран перерисовывается четыре раза в секунду, субтитры — точнее
        guard abs(ms - positionMs) >= 240 else { return }
        positionMs = ms
        loadCuePart()
        if let r = player.currentItem?.loadedTimeRanges.map(\.timeRangeValue).first(where: { $0.containsTime(Self.time(ms)) }) {
            bufferedMs = Self.ms(r.end)
        }
        updateOffer(s)
        if isPlaying, Date.now.timeIntervalSince(lastReport) >= 10 { report("playing") }
    }

    private func updateOffer(_ s: PlaybackSession) {
        var o = Playback.offer(at: positionMs, markers: s.markers, skip: s.skip, durationMs: s.durationMs, hasNext: s.next?.available == true)
        if case .autoSkip(let m) = o {
            // В комнате сами не прыгаем: перемотка там общая
            if undone.contains(m.id) || together != nil { o = .skip(m) } else {
                undone.insert(m.id)
                seek(to: m.endMs)
                show(Tip(text: L("\(Format.marker(m.type)): пропустили"), action: L("Вернуть"), undoToMs: m.startMs))
                o = .none
            }
        }
        if case .next = o {
            if creditsDismissed { o = .none } else {
                let from = nextShownAtMs ?? positionMs
                nextShownAtMs = from
                let auto = (app?.settings?.autoplayNext ?? true) && sleep != .end
                let left = Playback.countdownMs - (positionMs - from)
                nextLeftMs = auto ? max(0, left) : nil
                if auto, left <= 0 { Task { await playNext() } }
            }
        } else {
            nextShownAtMs = nil
            nextLeftMs = nil
        }
        if offer != o { offer = o }
        let fresh = if case .skip(let m) = o { positionMs - m.startMs < Playback.freshMs } else { false }
        if fresh != offerFresh { offerFresh = fresh }
    }

    // MARK: Управление

    func toggle() { player.timeControlStatus == .paused ? play() : pause() }
    func play() {
        if let together, together.room != nil { return together.play() }
        if atEnd { place(0) }
        run()
    }
    func pause() { if let together, together.room != nil { together.pause() } else { halt() } }

    func seek(to ms: Int) {
        if let together, together.room != nil { together.seek(to: Double(max(0, min(ms, max(0, durationMs - 500))))) } else { place(ms) }
    }

    /// Перематывает только здесь. quiet — поправка места, а не решение человека: серверу о ней знать незачем.
    func place(_ ms: Int, quiet: Bool = false) {
        let target = max(0, min(ms, max(0, durationMs - 500)))
        seekTargetMs = target
        positionMs = target
        health.seek(Self.nowMs)
        cues = activeCues(target)
        loadCuePart()
        nextShownAtMs = nil
        if let s = session, let tail = Playback.tailStart(s.markers, durationMs: s.durationMs), target < tail { creditsDismissed = false }
        askedAt = Self.nowMs
        player.seek(to: Self.time(target), toleranceBefore: .zero, toleranceAfter: quiet ? .zero : CMTime(value: 1, timescale: 4)) { [weak self] done in
            Task { @MainActor in
                guard let self, done || self.seekTargetMs == target else { return }
                if self.seekTargetMs == target { self.seekTargetMs = nil; self.askedAt = Self.nowMs }
                self.updateNowPlaying()
            }
        }
        if let s = session { updateOffer(s) }
        if !quiet { report(isPlaying ? "playing" : "paused") }
    }
    func jump(_ seconds: Int) { seek(to: positionMs + seconds * 1000) }

    /// В комнате скорость одна на всех
    func setRate(_ r: Float) {
        if let together { return together.setRate(Double(r)) }
        pace(r)
        // Скорость комнаты — не своя, её не запоминаем
        if app?.settings?.player?.rememberSpeed == true { Task { await app?.updateSettings(JSONBody(["player": .object(["speed": .double(Double(r))])])) } }
    }
    /// Настройки поменяли, хоть и на другом устройстве. Звук, качество и скорость посреди серии не трогаем.
    func settingsChanged(from was: UserSettings? = nil) {
        if let was, let now = app?.settings, was.skip != now.skip, let s = session {
            session?.skip = UserSettings.skip(s.skip, was: was.skip, now: now.skip)
        }
        upscale.refresh()
    }
    func pace(_ r: Float) {
        rate = r
        player.defaultRate = r
        if isPlaying { player.rate = r }
        upscale.refresh()
        updateNowPlaying()
    }

    // MARK: Таймер сна

    func setSleep(_ s: Sleep) {
        sleeping?.cancel()
        sleep = s
        sleepLeftMs = nil
        player.volume = volume
        guard case .minutes(let m) = s else { return }
        let until = Date.now.addingTimeInterval(Double(m) * 60)
        sleepLeftMs = m * 60_000
        sleeping = Task { [weak self] in
            while true {
                guard (try? await Task.sleep(for: .milliseconds(500))) != nil, let self else { return }
                let left = Int(until.timeIntervalSinceNow * 1000)
                guard left > 0 else { break }
                // Экран перерисовывается раз в секунду, а звук в конце уходит плавно
                if left / 1000 != (sleepLeftMs ?? 0) / 1000 { sleepLeftMs = left }
                if left < 8000 { player.volume = volume * Float(left) / 8000 }
            }
            guard let self else { return }
            pause()
            setSleep(.off)
            show(Tip(text: L("Таймер сна остановил просмотр")), seconds: 60)
        }
    }

    // MARK: Как идёт видео

    var stats: [(name: String, value: String)] {
        guard let s = session else { return [] }
        let item = player.currentItem
        let log = item?.accessLog()?.events ?? []
        let mbit = { (bps: Double) in String(format: "%.1f", bps / 1e6).replacing(".", with: Format.comma) + L("\u{00A0}Мбит/с") }
        let v = s.version
        var out = [(L("Как идёт"), s.decision?.video == "transcode" ? L("сервер перекодирует видео") : s.decision?.audio == "transcode" ? L("сервер перекодирует звук") : L("без изменений"))]
        if let why = s.decision?.reason { out.append((L("Почему"), why)) }
        out.append((L("Файл"), [v.label, Format.size(v.sizeBytes), v.durationMs > 0 ? mbit(Double(v.sizeBytes) * 8000 / Double(v.durationMs)) : nil].compactMap { $0 }.joined(separator: " · ")))
        out.append((L("Видео"), [Format.codec(v.codec), v.width.map { "\($0)×\(v.height)" }].compactMap { $0 }.joined(separator: " · ")))
        if let p = item?.presentationSize, p.width > 0 { out.append((L("На экране"), "\(Int(p.width))×\(Int(p.height))")) }
        if let a = audio { out.append((L("Звук"), "\(Format.audioName(a)) · \(Format.codec(a.codec))")) }
        out.append((L("Запас"), L("\(max(0, bufferedMs - positionMs) / 1000)\u{00A0}с")))
        if let up = upscale.stats { out.append((L("Улучшение"), up)) }
        if let n = log.last?.observedBitrate, n > 0 { out.append((L("Сеть"), mbit(n))) }
        out.append((L("Потеряно кадров"), String(log.reduce(0) { $0 + max(0, $1.numberOfDroppedVideoFrames) })))
        return out
    }

    func skip() {
        guard case .skip(let m) = offer else { return }
        undone.insert(m.id)
        seek(to: m.endMs)
        guard m.type != .preview else { return }
        manualSkips[m.type, default: 0] += 1
        // Третий пропуск подряд — предлагаем делать это самим, но не меняем настройку без согласия
        if manualSkips[m.type] == 3, session.map({ Playback.mode(m.type, $0.skip) == .ask }) == true {
            show(Tip(text: L("Пропускать «\(Format.marker(m.type).lowercased())» автоматически в «\(title)»?"), action: L("Пропускать"), enableAuto: m.type), seconds: 9)
        }
    }

    func act(on n: Tip) {
        notice = nil
        if let ms = n.undoToMs { seek(to: ms) }
        if let t = n.enableAuto, let id = session?.title.id {
            Task {
                do {
                    try await api.call("PUT", "/api/titles/\(id)/prefs", JSONBody(["skip": .object([t.rawValue: .string("auto")])]))
                    show(Tip(text: L("Готово: изменить можно в настройках")))
                } catch { app?.handle(error) }
            }
        }
    }

    // MARK: Вместе

    /// Открывает комнату на том, что идёт сейчас.
    func startRoom() async {
        guard together == nil, let s = session else { return }
        do {
            let r: Room = try await api.send("POST", "/api/rooms", JSONBody(["titleId": .string(s.title.id)].merging(s.episode.map { ["episodeId": .string($0.id)] } ?? [:]) { $1 }))
            guard !closed else { return try await api.call("DELETE", "/api/rooms/\(r.id)") }
            ownRate = rate
            // Просмотр общий: таймер одного остановил бы всех
            setSleep(.off)
            let t = Together(id: r.id, leading: true, player: self, me: app?.me?.id)
            together = t
            await t.join()
        } catch { problem(error) }
    }
    /// Дальше смотрим сами, с того же места.
    func leaveRoom() {
        together?.leave()
        together = nil
        pace(ownRate ?? 1)
        ownRate = nil
    }
    func closeRoom() async {
        guard let id = together?.id else { return }
        do { try await api.call("DELETE", "/api/rooms/\(id)"); roomClosed() } catch { problem(error) }
    }
    func roomClosed() {
        guard together != nil else { return }
        leaveRoom()
        tell(L("Комната закрыта"))
    }
    /// Серию сменил кто-то в комнате, возможно и мы сами.
    func follow(_ e: Episode) {
        guard let s = session, s.episode?.id != e.id else { return }
        Task { await open(PlaybackRequest(titleId: s.title.id, episodeId: e.id, quality: request.quality)) }
    }
    func tell(_ text: String) { show(Tip(text: text)) }
    /// Плеер закрывает весь экран, поэтому об ошибке говорит сам
    private func problem(_ e: any Error) { if case APIError.unauthorized = e { app?.handle(e) } else if !(e is CancellationError) { tell(e.localizedDescription) } }

    private static var nowMs: Double { Date.now.timeIntervalSince1970 * 1000 }
    var exactMs: Double { let t = player.currentTime(); return t.isNumeric ? t.seconds * 1000 : 0 }
    var seeking: Bool { seekTargetMs != nil }
    var halted: Bool { player.timeControlStatus == .paused }
    var running: Bool { player.timeControlStatus == .playing }
    var atEnd: Bool { durationMs > 0 && exactMs >= Double(durationMs - 500) }
    /// Есть с чем идти дальше: по этому комната решает, ждать ли нас
    var canRun: Bool {
        guard !seeking, let i = player.currentItem else { return false }
        if running || i.isPlaybackLikelyToKeepUp || i.isPlaybackBufferFull { return true }
        // Короткий хвост загружен целиком: «хватит ли буфера» система тогда не отвечает
        return i.loadedTimeRanges.contains { $0.timeRangeValue.containsTime(i.currentTime()) && $0.timeRangeValue.end.seconds > Double(durationMs) / 1000 - 1 }
    }
    func run() { asked = true; askedAt = Self.nowMs; player.play() }
    func halt() {
        guard asked || !halted else { return }
        (asked, askedAt) = (false, Self.nowMs)
        player.pause()
    }
    /// Соглашаемся с тем, что плеером уже распорядились мимо нас
    func agree() { asked = !halted }
    /// Догоняющая скорость: на выбор человека не влияет
    /// `k` — поправка к скорости комнаты.
    /// Каждая смена скорости у AVPlayer — запинка в 10–15 мс: от мелких поправок он терял бы больше, чем догнал.
    func chase(_ k: Float) {
        let r = rate * k
        if !halted, player.rate != r, k == 1 || abs(player.rate - r) > 0.011 { player.rate = r }
    }

    private func show(_ n: Tip, seconds: Double = 5) {
        notice = n
        Task {
            try? await Task.sleep(for: .seconds(seconds))
            if notice?.id == n.id { notice = nil }
        }
    }

    func playNext() async {
        guard let n = session?.next, n.available else { return }
        await play(n)
    }
    func play(_ e: Episode) async {
        guard let s = session, e.id != s.episode?.id, phase != .loading else { return }
        if let together, together.room != nil { return together.episode(e.id) }
        await open(PlaybackRequest(titleId: s.title.id, episodeId: e.id, quality: request.quality))
    }

    private func ended() {
        positionMs = durationMs
        report("ended")
        if session?.next?.available == true, app?.settings?.autoplayNext ?? true, !creditsDismissed, sleep != .end {
            Task { await playNext() }
        } else {
            Task { await app?.closePlayer() }
        }
    }

    // MARK: Дорожки

    /// `quiet` — выбрал не этот человек: остальным в комнате не повторяем
    func choose(audio a: AudioTrack, quiet: Bool = false) {
        guard a.id != audioId else { return }
        audioId = a.id
        if !quiet { together?.voice(a.id); keepAudio() }
        Task {
            if await applyAudio() { report(isPlaying ? "playing" : "paused") } else { await reopen { $0.audioTrackId = a.id } }
        }
    }

    /// Делает нынешнюю озвучку основной: с ней откроются и остальные серии.
    func keepAudio() {
        guard let s = session, let a = audio else { return }
        mainAudio = a.id
        Task { do { try await api.call("PUT", "/api/titles/\(s.title.id)/prefs", JSONBody(a.prefs(in: s.version.audio))) } catch { mainAudio = nil; problem(error) } }
    }

    /// NAME из манифеста, то есть id дорожки. displayName не годится: там язык на языке системы.
    private func optionId(_ o: AVMediaSelectionOption) async -> String {
        let title = AVMetadataItem.metadataItems(from: o.commonMetadata, filteredByIdentifier: .commonIdentifierTitle).first
        let name = (try? await title?.load(.stringValue)) ?? o.displayName
        return masterLoader?.id(for: name) ?? name
    }

    /// Переключает звук внутри открытого потока; false — нужна новая сессия.
    @discardableResult
    private func applyAudio() async -> Bool {
        guard let id = audioId, let s = session, let item = player.currentItem else { return true }
        guard let group = try? await item.asset.loadMediaSelectionGroup(for: .audible), item == player.currentItem else { return s.version.audio.count <= 1 }
        var names: [String] = []
        for o in group.options { names.append(await optionId(o)) }
        guard let i = Playback.audioIndex(id, tracks: s.version.audio, options: names) else { return s.version.audio.count <= 1 }
        #if DEBUG
        // Спящий Mac не отдаёт звук, и время в плеере стоит; `-silent YES` проверяет остальное без звука
        if UserDefaults.standard.bool(forKey: "silent") { return true }
        #endif
        item.select(group.options[i], in: group)
        return true
    }

    /// В «картинке в картинке» и по AirPlay слоя с репликами нет: включаем ту же дорожку внутри потока.
    private func applyCaptions() async {
        #if os(visionOS)
        guard let item = player.currentItem else { return }
        guard let group = try? await item.asset.loadMediaSelectionGroup(for: .legible), item == player.currentItem else { return captionsReady = true }
        var ids: [String] = []
        for o in group.options { ids.append(await optionId(o)) }
        guard item == player.currentItem else { return }
        // Сдвинуть дорожку внутри потока нельзя: сдвинутые реплики рисуем сами
        let i = subtitleOffset == 0 ? subtitleId.flatMap { ids.firstIndex(of: $0) } : nil
        systemCaptions = i != nil
        item.select(i.map { group.options[$0] }, in: group)
        captionsReady = true
        #elseif !os(tvOS)
        guard let item = player.currentItem, let group = try? await item.asset.loadMediaSelectionGroup(for: .legible) else { return }
        var ids: [String] = []
        for o in group.options { ids.append(await optionId(o)) }
        guard item == player.currentItem else { return }
        let i = pictureInPicture || externalPlayback ? subtitleId.flatMap { ids.firstIndex(of: $0) } : nil
        item.select(i.map { group.options[$0] }, in: group)
        #endif
    }

    #if os(visionOS)
    /// Реплики сейчас рисует система: свой слой молчит
    private(set) var systemCaptions = false
    /// До первой раздачи дорожек выбор в плеере — не выбор человека
    private var captionsReady = false

    /// Подписи дорожек для системного меню: у каждой своя, иначе не узнать, что выбрали
    private static func names(_ s: PlaybackSession) -> [String: String] {
        var (out, taken) = ([String: String](), Set<String>())
        let all = s.version.audio.map { ($0.id, "\(Format.audioName($0)) · \(Format.audioMeta($0))") }
            + s.subtitles.map { ($0.id, [Format.subtitleName($0), Format.subtitleMeta($0)].filter { !$0.isEmpty }.joined(separator: " · ")) }
        for (id, name) in all where out[id] == nil {
            let own = taken.contains(name) ? (2...).lazy.map { "\(name) \($0)" }.first { !taken.contains($0) } ?? id : name
            taken.insert(own)
            out[id] = own
        }
        return out
    }

    /// Субтитры сменили в системном меню.
    func syncCaptions() async {
        guard phase == .ready, captionsReady, session?.burnedSubtitleId == nil, let item = player.currentItem, let s = session,
              let group = try? await item.asset.loadMediaSelectionGroup(for: .legible), item == player.currentItem else { return }
        let o = item.currentMediaSelection.selectedMediaOption(in: group)
        // Реплики рисуем сами — в потоке ничего и не выбрано
        guard o != nil || systemCaptions else { return }
        let id = if let o { await optionId(o) } else { String?.none }
        guard item == player.currentItem, id != subtitleId, id == nil || s.subtitles.contains(where: { $0.id == id }) else { return }
        choose(subtitle: s.subtitles.first { $0.id == id })
    }
    #endif

    #if os(tvOS) || os(visionOS)
    /// Озвучку здесь выбирают в системном меню: узнаём, что выбрал человек.
    func syncAudio() async {
        guard phase == .ready, let item = player.currentItem, let s = session,
              let group = try? await item.asset.loadMediaSelectionGroup(for: .audible), item == player.currentItem,
              let o = item.currentMediaSelection.selectedMediaOption(in: group) else { return }
        let name = await optionId(o)
        let i = group.options.firstIndex(of: o)
        let track = s.version.audio.first { $0.id == name } ?? (group.options.count == s.version.audio.count ? i.map { s.version.audio[$0] } : nil)
        guard let track, track.id != audioId else { return }
        audioId = track.id
        together?.voice(track.id)
        keepAudio()
        report(isPlaying ? "playing" : "paused")
    }
    #endif

    func choose(subtitle t: SubtitleTrack?) {
        guard t?.id != subtitleId else { return }
        // Графические субтитры живут в самом кадре: включить и выключить их может только сервер
        if t?.format == .bitmap || session?.burnedSubtitleId != nil {
            if session?.isLocal == true { return tell(L("В\u{00A0}скачанном эти субтитры — часть кадра")) }
            Task { await reopen { $0.subtitle = t.map { .track($0.id) } ?? .off } }
            return
        }
        choseSubtitle = true
        subtitleId = t?.id
        loadCues()
        Task { await applyCaptions() }
        report(isPlaying ? "playing" : "paused")
    }

    // Сдвиг виден сразу, сохраняется, когда перестали нажимать
    var subtitleOffset: Int { subtitleTrack.map { shifts[$0.id] ?? $0.offsetMs ?? 0 } ?? 0 }
    /// Графические сервер впечатывает в кадр: их уже не сдвинуть
    var canShiftSubtitles: Bool { subtitleTrack.map { $0.format != .bitmap && $0.id != session?.burnedSubtitleId } ?? false }
    func shiftSubtitles(to ms: Int) {
        guard let s = session, let t = subtitleTrack else { return }
        let ms = max(-600_000, min(600_000, ms))
        shifts[t.id] = ms
        #if os(visionOS)
        if systemCaptions != (ms == 0) { Task { await applyCaptions() } }
        #endif
        loadCuePart()
        cues = activeCues(positionMs)
        saving?.cancel()
        saving = Task { [api] in
            guard (try? await Task.sleep(for: .milliseconds(700))) != nil else { return }
            do { try await api.call("PUT", "/api/versions/\(s.version.id)/subtitle-offset", JSONBody(["trackId": .string(t.id), "ms": .int(ms)])) } catch { if !s.isLocal { problem(error) } }
        }
    }
    private func activeCues(_ ms: Int) -> [Cue] { VTT.active(allCues, at: ms - subtitleOffset) }

    func choose(version v: Version) { Task { await reopen { $0.versionId = v.id; $0.quality = .original; $0.audioTrackId = nil; $0.subtitle = .byPreference } } }
    func choose(quality q: Quality) { Task { await reopen { $0.quality = q } } }

    /// Новая сессия с того же места.
    private func reopen(_ change: (inout PlaybackRequest) -> Void) async {
        guard let s = session else { return }
        var r = PlaybackRequest(titleId: s.title.id, episodeId: s.episode?.id, versionId: s.version.id, audioTrackId: audioId,
                                subtitle: subtitleId.map { .track($0) } ?? .off, quality: s.quality)
        change(&r)
        // Место просмотра сервер берёт из последнего отчёта
        await sendReport("paused")
        await open(r)
    }

    private func loadCues() {
        cueTask?.cancel()
        allCues = []
        cues = []
        cuePart = nil
        cueParts = []
        guard let track = subtitleTrack, let path = track.vttUrl, let url = api.resolve(path) else { return }
        guard track.partMs == nil else { return loadCuePart() }
        cueTask = Task { [weak self] in
            let parsed = await Self.cues(url)
            guard !Task.isCancelled, let self else { return }
            guard let parsed else { return show(Tip(text: L("Субтитры не загрузились"))) }
            addCues(parsed)
        }
    }

    /// Файл ещё качается: берём кусок под текущим местом и следующий за ним.
    private func loadCuePart() {
        guard let track = subtitleTrack, let partMs = track.partMs, partMs > 0, let path = track.vttUrl, let url = api.resolve(path) else { return }
        let now = max(0, positionMs - subtitleOffset) / partMs
        guard now != cuePart else { return }
        cuePart = now
        cueTask?.cancel()
        cueTask = Task { [weak self] in
            for n in [now, now + 1] where n * partMs < self?.durationMs ?? 0 && self?.cueParts.contains(n) == false {
                let parsed = await Self.cues(url.appending(queryItems: [URLQueryItem(name: "part", value: String(n))]))
                guard !Task.isCancelled, let self else { return }
                guard let parsed else {
                    // Кусок ещё не скачан: спросим снова, если за это время никуда не ушли
                    try? await Task.sleep(for: .seconds(5))
                    if !Task.isCancelled { cuePart = nil }
                    return
                }
                cueParts.insert(n)
                addCues(parsed)
            }
        }
    }

    private func addCues(_ parsed: [Cue]) {
        allCues = VTT.merge(allCues, parsed)
        // На паузе время не идёт: показать реплику сразу
        cues = activeCues(positionMs)
    }

    private nonisolated static func cues(_ url: URL) async -> [Cue]? {
        if url.isFileURL { return (try? Data(contentsOf: url)).map { VTT.parse(String(decoding: $0, as: UTF8.self)) } }
        guard let (data, r) = try? await NetworkTransport.session.data(from: url), (r as? HTTPURLResponse)?.statusCode == 200 else { return nil }
        return VTT.parse(String(decoding: data, as: UTF8.self))
    }

    // MARK: Отчёты

    private func report(_ state: String) { Task { await sendReport(state) } }

    private func sendReport(_ state: String) async {
        guard let id = session?.id else { return }
        lastReport = .now
        if remember(state) { return }
        var body: [String: JSONBody.Value] = ["positionMs": .int(positionMs), "state": .string(state), "audioTrackId": .maybe(audioId), "subtitleTrackId": .maybe(subtitleId), "health": takeHealth()]
        if introduced != id { introduced = id; body["about"] = Self.about }
        // Пустой ответ — обычный: сказать серверу нечего
        struct Answer: Decodable { var subtitles: [SubtitleTrack]? }
        guard let data = try? await api.post("/api/playback/\(id)/progress", JSONBody(body)), !data.isEmpty,
              let found = (try? APIClient.decoder.decode(Answer.self, from: data))?.subtitles else { return }
        joined(id, found)
    }
    /// Сервер нашёл субтитры, пока человек смотрел. Включаются сами, если он ничего не выбирал
    private func joined(_ id: String, _ found: [SubtitleTrack]) {
        guard let s = session, s.id == id else { return }
        let fresh = found.filter { x in !s.subtitles.contains { $0.id == x.id } }
        guard let first = fresh.first else { return }
        session?.subtitles += fresh
        if subtitleId == nil, !choseSubtitle {
            subtitleId = first.id
            loadCues()
            Task { await applyCaptions() }
        }
        app?.say(L("Нашлись субтитры: \(Format.subtitleName(first))"))
    }
    /// Что было с прошлого отчёта: система считает выброшенные кадры и скорость сети сама
    private func takeHealth() -> JSONBody.Value {
        let item = player.currentItem
        let log = item?.accessLog()?.events ?? []
        let failed = item?.errorLog()?.events.last.map { "\($0.errorDomain) \($0.errorStatusCode) \($0.errorComment ?? "")" }
        let c = Health.Counted(dropped: log.reduce(0) { $0 + max(0, $1.numberOfDroppedVideoFrames) }, netBps: log.last?.observedBitrate, error: failed)
        let drift = together?.room == nil ? nil : together?.drift
        return health.take(Self.nowMs, c, aheadMs: bufferedMs - positionMs, rate: rate, driftMs: drift, hidden: pictureInPicture || externalPlayback)
    }
    private static let about: JSONBody.Value = {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        var n = utsname()
        uname(&n)
        let model = withUnsafeBytes(of: &n.machine) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
        return .object(["engine": .string("AVPlayer"), "ua": .string("DalyCinema, \(Caps.current().platform) \(v.majorVersion).\(v.minorVersion), \(model)"), "cores": .int(ProcessInfo.processInfo.processorCount)])
    }()
    /// Скачанное запоминает место на устройстве
    private func remember(_ state: String) -> Bool {
        guard let s = session, s.isLocal else { return false }
        #if !os(tvOS)
        app?.downloads.watched(s, at: positionMs, state)
        #endif
        return true
    }
    private func stop(_ s: PlaybackSession) async {
        if s.isLocal { _ = remember("stopped"); return }
        try? await api.call("POST", "/api/playback/\(s.id)/stop", JSONBody(["positionMs": .int(positionMs), "health": takeHealth()]))
    }

    /// Дальше только титры, и следующей серии нет: досмотрел
    var over: Bool {
        guard let s = session, s.next?.available != true, durationMs > 0 else { return false }
        return positionMs >= Playback.tailStart(s.markers, durationMs: durationMs) ?? durationMs
    }

    func close() async {
        guard !closed else { return }
        closed = true
        sleeping?.cancel()
        together?.leave()
        player.pause()
        if let timeToken { player.removeTimeObserver(timeToken) }
        observers = []
        itemObservers = []
        endTask?.cancel()
        cueTask?.cancel()
        upscale.close()
        #if !os(tvOS) && !os(visionOS)
        remote?.detach()
        surface.detach()
        #endif
        player.replaceCurrentItem(with: nil)
        if let session { await stop(session) }
        #if !os(macOS)
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        #endif
    }

    private func updateNowPlaying() {
        #if !os(tvOS) && !os(visionOS)
        remote?.update()
        #endif
    }

    #if os(tvOS) || os(visionOS)
    private static func metadata(_ s: PlaybackSession) -> [AVMetadataItem] {
        func item(_ id: AVMetadataIdentifier, _ v: String) -> AVMetadataItem {
            let i = AVMutableMetadataItem()
            i.identifier = id
            i.value = v as NSString
            i.extendedLanguageTag = "und"
            return i.copy() as! AVMetadataItem
        }
        var out = [item(.commonIdentifierTitle, s.title.title)]
        if let e = s.episode { out.append(item(.iTunesMetadataTrackSubTitle, Format.episode(e))) }
        if let d = s.episode?.overview ?? s.title.overview { out.append(item(.commonIdentifierDescription, d)) }
        return out
    }
    #endif

    nonisolated static func ms(_ t: CMTime) -> Int { t.isNumeric ? Int((t.seconds * 1000).rounded()) : 0 }
    nonisolated static func time(_ ms: Int) -> CMTime { CMTime(value: Int64(ms), timescale: 1000) }
}

extension Format {
    static func sleep(_ s: PlayerModel.Sleep) -> String {
        switch s { case .off: L("Выключен"); case .minutes(let m): L("\(m)\u{00A0}мин"); case .end: L("До конца серии") }
    }
}
