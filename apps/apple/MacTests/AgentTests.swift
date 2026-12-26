import Foundation
import Testing

@MainActor
private func wait(_ what: String, _ seconds: Double = 8, _ ok: () -> Bool) async throws {
    let end = Date.now + seconds
    while !ok() {
        if Date.now > end { Issue.record("не дождались: \(what)"); throw CancellationError() }
        try await Task.sleep(for: .milliseconds(20))
    }
}

struct AgentLinkTests {
    @Test func states() {
        #expect(AgentEvent(line: #"{"type":"state","state":"connecting","reason":null,"server":"https://a"}"#) == .state(.connecting, nil))
        #expect(AgentEvent(line: #"{"type":"state","state":"online"}"#) == .state(.online, nil))
        #expect(AgentEvent(line: #"{"type":"state","state":"offline","reason":"unreachable"}"#) == .state(.offline, .unreachable))
        for r in ["bad_token", "replaced", "insecure", "old_agent", "old_server"] {
            #expect(AgentEvent(line: #"{"type":"state","state":"refused","reason":"\#(r)"}"#) == .state(.refused, AgentReason(rawValue: r)))
        }
        // Новая причина понятна как отказ, новое сообщение — пропускаем
        #expect(AgentEvent(line: #"{"type":"state","state":"refused","reason":"moon"}"#) == .state(.refused, .unknown))
        #expect(AgentEvent(line: #"{"type":"request","source":"Полка","host":"a.example","ok":false}"#) == .request(source: "Полка", host: "a.example", ok: false))
        for bad in ["", "привет", "{}", #"{"type":"state","state":"dancing"}"#, #"{"type":"later"}"#, #"{"type":"request","source":"Полка"}"#] { #expect(AgentEvent(line: bad) == nil) }
    }
    @Test func lines() {
        var c = LineCutter()
        #expect(c.add(Data("{\"a\"".utf8)) == [])
        #expect(c.add(Data(":1}\n\nдва\nхв".utf8)) == ["{\"a\":1}", "два"])
        // Буква, разрезанная между порциями
        #expect(c.add(Data("ост".utf8).prefix(3)) == [])
        #expect(c.add(Data("ост".utf8).dropFirst(3) + Data("\n".utf8)) == ["хвост"])
        #expect(c.add(Data(repeating: 65, count: LineCutter.limit + 5)) == [])
        #expect(c.add(Data("конец\nдальше\n".utf8)) == ["дальше"])
    }
    @Test func config() throws {
        let line = AgentConfig(server: "https://cinema.example", token: "dca_x", homeNetwork: true, thisComputer: false, name: "Mac\nМиры").line
        #expect(line.last == 0x0A && line.filter { $0 == 0x0A }.count == 1)
        let j = try #require(JSONSerialization.jsonObject(with: line) as? [String: Any])
        #expect(Set(j.keys) == ["server", "token", "homeNetwork", "thisComputer", "name"] && j["server"] as? String == "https://cinema.example" && j["homeNetwork"] as? Bool == true)
    }
    @Test func secure() {
        for ok in ["https://cinema.example", "http://localhost:8500", "http://127.0.0.1:8500", "http://[::1]:8500"] { #expect(AgentConfig.secure(URL(string: ok)!)) }
        for no in ["http://cinema.example", "http://192.168.1.5:8500", "http://localhost.example"] { #expect(!AgentConfig.secure(URL(string: no)!)) }
    }
    @MainActor @Test func words() {
        let all: [AgentModel.Status] = [.off, .paused, .connecting, .online, .offline(.unreachable)] + [.badToken, .replaced, .insecure, .oldAgent, .oldServer, .unknown].map { .refused($0) }
        for s in all {
            #expect(!AgentText.status(s).isEmpty)
            if case .refused = s { #expect(AgentText.why(s, host: nil)?.isEmpty == false) }
        }
    }
}

/// Процесс на подделке `scripts/fake-agent.sh`.
@MainActor
@Suite(.serialized)
struct AgentHostTests {
    private let dir: URL
    private let binary: URL
    init() throws {
        dir = FileManager.default.temporaryDirectory.appending(path: "agent-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        binary = dir.appending(path: "dalycinema-agent")
        try FileManager.default.copyItem(at: URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../scripts/fake-agent.sh"), to: binary)
    }
    private func file(_ name: String) -> String { (try? String(contentsOf: dir.appending(path: name), encoding: .utf8)) ?? "" }
    private var starts: Int { file("args").split(separator: "\n").count }
    private func config(_ token: String) -> AgentConfig { AgentConfig(server: "https://cinema.example", token: token, homeNetwork: false, thisComputer: true, name: "Mac Миры") }
    private func host(_ pauses: [Duration] = [.milliseconds(50)]) -> (AgentHost, () -> [AgentEvent]) {
        final class Log { var events: [AgentEvent] = [] }
        let log = Log(), h = AgentHost(binary: binary, pauses: pauses)
        h.onEvent = { log.events.append($0) }
        return (h, { log.events })
    }
    private func alive(_ pid: Int32) -> Bool { kill(pid, 0) == 0 }

    @Test func talksAndKeepsTheSecret() async throws {
        setenv("AGENT_TEST_SECRET", "чужой-ключ", 1)
        defer { unsetenv("AGENT_TEST_SECRET") }
        let (h, events) = host()
        h.start(config("dca_secret"))
        try await wait("запрос") { events().contains(.request(source: "Северная полка", host: "shelf.example", ok: true)) }
        #expect(events().contains(.state(.online, nil)))
        #expect(file("args") == "run --stdio\n")
        #expect(!file("env").contains("dca_secret") && !file("env").contains("чужой-ключ"))
        #expect(file("config").contains(#""token":"dca_secret""#) && file("config").contains(#""thisComputer":true"#))
        let pid = try #require(h.pid)
        h.stop()
        try await wait("выход") { !alive(pid) }
        #expect(file("end") == "stop\n")
        try await Task.sleep(for: .milliseconds(200))
        #expect(starts == 1)
    }
    @Test func risesAfterCrash() async throws {
        let (h, events) = host()
        h.start(config("once"))
        try await wait("подъём") { events().contains(.state(.online, nil)) }
        #expect(starts == 2)
        // Убили снаружи — тоже поднимаем
        let pid = try #require(h.pid)
        kill(pid, SIGKILL)
        try await wait("подъём после убийства") { starts == 3 && h.pid != nil && h.pid != pid }
        h.stop()
    }
    @Test func pausesGrow() async throws {
        let (h, _) = host([.milliseconds(50), .milliseconds(400), .seconds(30)])
        let t = ContinuousClock.now
        h.start(config("crash"))
        try await wait("третий запуск") { starts == 3 }
        #expect(t.duration(to: .now) >= .milliseconds(450))
        try await Task.sleep(for: .seconds(1))
        #expect(starts == 3)
        // Остановили во время паузы — больше не поднимается
        h.stop()
        #expect(h.pid == nil)
    }
    @Test func stopsFromInsideAnEvent() async throws {
        let h = AgentHost(binary: binary, pauses: [.milliseconds(50)])
        var refused = false
        h.onEvent = { if $0 == .state(.refused, .badToken) { refused = true; h.stop() } }
        h.start(config("refused"))
        try await wait("отказ") { refused }
        try await Task.sleep(for: .milliseconds(400))
        #expect(starts == 1 && h.pid == nil)
    }
    /// Два помощника разом вытесняли бы друг друга с сервера.
    @Test func oneAtATime() async throws {
        let (h, events) = host()
        h.start(config("slow"))
        try await wait("на связи") { events().contains(.state(.online, nil)) }
        h.start(config("slow"))
        h.start(config("dca_last"))
        try await wait("последние настройки") { file("config").contains("dca_last") && events().last != .state(.connecting, nil) }
        #expect(file("args") == "run --stdio\ngone\nrun --stdio\n")
        h.stop()
    }
    @Test func deafIsKilled() async throws {
        let (h, events) = host()
        h.start(config("deaf"))
        try await wait("на связи") { events().contains(.state(.online, nil)) }
        let pid = try #require(h.pid)
        h.stop()
        try await wait("выход") { !alive(pid) }
    }
    @Test func onlyForThisMac() {
        #expect(AgentHost.fits(URL(filePath: "/bin/ls")) && AgentHost.fits(binary))
        #expect(!AgentHost.fits(URL(filePath: "/bin/ls"), cpu: CPU_TYPE_POWERPC))
    }
    @Test func noBinary() async throws {
        let (h, events) = host([.seconds(30)])
        try FileManager.default.removeItem(at: binary)
        h.start(config("x"))
        #expect(events() == [.state(.connecting, nil)] && h.pid == nil)
        h.stop()
    }
}

/// Включение, выключение и токен — на поддельном сервере.
@MainActor
@Suite(.serialized)
struct AgentModelTests {
    private final class Runner: AgentRunning {
        var onEvent: ((AgentEvent) -> Void)?
        var configs: [AgentConfig] = []
        var running = false
        func start(_ c: AgentConfig) { configs.append(c); running = true }
        func stop() { running = false }
    }
    private actor Server: Transport {
        var roles = ["viewer", "admin"]
        var token: String?
        var issued = 0
        var known = true
        var computers: [String] = []
        var mayOwn = true
        var signedOut = false
        init(token: String? = nil) { self.token = token }
        func set(token: String?) { self.token = token }
        func set(roles: [String]) { self.roles = roles }
        func set(computers: [String]) { self.computers = computers }
        func forgetRoutes() { known = false }
        func revoke() { signedOut = true }
        nonisolated func socket(_ r: URLRequest) -> any Socket { fatalError() }
        func send(_ r: URLRequest) async throws -> (Data, Int) {
            func ok(_ s: String) -> (Data, Int) { (Data(s.utf8), 200) }
            if signedOut { return (Data(), 401) }
            switch (r.httpMethod ?? "GET", r.url!.path()) {
            case ("GET", "/api/me"):
                let list = roles.map { "\"\($0)\"" }.joined(separator: ",")
                return ok(#"{"id":"u","name":"Мира","email":"mira@example.com","roles":[\#(list)],"ownAgent":\#(mayOwn),"settings":{"audioLangs":["ru"],"audioStudios":[],"subtitleLang":"ru","subtitleMode":"forced","skip":{"recap":"ask","opening":"ask","ending":"ask","credits":"ask"},"autoplayNext":true,"quality":"original"}}"#)
            case (_, let p) where p.contains("/agent") && !known: return (Data(), 404)
            case ("GET", "/api/me/agents"):
                let list = computers.map { #"{"id":"\#($0)","name":"Mac","version":null,"os":null,"main":false,"online":false,"createdAt":"2026-12-22T10:00:00Z","lastSeenAt":null,"since":null,"tookMs":null}"# }.joined(separator: ",")
                return ok(#"{"allowed":\#(mayOwn),"max":5,"computers":[\#(list)],"shared":{"online":true,"lastSeenAt":null},"programs":[]}"#)
            case ("POST", "/api/me/agents"):
                issued += 1
                computers.append("o\(issued)")
                return ok(#"{"id":"o\#(issued)","token":"dca_own\#(issued)"}"#)
            case ("DELETE", let p) where p.hasPrefix("/api/me/agents/"): computers.removeAll { $0 == p.split(separator: "/").last.map(String.init) }; return (Data(), 204)
            case ("GET", "/api/admin/agent"):
                let t = token.map { #"{"id":"\#($0)","createdAt":"2026-12-22T10:00:00Z","lastSeenAt":null}"# } ?? "null"
                return ok(#"{"token":\#(t),"online":false,"host":"Mac mini","version":null,"os":null,"homeNetwork":false,"thisComputer":false,"since":null,"tookMs":null}"#)
            case ("POST", "/api/admin/agent/token"):
                issued += 1
                token = "t\(issued)"
                return ok(#"{"id":"t\#(issued)","token":"dca_\#(issued)"}"#)
            case ("DELETE", "/api/admin/agent/token"): token = nil; return (Data(), 204)
            case ("GET", "/api/admin/indexers"): return ok(#"[{"id":"1","name":"Полка","kind":"torznab","viaAgent":true},{"id":"2","name":"Архив","kind":"html","viaAgent":false},{"id":"3","name":"Плагин","kind":"plugin","viaAgent":true}]"#)
            case ("GET", "/api/admin/plugins"): return ok(#"[{"id":"p","name":"Плагин","viaAgent":true},{"id":"q","name":"Старый"}]"#)
            case ("GET", "/api/auth/methods"): return ok(#"{"serverName":"Дом","version":"1","oidc":null,"password":true}"#)
            default: return ok("{}")
            }
        }
    }
    private func setup(_ server: Server, vault: AgentVault = .memory(), base: String = "https://cinema.example") async throws -> (AppModel, Runner) {
        let defaults = try #require(UserDefaults(suiteName: "agent-tests"))
        defaults.removePersistentDomain(forName: "agent-tests")
        let runner = Runner(), own = Runner()
        let app = AppModel(agent: AgentModel(runner: runner, vault: vault, defaults: defaults), ownAgent: AgentModel(.own, runner: own, vault: .memory(), defaults: defaults))
        await app.launch(with: APIClient(base: URL(string: base)!, token: "t", transport: server))
        try #require(app.me != nil)
        return (app, runner)
    }

    @Test func onAndOff() async throws {
        let server = Server(), vault = AgentVault.memory()
        let (app, runner) = try await setup(server, vault: vault)
        #expect(!app.agent.enabled && app.agent.available)
        await app.agent.turnOn()
        #expect(runner.running && runner.configs.last?.token == "dca_1" && runner.configs.last?.homeNetwork == false && runner.configs.last?.thisComputer == false)
        #expect(vault.read("") == AgentToken(id: "t1", token: "dca_1") && app.agent.status == .connecting)
        runner.onEvent?(.state(.online, nil))
        #expect(app.agent.status == .online)
        try await wait("источники") { app.agent.sources != nil }
        // Источник из плагина не двоится
        #expect(app.agent.sources?.map(\.name) == ["Полка", "Плагин"])
        runner.onEvent?(.request(source: "Полка", host: "a.example", ok: true))
        #expect(app.agent.sources?.first?.seen == .init(host: "a.example", ok: true))
        app.agent.allow(homeNetwork: true)
        #expect(runner.configs.last?.homeNetwork == true)
        app.agent.pause(true)
        #expect(!runner.running && app.agent.status == .paused && app.agent.enabled)
        app.agent.pause(false)
        #expect(runner.running)
        await app.agent.turnOff()
        #expect(!runner.running && vault.read("") == nil && app.agent.status == .off && !app.agent.homeNetwork)
        #expect(await server.token == nil)
    }
    /// Администратор держит оба: выключил один — второй работает
    @Test func ownBesideShared() async throws {
        let server = Server()
        await server.set(computers: ["other"])
        let (app, shared) = try await setup(server)
        let own = try #require(app.ownAgent.runner as? Runner)
        await app.agent.turnOn()
        app.agent.allow(homeNetwork: true)
        // Второй компьютер человека места не занимает: вопроса нет
        await app.ownAgent.turnOn()
        #expect(own.configs.map(\.token) == ["dca_own2"] && app.ownAgent.id == "o2" && app.ownAgent.asking == nil)
        #expect(own.configs.last?.homeNetwork == false && own.configs.last?.name.isEmpty == false)
        await app.agent.turnOff()
        #expect(own.running && !shared.running && app.ownAgent.enabled)
        app.ownAgent.pause(true)
        #expect(AgentMenu.overall(app.agents) == .paused)
        app.ownAgent.pause(false)
        // Доступ забрали и вернули: тот же компьютер, а не ещё один
        own.onEvent?(.state(.refused, .badToken))
        #expect(!own.running && AgentMenu.overall(app.agents).isTrouble)
        await app.ownAgent.turnOn()
        #expect(own.running && own.configs.last?.token == "dca_own2")
        await app.ownAgent.turnOff()
        #expect(await server.computers == ["other"])
        #expect(!own.running && !app.ownAgent.enabled)
    }
    @Test func ownNeedsNoAdmin() async throws {
        let server = Server()
        await server.set(roles: ["viewer", "finder"])
        let (app, _) = try await setup(server)
        await app.ownAgent.turnOn()
        await app.recheck()
        #expect(app.ownAgent.enabled)
        await app.signOut()
        #expect(await server.computers.isEmpty)
        #expect(!app.ownAgent.enabled)
    }
    @Test func asksBeforeReplacing() async throws {
        let server = Server(token: "other")
        let (app, runner) = try await setup(server)
        await app.agent.turnOn()
        #expect(app.agent.asking?.host == "Mac mini" && runner.configs.isEmpty)
        #expect(await server.token == "other")
        await app.agent.turnOn(replacing: true)
        #expect(runner.running)
        // Нас сменил другой компьютер: выключая себя, его не трогаем
        await server.set(token: "third")
        runner.onEvent?(.state(.refused, .replaced))
        // Помощник ждёт, когда место освободится, а отказ с экрана не пропадает
        runner.onEvent?(.state(.connecting, nil))
        #expect(runner.running && app.agent.status == .refused(.replaced))
        runner.onEvent?(.state(.refused, .badToken))
        #expect(!runner.running && app.agent.status == .refused(.badToken))
        await app.agent.turnOff()
        #expect(await server.token == "third")
    }
    @Test func startsWithTheApp() async throws {
        let (app, runner) = try await setup(Server(token: "t1"), vault: .memory(AgentToken(id: "t1", token: "dca_1")))
        #expect(app.agent.enabled && runner.configs.map(\.token) == ["dca_1"])
    }
    @Test func roleLost() async throws {
        let server = Server(token: "t1"), vault = AgentVault.memory(AgentToken(id: "t1", token: "dca_1"))
        let (app, runner) = try await setup(server, vault: vault)
        await server.set(roles: ["viewer"])
        await app.recheck()
        #expect(!runner.running && !app.agent.enabled && vault.read("") == nil)
    }
    @Test func signOut() async throws {
        let server = Server(token: "t1"), vault = AgentVault.memory(AgentToken(id: "t1", token: "dca_1"))
        let (app, runner) = try await setup(server, vault: vault)
        await app.signOut()
        #expect(!runner.running && vault.read("") == nil)
        #expect(await server.token == nil)
    }
    @Test func signInRevoked() async throws {
        let server = Server(token: "t1"), vault = AgentVault.memory(AgentToken(id: "t1", token: "dca_1"))
        let (app, runner) = try await setup(server, vault: vault)
        await server.revoke()
        await app.recheck()
        try await wait("остановку") { !runner.running }
        #expect(vault.read("") == nil && !app.agent.enabled)
    }
    @Test func changeServer() async throws {
        let server = Server(token: "t1"), vault = AgentVault.memory(AgentToken(id: "t1", token: "dca_1"))
        let (app, runner) = try await setup(server, vault: vault)
        await app.changeServer()
        #expect(!runner.running && vault.read("") == nil && app.api == nil)
        #expect(await server.token == nil)
    }
    @Test func openNetworkAndOldServer() async throws {
        let (app, runner) = try await setup(Server(), base: "http://192.168.1.5:8500")
        #expect(!app.agent.secure)
        await app.agent.turnOn()
        #expect(app.toast?.text == AgentText.insecure && runner.configs.isEmpty)
        let old = Server()
        await old.forgetRoutes()
        let (second, idle) = try await setup(old)
        await second.agent.turnOn()
        #expect(second.toast?.text == AgentText.oldServer && idle.configs.isEmpty)
    }
}
