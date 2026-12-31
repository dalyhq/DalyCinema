#if SELF_UPDATE
import AppKit
import CryptoKit
import Foundation
import Observation

/// Новая версия со своего сервера. Есть только в сборке с сайта: приложение из App Store обновляет App Store.
/// Скачивает само приложение, а проверяет и ставит служба `Updater` — из песочницы себя не заменить.
@MainActor @Observable
final class Updates {
    enum Step: Equatable { case idle, loading(Double), installing, failed
        /// Заменить себя здесь нельзя: открыт проверенный образ диска
        case byHand
    }
    private(set) var offer: AppFile?
    private(set) var step = Step.idle
    var busy: Bool { switch step { case .loading, .installing: true; default: false } }

    @ObservationIgnored private let own: AppVersion?
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let folder = URL.cachesDirectory.appending(path: "Update")
    @ObservationIgnored private var asked: URL?

    /// Без подписи Developer ID обновляться не на что: установка всё равно откажет
    init(own: AppVersion? = Signature.ownTeam == nil ? nil : AppVersion(info: Bundle.main.infoDictionary), defaults: UserDefaults = .standard) {
        (self.own, self.defaults) = (own, defaults)
    }

    // MARK: Проверка

    private struct Mark: Codable { var server: URL; var at: Date; var offer: AppFile? }
    private static let key = "update"
    private var mark: Mark? {
        get { defaults.data(forKey: Self.key).flatMap { try? JSONDecoder().decode(Mark.self, from: $0) } }
        set { defaults.set(newValue.flatMap { try? JSONEncoder().encode($0) }, forKey: Self.key) }
    }
    private static var system: String {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        return "\(v.majorVersion).\(v.minorVersion).\(v.patchVersion)"
    }

    /// Живёт, пока человек вошёл. О неудаче молчит: следующий вопрос — в свой срок
    func watch(_ api: APIClient?) async {
        guard let own, let api else { return }
        if asked != api.base, !busy {
            asked = api.base
            step = .idle
            try? FileManager.default.removeItem(at: folder)
            let last = mark.flatMap { $0.server == api.base ? $0 : nil }
            // Найденное до перезапуска не ждёт шести часов
            offer = last?.offer.flatMap { UpdateRules.pick([$0], own: own, system: Self.system) }
            if last == nil { mark = nil }
        }
        while !Task.isCancelled {
            let wait = UpdateRules.wait(since: mark?.at, now: .now)
            if wait > 0 { try? await Task.sleep(for: .seconds(wait)); continue }
            mark = Mark(server: api.base, at: .now, offer: offer)
            // Сервер сам спрашивает GitHub: первый ответ бывает небыстрым
            guard let all: AppFiles = try? await api.get("/api/apps", timeout: APIClient.patient), !Task.isCancelled, !busy else { continue }
            offer = UpdateRules.pick(all.apps, own: own, system: Self.system)
            step = .idle
            mark?.offer = offer
        }
    }

    // MARK: Обновление

    func run(_ app: AppModel) {
        guard let own, offer != nil, let api = app.api, !busy else { return }
        step = .loading(0)
        Task {
            do {
                // Ответу может быть шесть часов: за это время вышла другая сборка, а прежний файл с сервера убрали
                let all: AppFiles = try await api.get("/api/apps", timeout: APIClient.patient)
                let now = UpdateRules.pick(all.apps, own: own, system: Self.system)
                (self.offer, mark) = (now, Mark(server: api.base, at: .now, offer: now))
                guard let now else { return step = .idle }
                let image = try await load(now, api)
                // Начали смотреть, пока скачивалось: кино не прерываем
                while app.player != nil { try await Task.sleep(for: .seconds(1)) }
                step = .installing
                switch await Self.install(image) {
                case nil:
                    // Новая уже на месте: служба откроет её, как только эта закроется. Агенты выходят раньше, иначе прежний занял бы место нового
                    for a in app.agents { await a.leave() }
                    app.homeAgent.quit()
                    await app.homeAgent.left()
                    NSApp.terminate(nil)
                case .blocked:
                    step = NSWorkspace.shared.open(image) ? .byHand : .failed
                case .alien, .broken:
                    step = .failed
                    try? FileManager.default.removeItem(at: folder)
                }
            } catch {
                step = .failed
                try? FileManager.default.removeItem(at: folder)
            }
        }
    }

    private func load(_ f: AppFile, _ api: APIClient) async throws -> URL {
        guard let url = api.resolve("/api/apps/\(f.file)") else { throw UpdateRefusal.broken }
        try? FileManager.default.removeItem(at: folder)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let to = folder.appending(path: "DalyCinema.dmg")
        try await ImageLoad(to: to, size: f.sizeBytes) { [weak self] part in
            Task { @MainActor in if let self, case .loading = self.step { self.step = .loading(part) } }
        }.run(url)
        // Сумму обещает сам сервер: она ловит обрыв и порчу, а подмену — подпись
        if let sum = f.sha256, try await Self.sum(to) != sum.lowercased() { throw UpdateRefusal.broken }
        return to
    }
    @concurrent private static func sum(_ file: URL) async throws -> String {
        let h = try FileHandle(forReadingFrom: file)
        var sum = SHA256()
        while let d = try h.read(upToCount: 1 << 20), !d.isEmpty { sum.update(data: d) }
        return sum.finalize().map { String(format: "%02x", $0) }.joined()
    }

    private static func install(_ image: URL) async -> UpdateRefusal? {
        guard let file = try? FileHandle(forReadingFrom: image) else { return .broken }
        let link = NSXPCConnection(serviceName: (Bundle.main.bundleIdentifier ?? "") + ".updater")
        link.remoteObjectInterface = NSXPCInterface(with: UpdateService.self)
        link.resume()
        defer { link.invalidate() }
        return await withCheckedContinuation { done in
            let service = link.remoteObjectProxyWithErrorHandler { _ in done.resume(returning: .broken) } as? UpdateService
            guard let service else { return done.resume(returning: .broken) }
            service.install(file) { done.resume(returning: $0.map { UpdateRefusal(rawValue: $0) ?? .broken }) }
        }
    }
}

/// Скачивание с ходом: только со своего сервера и не больше обещанного.
private final class ImageLoad: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    private let to: URL
    private let size: Int64
    private let told: @Sendable (Double) -> Void
    // Всё ниже — в очереди сессии
    private var done: CheckedContinuation<Void, any Error>?
    private var problem: (any Error)?
    private var percent = 0

    init(to: URL, size: Int64, told: @escaping @Sendable (Double) -> Void) { (self.to, self.size, self.told) = (to, size, told) }

    func run(_ url: URL) async throws {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = APIClient.patient
        let session = URLSession(configuration: c, delegate: self, delegateQueue: nil)
        defer { session.finishTasksAndInvalidate() }
        try await withCheckedThrowingContinuation { c in
            session.delegateQueue.addOperation { self.done = c; session.downloadTask(with: url).resume() }
        }
    }
    func urlSession(_: URLSession, task: URLSessionTask, willPerformHTTPRedirection _: HTTPURLResponse, newRequest r: URLRequest, completionHandler go: @escaping (URLRequest?) -> Void) {
        go(r.url?.host() == task.originalRequest?.url?.host() ? r : nil)
    }
    func urlSession(_: URLSession, downloadTask t: URLSessionDownloadTask, didWriteData _: Int64, totalBytesWritten n: Int64, totalBytesExpectedToWrite _: Int64) {
        if n > size { return t.cancel() }
        let now = Int(n * 100 / size)
        if now > percent { percent = now; told(Double(now) / 100) }
    }
    func urlSession(_: URLSession, downloadTask t: URLSessionDownloadTask, didFinishDownloadingTo file: URL) {
        do {
            guard (t.response as? HTTPURLResponse)?.statusCode == 200, t.countOfBytesReceived == size else { throw UpdateRefusal.broken }
            try FileManager.default.moveItem(at: file, to: to)
        } catch { problem = error }
    }
    func urlSession(_: URLSession, task _: URLSessionTask, didCompleteWithError e: (any Error)?) {
        if let e = e ?? problem { done?.resume(throwing: e) } else { done?.resume() }
        done = nil
    }
}
#endif
