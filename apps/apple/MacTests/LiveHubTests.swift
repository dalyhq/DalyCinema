import Foundation
import Testing

private let env = ProcessInfo.processInfo.environment

/// Домашний агент с настоящими сервером, Хабом и помощником: TEST_RUNNER_SERVER, TEST_RUNNER_TOKEN (человек входит через Хаб)
/// и TEST_RUNNER_HELPER — собранный `dalycinema-agent`. Других компьютеров у человека быть не должно: при них этот останется запасным.
/// Компьютер остаётся в Хабе привязанным, общая папка — временная.
@MainActor
@Suite(.serialized, .enabled(if: env["SERVER"] != nil && env["TOKEN"] != nil && env["HELPER"] != nil))
struct LiveHubTests {
    private func wait(_ what: String, _ seconds: Double = 10, _ ok: () async throws -> Bool) async throws {
        let end = Date.now + seconds
        while try await !ok() {
            if Date.now > end { Issue.record("не дождались: \(what)"); throw CancellationError() }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    @Test func oneAgentForTwoApps() async throws {
        let helper = URL(filePath: try #require(env["HELPER"]))
        // Путь сокета Unix короткий, поэтому не `temporaryDirectory`
        let folder = URL(filePath: "/tmp/dc-\(UUID().uuidString.prefix(8))")
        defer { try? FileManager.default.removeItem(at: folder) }
        let d = UserDefaults(suiteName: "live-hub-tests")!
        d.removePersistentDomain(forName: "live-hub-tests")
        let app = AppModel(agent: AgentModel(runner: AgentHost(binary: helper), vault: .memory(), defaults: d), ownAgent: AgentModel(.own, runner: AgentHost(binary: helper), vault: .memory(), defaults: d),
                           homeAgent: HomeAgent(runner: AgentHost(binary: helper), folder: folder, defaults: d))
        await app.launch(with: APIClient(base: try #require(URL(string: env["SERVER"]!)), token: env["TOKEN"]))
        let a = app.homeAgent
        try await wait("Хаб") { a.rules && a.seen != nil }
        #expect(a.status == .off)

        await a.turnOn()
        try await wait("на связи") {
            if a.status == .replaced { Issue.record("работает другой компьютер: \(a.seen?.primary ?? "?"), уберите его в Хабе"); throw CancellationError() }
            return a.status == .online
        }
        let api = try #require(app.api)
        try await wait("сервер видит компьютер") { (try await api.get("/api/me/hub") as MyHub).agent?.shared?.online == true }

        // Рядом открыли DalyWave: тот же помощник под её именем
        let wave = AgentHost(binary: helper)
        var last: [String: Any] = [:]
        wave.onLine = { last = (try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any]) ?? last }
        wave.start(["hub", "--stdio"], HomeAgent.line(["dir": .string(folder.path(percentEncoded: false)), "app": .string("DalyWave")]))
        try await wait("соседка") { last["state"] as? String == "active" }
        #expect(last["here"] as? Bool == false && last["hostApp"] as? String == "DalyCinema")

        let start = Date.now
        a.quit()
        try await wait("соседка подхватила") { last["here"] as? Bool == true && last["state"] as? String == "active" }
        let took = Date.now.timeIntervalSince(start)
        print("ПЕРЕХВАТ \(Int(took * 1000)) мс")
        #expect(took < 1)
        wave.stop()
        await wave.left()
    }
}
