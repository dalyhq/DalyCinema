import Foundation
import Network
import Observation

/// Скачанное на устройство: очередь, файлы, место остановки. Качает система — и когда приложение закрыто.
@MainActor @Observable
final class Downloads {
    private(set) var items: [SavedVideo] = []
    /// Чьё это; по нему же приложение узнаёт настройки человека без сети
    private(set) var owner: Me?
    /// Есть ли сеть и мобильная ли она
    private(set) var network = (up: true, cellular: false)
    private(set) var freeBytes: Int?

    var wifiOnly = UserDefaults.standard.object(forKey: "offlineWifiOnly") as? Bool ?? true {
        didSet {
            guard wifiOnly != oldValue else { return }
            UserDefaults.standard.set(wifiOnly, forKey: "offlineWifiOnly")
            // Начатые продолжатся по новому правилу
            for d in items where d.state == .loading { hold(d.id, as: .waiting) }
        }
    }
    var dropWatched = UserDefaults.standard.bool(forKey: "offlineDropWatched") {
        didSet { UserDefaults.standard.set(dropWatched, forKey: "offlineDropWatched"); sweep() }
    }

    @ObservationIgnored private weak var app: AppModel?
    @ObservationIgnored private var root: URL?
    /// Две очереди системы: запрет мобильной сети — свойство очереди, у начатой загрузки его не сменить
    @ObservationIgnored private var sessions: [Bool: URLSession] = [:]
    @ObservationIgnored private var tasks: [SavedVideo.ID: URLSessionDownloadTask] = [:]
    @ObservationIgnored private var tries: [SavedVideo.ID: Int] = [:]
    @ObservationIgnored private var polling: Task<Void, Never>?
    @ObservationIgnored private var syncing: Task<Void, Never>?
    @ObservationIgnored private var syncedAt = Date.distantPast
    @ObservationIgnored private var asides: [SavedVideo.ID: Task<Bool, Never>] = [:]
    @ObservationIgnored private var ordering = Set<SavedVideo.ID>()
    /// Просмотр, который идёт сейчас: запись в истории и когда о нём слышали
    @ObservationIgnored private var viewing: (id: SavedVideo.ID, log: String, heard: Date?)?
    @ObservationIgnored private let monitor = NWPathMonitor()
    @ObservationIgnored private var active = true
    /// Система разбудила приложение ради загрузок и ждёт, когда закончим
    @ObservationIgnored private var woken: [String: () -> Void] = [:]

    private struct Index: Codable { var owner: Me; var items: [SavedVideo] }
    private static let last = "offlineUser"
    private var api: APIClient? { app?.api }
    private var online: Bool { app?.me != nil && network.up }

    var usedBytes: Int { items.reduce(0) { $0 + ($1.state == .done ? $1.total : $1.bytes) } }
    var done: Bool { items.contains { $0.state == .done } }
    func item(_ title: String, _ episode: String?) -> SavedVideo? { items.first { $0.id == SavedVideo.id(title, episode) } }
    /// Чего ждёт очередь
    var held: String? { !online ? L("Ждёт связи") : wifiOnly && network.cellular ? L("Ждёт Wi-Fi") : nil }

    // MARK: Жизнь

    /// До ответа сервера: скачанное должно открыться и без него.
    func prepare(_ app: AppModel) {
        guard self.app == nil else { return }
        self.app = app
        #if DEBUG
        // Прогоны на встроенных данных начинаются с чистого листа
        let args = ProcessInfo.processInfo.arguments
        if UserDefaults.standard.string(forKey: "mock")?.isEmpty == false, !args.contains("-keepDownloads") { UserDefaults.standard.removeObject(forKey: Self.last); try? FileManager.default.removeItem(at: Self.base) }
        #endif
        if let id = UserDefaults.standard.string(forKey: Self.last) { load(id) }
        monitor.pathUpdateHandler = { [weak self] p in
            let now = (p.status == .satisfied, p.usesInterfaceType(.cellular))
            Task { @MainActor in self?.changed(now) }
        }
        monitor.start(queue: .main)
        listen()
    }

    /// Сервер ответил и назвал человека.
    func connected(_ me: Me) {
        if owner?.id != me.id { load(me.id) }
        keep(me)
        // Чужое с этого устройства: прежний человек уже вышел
        for f in (try? FileManager.default.contentsOfDirectory(at: Self.base, includingPropertiesForKeys: nil)) ?? [] where ![me.id, Self.inbox.lastPathComponent].contains(f.lastPathComponent) { try? FileManager.default.removeItem(at: f) }
        sync(force: true)
        for d in items where d.state == .done && d.copyId != nil { Task { await settle(d.id) } }
        pump()
    }
    func keep(_ me: Me) {
        owner = me
        save()
    }

    private static let base = URL.applicationSupportDirectory.appending(path: "DalyCinema/Offline", directoryHint: .isDirectory)
    private static let inbox = base.appending(path: "inbox", directoryHint: .isDirectory)
    private func load(_ user: String) {
        let dir = Self.base.appending(path: user, directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        // Скачать это можно снова: в резервной копии ему не место
        var v = URLResourceValues()
        v.isExcludedFromBackup = true
        var all = Self.base
        try? all.setResourceValues(v)
        root = dir
        UserDefaults.standard.set(user, forKey: Self.last)
        let index = (try? Data(contentsOf: dir.appending(path: "index.json"))).flatMap { try? APIClient.decoder.decode(Index.self, from: $0) }
        owner = index?.owner
        items = index?.items ?? []
        measure()
    }
    private func save() {
        guard let root, let owner else { return }
        let e = JSONEncoder()
        e.dateEncodingStrategy = .iso8601
        try? e.encode(Index(owner: owner, items: items)).write(to: root.appending(path: "index.json"), options: .atomic)
    }
    private func measure() {
        freeBytes = (try? Self.base.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]))?.volumeAvailableCapacityForImportantUsage.map(Int.init)
    }

    /// Вход отозвали: качать нечем, а скачанное дождётся того же человека.
    func halt() {
        for t in tasks.values { t.cancel() }
        tasks = [:]
        for i in items.indices where items[i].active { items[i].state = .waiting }
        save()
    }
    /// Выход: на устройстве ничего не остаётся.
    func wipe() {
        halt()
        if let root { try? FileManager.default.removeItem(at: root) }
        UserDefaults.standard.removeObject(forKey: Self.last)
        (items, owner, root, viewing) = ([], nil, nil, nil)
    }

    private func changed(_ now: (up: Bool, cellular: Bool)) {
        guard now != network else { return }
        let back = now.up && !network.up
        network = now
        guard back else { return }
        if case .offline = app?.phase { Task { await app?.launch() } } else { sync(force: true); pump(); Task { await app?.sendWishes() } }
    }

    /// Окно открыли или свернули.
    func scene(active on: Bool) {
        guard on != active else { return }
        active = on
        if on {
            // Отложенные до лучших времён начинаются сейчас
            for d in items where d.state == .preparing { tasks.removeValue(forKey: d.id)?.cancel() }
            if case .offline = app?.phase { Task { await app?.launch() } } else { sync(force: true); pump() }
        } else {
            // Спрашивать сервер в фоне некому: загрузка сама дождётся, пока копия будет готова
            for d in items where d.state == .preparing { fetch(d.id, after: 30) }
        }
    }

    // MARK: Очередь

    func add(_ card: TitleCard, _ episodes: [Episode?], quality: Quality, audio: String?) {
        for e in episodes where item(card.id, e?.id) == nil {
            items.append(SavedVideo(card: card, episode: e, quality: quality, audioTrackId: audio))
        }
        save()
        pump()
    }

    func resume(_ id: SavedVideo.ID) {
        tries[id] = nil
        set(id) { $0.state = .waiting; $0.error = nil }
        pump()
    }
    func pause(_ id: SavedVideo.ID) { hold(id, as: .paused); pump() }
    /// Останавливает, сохраняя скачанное.
    private func hold(_ id: SavedVideo.ID, as state: SavedVideo.State) {
        set(id) { $0.state = state }
        guard let t = tasks.removeValue(forKey: id) else { return }
        let file = path(id, "resume")
        t.cancel { [weak self] data in
            if let data, let file { try? data.write(to: file) }
            // Продолжать можно, только когда есть с чего
            Task { @MainActor in self?.pump() }
        }
    }

    func remove(_ ids: [SavedVideo.ID]) {
        for id in ids {
            tasks.removeValue(forKey: id)?.cancel()
            tries[id] = nil
            if let copy = items.first(where: { $0.id == id })?.copyId { release(copy) }
            if let dir = path(id) { try? FileManager.default.removeItem(at: dir) }
        }
        items.removeAll { ids.contains($0.id) }
        save()
        measure()
        pump()
    }
    /// Серверу копия больше не нужна; не дозвонились — он уберёт её сам.
    private func release(_ copy: String) { Task { [api] in try? await api?.call("DELETE", "/api/offline/\(copy)") } }

    private func set(_ id: SavedVideo.ID, _ change: (inout SavedVideo) -> Void) {
        guard let i = items.firstIndex(where: { $0.id == id }) else { return }
        change(&items[i])
        save()
    }

    private func pump() {
        guard online else { return }
        for id in Offline.next(items) {
            set(id) { $0.state = .preparing; $0.error = nil }
            Task { await order(id) }
        }
        poll()
    }

    /// Просит у сервера копию. Та же просьба второй раз даёт ту же копию.
    private func order(_ id: SavedVideo.ID) async {
        guard let api, let d = items.first(where: { $0.id == id }), ordering.insert(id).inserted else { return }
        defer { ordering.remove(id) }
        do {
            let c: OfflineCopy = try await api.send("POST", "/api/offline", OfflineOrder(titleId: d.card.id, episodeId: d.episode?.id, audioTrackId: d.audioTrackId, quality: d.quality, caps: Caps.current()), timeout: APIClient.patient)
            guard items.contains(where: { $0.id == id }) else { return release(c.id) }
            // Прежней копии уже нет: её начало к новой не подойдёт
            if c.id != d.copyId, let f = path(id, "resume") { try? FileManager.default.removeItem(at: f) }
            set(id) {
                ($0.copyId, $0.total, $0.prepared) = (c.id, c.sizeBytes, c.progress)
                if let s = c.session { ($0.session, $0.card) = (s, s.title); $0.episode = s.episode ?? $0.episode }
            }
            Task { _ = await aside(id) }
            guard items.first(where: { $0.id == id })?.state == .preparing else { return }
            answered(id, c)
        } catch let e as APIError {
            switch e {
            case .unauthorized: app?.handle(e)
            case .offline, .server(409, "offline_many", _): set(id) { $0.state = .waiting }; later()
            default: fail(id, e.localizedDescription)
            }
        } catch { set(id) { $0.state = .waiting } }
    }
    private func answered(_ id: SavedVideo.ID, _ c: OfflineCopy) {
        switch c.state {
        case .ready:
            set(id) { $0.total = c.sizeBytes; $0.prepared = 1 }
            fetch(id)
        case .failed: fail(id, L("Сервер не\u{00A0}смог подготовить это видео"))
        case .queued, .preparing:
            set(id) { $0.prepared = c.progress }
            if active { poll() } else { fetch(id, after: 30) }
        }
    }
    private func fail(_ id: SavedVideo.ID, _ why: String) {
        set(id) { $0.state = .failed; $0.error = why }
        pump()
    }
    private func later() {
        Task { try? await Task.sleep(for: .seconds(20)); pump() }
    }

    /// Пока сервер готовит копии, спрашиваем о них разом.
    private func poll() {
        guard polling == nil, active, items.contains(where: { $0.state == .preparing }) else { return }
        polling = Task {
            defer { polling = nil }
            while active, online, items.contains(where: { $0.state == .preparing }) {
                try? await Task.sleep(for: .seconds(2))
                guard let api, let list: [OfflineCopy] = try? await api.get("/api/offline") else { continue }
                for d in items where d.state == .preparing && tasks[d.id] == nil {
                    guard let copy = d.copyId else { continue }
                    if let c = list.first(where: { $0.id == copy }) { answered(d.id, c) } else { set(d.id) { ($0.copyId, $0.state) = (nil, .waiting) } }
                }
                pump()
            }
        }
    }

    // MARK: Файл

    private func fetch(_ id: SavedVideo.ID, after seconds: Double = 0) {
        guard tasks[id] == nil, let api, let d = items.first(where: { $0.id == id }), let url = d.session.flatMap({ api.resolve($0.url) }), let s = sessions[wifiOnly] else { return }
        measure()
        if let freeBytes, d.total - d.bytes + Offline.spareBytes > freeBytes {
            return fail(id, L("Не\u{00A0}хватает места: нужно ещё \(Format.size(d.total - d.bytes + Offline.spareBytes - freeBytes))"))
        }
        let resume = path(id, "resume")
        let task: URLSessionDownloadTask
        if let resume, let data = try? Data(contentsOf: resume) {
            task = s.downloadTask(withResumeData: data)
            try? FileManager.default.removeItem(at: resume)
        } else {
            var r = URLRequest(url: url)
            // Вход — в заголовке: адрес с ключом остался бы в журналах
            if let token = api.token { r.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
            task = s.downloadTask(with: r)
        }
        task.taskDescription = id
        task.countOfBytesClientExpectsToReceive = Int64(d.total)
        if seconds > 0 { task.earliestBeginDate = .now.addingTimeInterval(seconds) } else { set(id) { $0.state = .loading } }
        tasks[id] = task
        task.resume()
    }

    private func listen() {
        // Не разобранное до прошлого закрытия: такие файлы скачаются снова
        try? FileManager.default.removeItem(at: Self.inbox)
        let (events, line) = AsyncStream.makeStream(of: Transfer.Event.self)
        let transfer = Transfer(line: line, inbox: Self.inbox)
        for wifi in [true, false] {
            let c = URLSessionConfiguration.background(withIdentifier: "rest.daly.cinema.offline.\(wifi ? "wifi" : "any")")
            c.allowsCellularAccess = !wifi
            c.sessionSendsLaunchEvents = true
            c.isDiscretionary = false
            c.httpCookieStorage = nil
            c.urlCache = nil
            sessions[wifi] = URLSession(configuration: c, delegate: transfer, delegateQueue: nil)
        }
        Task {
            // Начатое до перезапуска продолжает качаться
            for s in sessions.values {
                for t in await s.allTasks {
                    guard let t = t as? URLSessionDownloadTask, let id = t.taskDescription, items.contains(where: { $0.id == id && $0.active }), tasks[id] == nil else { t.cancel(); continue }
                    tasks[id] = t
                }
            }
            for await e in events { handle(e) }
        }
        Task {
            // Законченное без нас система отдаёт сразу; остальное, что осталось без загрузки, начнём снова
            try? await Task.sleep(for: .seconds(2))
            for d in items where d.active && tasks[d.id] == nil && !ordering.contains(d.id) && !(d.state == .preparing && d.copyId != nil) { set(d.id) { $0.state = .waiting } }
            pump()
        }
    }

    private func handle(_ e: Transfer.Event) {
        switch e {
        case .bytes(let id, let task, let n, let all):
            guard tasks[id]?.taskIdentifier == task, let i = items.firstIndex(where: { $0.id == id }) else { return }
            if items[i].state == .preparing { items[i].state = .loading; items[i].prepared = 1 }
            // Кольцо перерисовывается на каждый процент, а не на каждый кусок
            if n - items[i].bytes > max(all, 1) / 200 || n < items[i].bytes { items[i].bytes = n }
        case .file(let id, let task, let status, let file):
            guard tasks[id]?.taskIdentifier ?? task == task, items.contains(where: { $0.id == id && $0.state != .done }) else { if let file { try? FileManager.default.removeItem(at: file) }; return }
            tasks[id] = nil
            arrived(id, status, file)
        case .broken(let id, let task, let why, let resume):
            // Прерванное без нас приходит с тем, что успело скачаться; отменённое нами — без загрузки и без продолжения
            guard tasks[id].map({ $0.taskIdentifier == task }) ?? (resume != nil && items.contains { $0.id == id && $0.active }) else { return }
            tasks[id] = nil
            if let resume, let f = path(id, "resume") { try? resume.write(to: f) }
            tries[id, default: 0] += 1
            if tries[id, default: 0] > 5 { tries[id] = nil; fail(id, why) } else { set(id) { $0.state = .waiting }; tries[id] == 1 ? pump() : later() }
        case .idle(let session):
            // Пока не спят, начинаем следующую
            Task { pump(); try? await Task.sleep(for: .seconds(2)); woken.removeValue(forKey: session)?() }
        }
    }
    private func arrived(_ id: SavedVideo.ID, _ status: Int, _ file: URL?) {
        switch status {
        case 200..<300:
            guard let file, let to = path(id, "video.mp4") else { return fail(id, L("Не\u{00A0}удалось сохранить файл")) }
            try? FileManager.default.removeItem(at: to)
            do { try FileManager.default.moveItem(at: file, to: to) } catch { return fail(id, L("Не\u{00A0}удалось сохранить файл")) }
            let size = (try? to.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
            tries[id] = nil
            set(id) { $0.state = .done; ($0.bytes, $0.total) = (size, size); $0.prepared = nil }
            measure()
            Task { await settle(id) }
        // Ещё готовится
        case 503:
            set(id) { $0.state = .preparing }
            if active { poll() } else { fetch(id, after: 60) }
        case 401: app?.handle(APIError.unauthorized)
        // Копии уже нет: просим новую
        case 404 where tries[id, default: 0] < 3:
            tries[id, default: 0] += 1
            set(id) { ($0.copyId, $0.state) = (nil, .waiting) }
        case 403: fail(id, L("Скачивать на\u{00A0}устройство вам не\u{00A0}открыто"))
        default: fail(id, L("Сервер не\u{00A0}отдал файл (\(status))"))
        }
        if let file { try? FileManager.default.removeItem(at: file) }
        pump()
    }
    func woke(_ session: String, _ finish: @escaping () -> Void) { woken[session] = finish }

    private func path(_ id: SavedVideo.ID, _ name: String? = nil) -> URL? {
        guard let dir = root?.appending(path: id, directoryHint: .isDirectory) else { return nil }
        guard let name else { return dir }
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appending(path: name)
    }

    /// Видео уже здесь. Субтитры сервер отдаёт, пока копия за нами: отпускаем её, когда забрали всё.
    private func settle(_ id: SavedVideo.ID) async {
        guard await aside(id), let copy = items.first(where: { $0.id == id })?.copyId else { return }
        set(id) { $0.copyId = nil }
        release(copy)
    }
    private func aside(_ id: SavedVideo.ID) async -> Bool {
        _ = await asides[id]?.value
        let t = Task { await gather(id) }
        asides[id] = t
        defer { asides[id] = nil }
        return await t.value
    }
    /// Субтитры, картинки и кадры для перемотки ложатся рядом с видео. false — связь оборвалась, спросим при следующей.
    /// Отказ сервера и недоступная картинка копию не держат: их на сервере у устройства немного.
    private func gather(_ id: SavedVideo.ID) async -> Bool {
        guard let api, let d = items.first(where: { $0.id == id }), let s = d.session else { return false }
        var whole = true
        func take(_ name: String, _ load: () async throws -> Data) async {
            guard items.contains(where: { $0.id == id }), let to = path(id, name), !FileManager.default.fileExists(atPath: to.path) else { return }
            do {
                let data = try await load()
                if items.contains(where: { $0.id == id }) { try data.write(to: to, options: .atomic) }
            } catch APIError.offline { whole = false } catch {}
        }
        for t in s.subtitles { if let u = t.vttUrl { await take("\(t.id).vtt") { try await api.data(u) } } }
        for (name, p, width) in [("poster.jpg", d.card.poster, 480), ("backdrop.jpg", d.card.backdrop, 960), ("still.jpg", d.episode?.still, 480)] {
            if let u = api.image(p, width: width) { await take(name) { try await Self.picture(u) } }
        }
        if let b = s.storyboard {
            for n in 0..<(b.count + b.columns * b.rows - 1) / max(1, b.columns * b.rows) { await take("board-\(n).jpg") { try await api.data(b.url.replacingOccurrences(of: "{n}", with: String(n))) } }
        }
        return whole
    }
    private nonisolated static func picture(_ u: URL) async throws -> Data {
        let (data, r) = try await NetworkTransport.session.data(from: u)
        guard (r as? HTTPURLResponse)?.statusCode == 200 else { throw APIError.badResponse }
        return data
    }
    private func saved(_ id: SavedVideo.ID, _ name: String) -> String? {
        guard let f = root?.appending(path: id).appending(path: name), FileManager.default.fileExists(atPath: f.path) else { return nil }
        return f.absoluteString
    }
    /// Картинка с устройства, а пока её нет — с сервера.
    func picture(_ d: SavedVideo) -> String? { saved(d.id, d.episode == nil ? "poster.jpg" : "still.jpg") ?? (d.episode == nil ? d.card.poster : d.episode?.still ?? d.card.backdrop) }

    // MARK: Просмотр

    /// Сеанс из сохранённого рядом: плеер не отличит его от сеанса сервера. nil — не скачано.
    func open(_ r: PlaybackRequest) -> PlaybackSession? {
        guard let d = item(r.titleId, r.episodeId), d.state == .done, var s = d.session, let video = saved(d.id, "video.mp4") else { return nil }
        viewing = (d.id, UUID().uuidString.lowercased(), nil)
        s.url = video
        s.mode = .direct
        s.positionMs = d.positionMs > s.durationMs - 5000 ? 0 : d.positionMs
        s.title.poster = saved(d.id, "poster.jpg") ?? s.title.poster
        s.title.backdrop = saved(d.id, "backdrop.jpg") ?? s.title.backdrop
        s.subtitles = s.subtitles.map { var t = $0; t.vttUrl = saved(d.id, "\($0.id).vtt") ?? $0.vttUrl; return t }
        s.storyboard = s.storyboard.flatMap { b in saved(d.id, "board-0.jpg").map { var b = b; b.url = $0.replacingOccurrences(of: "board-0", with: "board-{n}"); return b } }
        // Следующая — скачанная; с сервера — только если он на связи
        if let n = Offline.after(d, in: items)?.episode { s.next = n; s.next?.available = true } else if !online { s.next = nil }
        s.prev = nil
        return s
    }

    /// Плеер сообщает место: запоминаем здесь, серверу — когда получится.
    func watched(_ s: PlaybackSession, at ms: Int, _ state: String) {
        guard let v = viewing, let i = items.firstIndex(where: { $0.id == SavedVideo.id(s.title.id, s.episode?.id) }), items[i].id == v.id else { return }
        let spent = v.heard.map { Int(min(15, max(0, Date.now.timeIntervalSince($0))) * 1000) } ?? 0
        viewing?.heard = state == "playing" ? .now : nil
        items[i] = Offline.moved(items[i], to: ms, ended: state == "ended", watchedMs: spent, logId: v.log, now: .now)
        save()
        sync(force: state != "playing")
    }
    /// Плеер закрыли: место должно уйти раньше, чем обновятся страницы.
    func closed() async {
        guard viewing != nil else { return }
        viewing = nil
        await syncing?.value
        sync(force: true)
        await syncing?.value
        sweep()
    }

    /// Обмен местами остановки. Свежее побеждает — здесь и там.
    private func sync(force: Bool) {
        guard online, syncing == nil, force || Date.now.timeIntervalSince(syncedAt) > 60, let api else { return }
        let sent = items.filter { $0.state == .done }
        guard !sent.isEmpty else { return }
        syncedAt = .now
        syncing = Task {
            defer { syncing = nil }
            guard let now: [OfflineNow] = try? await api.send("POST", "/api/offline/sync", Self.report(sent), timeout: 10), now.count == sent.count else { return }
            var closed: [SavedVideo] = []
            for (d, n) in zip(sent, now) {
                guard let i = items.firstIndex(where: { $0.id == d.id }) else { continue }
                if n.closed { closed.append(d) } else { items[i].place = Offline.merged(items[i].place, sent: d.place, n, now: .now) }
            }
            save()
            // Пока идёт просмотр, из-под ног файл не убираем
            let gone = closed.filter { $0.id != viewing?.id }
            if let d = gone.first { remove(gone.map(\.id)); app?.say(L("«\(d.card.title)» вам больше не\u{00A0}открыт: скачанное убрано")) }
            sweep()
        }
    }
    private static func report(_ items: [SavedVideo]) -> SyncBody {
        SyncBody(items: items.map { d in
            let p = d.place.flatMap { $0.sent ? nil : $0 }
            return .init(titleId: d.card.id, episodeId: d.episode?.id, place: p.map {
                .init(positionMs: $0.positionMs, durationMs: $0.durationMs, watched: $0.finished, agoMs: max(0, Int(Date.now.timeIntervalSince($0.at) * 1000)),
                      versionId: d.session?.version.id ?? "", logId: $0.logId, watchedMs: $0.watchedMs, platform: Caps.current().platform)
            })
        })
    }
    private struct SyncBody: Encodable, Sendable {
        struct Place: Encodable, Sendable { var positionMs: Int, durationMs: Int, watched: Bool, agoMs: Int, versionId: String, logId: String, watchedMs: Int, platform: String }
        struct Item: Encodable, Sendable { var titleId: String, episodeId: String?, place: Place? }
        var items: [Item]
    }

    private func sweep() {
        guard dropWatched else { return }
        let old = Offline.stale(items, playing: viewing?.id)
        if !old.isEmpty { remove(old) }
    }
}

/// Ответы системы о загрузках. Файл живёт, только пока не вышли из метода, поэтому перекладывается сразу.
private final class Transfer: NSObject, URLSessionDownloadDelegate, Sendable {
    enum Event: Sendable {
        case bytes(String, Int, Int, Int)
        case file(String, Int, Int, URL?)
        case broken(String, Int, String, Data?)
        case idle(String)
    }
    private let line: AsyncStream<Event>.Continuation
    private let inbox: URL
    init(line: AsyncStream<Event>.Continuation, inbox: URL) { self.line = line; self.inbox = inbox }

    func urlSession(_ s: URLSession, downloadTask t: URLSessionDownloadTask, didWriteData: Int64, totalBytesWritten n: Int64, totalBytesExpectedToWrite all: Int64) {
        guard let id = t.taskDescription, (t.response as? HTTPURLResponse)?.statusCode ?? 200 < 300 else { return }
        line.yield(.bytes(id, t.taskIdentifier, Int(n), Int(all)))
    }
    func urlSession(_ s: URLSession, downloadTask t: URLSessionDownloadTask, didFinishDownloadingTo file: URL) {
        guard let id = t.taskDescription else { return }
        let to = inbox.appending(path: UUID().uuidString)
        try? FileManager.default.createDirectory(at: inbox, withIntermediateDirectories: true)
        let moved = (try? FileManager.default.moveItem(at: file, to: to)) != nil
        line.yield(.file(id, t.taskIdentifier, (t.response as? HTTPURLResponse)?.statusCode ?? 0, moved ? to : nil))
    }
    func urlSession(_ s: URLSession, task t: URLSessionTask, didCompleteWithError e: (any Error)?) {
        guard let e, let id = t.taskDescription else { return }
        line.yield(.broken(id, t.taskIdentifier, e.localizedDescription, (e as NSError).userInfo[NSURLSessionDownloadTaskResumeData] as? Data))
    }
    func urlSessionDidFinishEvents(forBackgroundURLSession s: URLSession) { line.yield(.idle(s.configuration.identifier ?? "")) }
}
