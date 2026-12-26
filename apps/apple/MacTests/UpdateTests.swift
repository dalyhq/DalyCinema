import Foundation
import Testing

private let env = ProcessInfo.processInfo.environment
private func file(_ version: String, _ build: String = "202612260900", platform: String = "macos", name: String = "a.dmg", size: Int64 = 10, os: String? = "15") -> AppFile {
    AppFile(platform: platform, version: version, build: build, sizeBytes: size, file: name, minOs: os)
}

struct UpdateRulesTests {
    @Test func order() throws {
        let v = { (a: String, b: String) in try #require(AppVersion(a, b)) }
        #expect(try v("1.10", "1") > v("1.9", "5"))
        #expect(try v("1.1", "7") == v("1.1.0", "7"))
        #expect(try v("1.1.0", "8") > v("1.1", "7"))
        #expect(try v("1.1", "202612260900") > v("1.1", "99"))
        #expect(try v("2", "1") > v("1.99.99", "999999999999999999"))
        #expect(try v("1.1.1", "1") > v("1.1", "9"))
        for bad in ["", "1.", ".1", "1..2", "v1", "1.2b", "-1", "+1", " 1", "١", "1.2.3.4.5", "1234567890123456789"] { #expect(AppVersion(bad, "1") == nil, "\(bad)") }
        for bad in ["", "1.2", "x", "1234567890123456789"] { #expect(AppVersion("1", bad) == nil, "\(bad)") }
    }
    @Test func pick() throws {
        let own = try #require(AppVersion("1.1", "202612250000"))
        let ask = { (all: [AppFile]) in UpdateRules.pick(all, own: own, system: "15.7.1")?.version }
        #expect(ask([file("1.9"), file("1.10"), file("1.2")]) == "1.10")
        #expect(ask([file("1.1")]) == "1.1")
        #expect(ask([file("1.1", "202612250000"), file("1.0"), file("1.1.0", "1")]) == nil)
        #expect(ask([file("9", platform: "windows"), file("9", platform: "android")]) == nil)
        #expect(ask([file("2", os: "26")]) == nil && ask([file("2", os: "15.8")]) == nil && ask([file("2", os: nil)]) == "2" && ask([file("2", os: "15.7")]) == "2")
        for name in ["../a.dmg", "a/b.dmg", "", ".a", "a b.dmg", "a.dmg?x=1", "a%2F.dmg"] { #expect(ask([file("2", name: name)]) == nil, "\(name)") }
        #expect(ask([file("2", size: 0)]) == nil && ask([file("2", size: .max)]) == nil)
    }
    /// Прежний сервер суммы не присылает, новый присылает больше, чем нам нужно
    @Test func answer() throws {
        let old = #"{"apps":[{"platform":"macos","version":"1.2","build":"5","sizeBytes":7,"file":"a.dmg","publishedAt":"2026-12-26T09:00:00Z","minOs":"15"}],"appStore":null}"#
        let new = #"{"apps":[{"platform":"macos","version":"1.2","build":"5","sizeBytes":7,"file":"a.dmg","publishedAt":"2026-12-26T09:00:00Z","minOs":"15","sha256":"AB","signature":null}]}"#
        #expect(try JSONDecoder().decode(AppFiles.self, from: Data(old.utf8)).apps == [AppFile(platform: "macos", version: "1.2", build: "5", sizeBytes: 7, file: "a.dmg", minOs: "15")])
        #expect(try JSONDecoder().decode(AppFiles.self, from: Data(new.utf8)).apps.first?.sha256 == "AB")
    }
    @Test func schedule() {
        let now = Date.now
        #expect(UpdateRules.wait(since: nil, now: now) == 0)
        #expect(UpdateRules.wait(since: now - 3600, now: now) == 5 * 3600)
        #expect(UpdateRules.wait(since: now - 6 * 3600, now: now) == 0)
        // Часы перевели назад
        #expect(UpdateRules.wait(since: now + 60, now: now) == 0)
    }
}

@MainActor
struct UpdatesTests {
    private struct Shop: Transport {
        let answer: @Sendable () throws -> String
        let asked: @Sendable () -> Void
        func send(_ r: URLRequest) async throws -> (Data, Int) { asked(); #expect(r.url?.path() == "/api/apps"); return (Data(try answer().utf8), 200) }
        func socket(_: URLRequest) -> any Socket { fatalError() }
    }
    private final class Count: @unchecked Sendable { var n = 0 }
    private func settle(_ u: Updates, _ api: APIClient) async throws {
        let t = Task { await u.watch(api) }
        try await Task.sleep(for: .milliseconds(200))
        t.cancel()
        await t.value
    }

    /// Найденное видно и после перезапуска, а сервер спрашивают раз в шесть часов; у другого сервера — свой срок
    @Test func quietly() async throws {
        let name = "updates-\(UUID())", store = try #require(UserDefaults(suiteName: name))
        defer { store.removePersistentDomain(forName: name) }
        let own = AppVersion("1.1", "1"), n = Count()
        let json = #"{"apps":[{"platform":"macos","version":"1.2","build":"5","sizeBytes":7,"file":"a.dmg","minOs":"15"}]}"#
        let shop = Shop(answer: { json }, asked: { n.n += 1 })
        let api = APIClient(base: URL(string: "https://a.example")!, transport: shop)
        let first = Updates(own: own, defaults: store)
        try await settle(first, api)
        #expect(first.offer?.version == "1.2" && n.n == 1)
        let again = Updates(own: own, defaults: store)
        try await settle(again, api)
        #expect(again.offer?.version == "1.2" && n.n == 1)
        // Обновились: прежняя находка больше не новая
        let updated = Updates(own: AppVersion("1.2", "5"), defaults: store)
        try await settle(updated, api)
        #expect(updated.offer == nil && n.n == 1)
        let broken = APIClient(base: URL(string: "https://b.example")!, transport: Shop(answer: { throw APIError.offline("") }, asked: { n.n += 1 }))
        try await settle(again, broken)
        #expect(again.offer == nil && again.step == .idle && n.n == 2)
    }
    /// Без подписи Developer ID — ни вопроса, ни строки
    @Test func unsigned() async throws {
        let n = Count()
        let u = Updates()
        try await settle(u, APIClient(base: URL(string: "https://a.example")!, transport: Shop(answer: { "{}" }, asked: { n.n += 1 })))
        #expect(u.offer == nil && n.n == 0)
    }
}

/// Установка на настоящих файлах. TEST_RUNNER_DMG — заверенный образ, TEST_RUNNER_APP — приложение старше него: меняется его копия,
/// само оно остаётся как есть и не запускается. TEST_RUNNER_TEAM — команда их подписи, TEST_RUNNER_ALIENS — папка с образами, которые ставить нельзя.
@Suite(.serialized, .enabled(if: env["DMG"] != nil && env["APP"] != nil && env["TEAM"] != nil))
struct InstallerTests {
    private let team = env["TEAM"] ?? ""
    private let folder = FileManager.default.temporaryDirectory.appending(path: "installer-\(UUID())")
    private func prepare(_ from: String) throws -> URL {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let app = folder.appending(path: "DalyCinema.app")
        try FileManager.default.copyItem(at: URL(fileURLWithPath: from), to: app)
        return app
    }
    private func version(_ app: URL) -> AppVersion? { AppVersion(info: NSDictionary(contentsOf: app.appending(path: "Contents/Info.plist")) as? [String: Any]) }

    @Test func replaces() throws {
        let app = try prepare(env["APP"]!), was = try #require(version(app))
        defer { try? FileManager.default.removeItem(at: folder) }
        let old = try Installer(app: app, team: team).install(FileHandle(forReadingFrom: URL(fileURLWithPath: env["DMG"]!)))
        defer { try? FileManager.default.removeItem(at: old) }
        #expect(try #require(version(app)) > was)
        #expect(version(old.appending(path: "DalyCinema.app")) == was)
        #expect(getxattr(app.path, "com.apple.quarantine", nil, 0, 0, 0) == -1)
        // Второй раз та же версия — уже не новая
        #expect(throws: UpdateRefusal.alien) { try Installer(app: app, team: team).install(FileHandle(forReadingFrom: URL(fileURLWithPath: env["DMG"]!))) }
    }
    @Test func otherTeam() throws {
        let app = try prepare(env["APP"]!), was = version(app)
        defer { try? FileManager.default.removeItem(at: folder) }
        #expect(throws: UpdateRefusal.broken) { try Installer(app: app, team: "AAAAAAAAAA").install(FileHandle(forReadingFrom: URL(fileURLWithPath: env["DMG"]!))) }
        #expect(version(app) == was)
    }
    @Test func locked() throws {
        let app = try prepare(env["APP"]!), was = version(app)
        try FileManager.default.setAttributes([.posixPermissions: 0o555], ofItemAtPath: folder.path)
        defer { try? FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: folder.path); try? FileManager.default.removeItem(at: folder) }
        #expect(throws: UpdateRefusal.blocked) { try Installer(app: app, team: team).install(FileHandle(forReadingFrom: URL(fileURLWithPath: env["DMG"]!))) }
        #expect(version(app) == was)
    }
    @Test func aliens() throws {
        let list = try env["ALIENS"].map { try FileManager.default.contentsOfDirectory(at: URL(fileURLWithPath: $0), includingPropertiesForKeys: nil).filter { $0.pathExtension == "dmg" } } ?? []
        for image in list {
            let app = try prepare(env["APP"]!), was = version(app)
            defer { try? FileManager.default.removeItem(at: folder) }
            #expect(throws: UpdateRefusal.alien, "\(image.lastPathComponent)") { try Installer(app: app, team: team).install(FileHandle(forReadingFrom: image)) }
            #expect(version(app) == was)
        }
    }
}
