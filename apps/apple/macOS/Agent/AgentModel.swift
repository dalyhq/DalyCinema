import Foundation
import Observation
import ServiceManagement

struct AgentInfo: Codable, Equatable, Sendable {
    struct Token: Codable, Equatable, Sendable { var id: String; var createdAt: Date; var lastSeenAt: Date? }
    var token: Token?
    var online: Bool
    var host: String?
    var version: String?
    var os: String?
    var homeNetwork: Bool
    var thisComputer: Bool
    var since: Date?
    var tookMs: Int?
}

/// Свой токен агента: id отличает его от выданного другому компьютеру.
struct AgentToken: Codable, Equatable, Sendable { var id: String; var token: String }

/// Где лежит токен. В тестах и на встроенных данных — в памяти.
@MainActor
struct AgentVault {
    var read: (String) -> AgentToken?
    var write: (AgentToken?, String) -> Void

    static func keychain(_ service: String) -> AgentVault {
        AgentVault {
            Keychain.read($0, service: service).flatMap { try? JSONDecoder().decode(AgentToken.self, from: Data($0.utf8)) }
        } write: { t, server in
            Keychain.write(t.flatMap { try? JSONEncoder().encode($0) }.map { String(decoding: $0, as: UTF8.self) }, server, service: service)
        }
    }
    static func memory(_ start: AgentToken? = nil) -> AgentVault {
        final class Box { var token: AgentToken?; init(_ t: AgentToken?) { token = t } }
        let b = Box(start)
        return AgentVault { _ in b.token } write: { t, _ in b.token = t }
    }
}

/// Домашний агент на этом Mac: плагины и источники ходят к своим сайтам отсюда.
@MainActor @Observable
final class AgentModel {
    /// Общий — за всех, у кого нет своего, его ставит администратор. Личный — только за хозяина входа
    enum Kind { case shared, own }
    let kind: Kind
    enum Status: Equatable { case off, paused, connecting, online, offline(AgentReason?), refused(AgentReason)
        /// Место занял другой агент: этот вернётся сам, чинить здесь нечего
        static let replaced = Status.refused(.replaced)
        var isTrouble: Bool { if case .refused = self { self != .replaced } else { false } }
    }
    /// Адрес с http в домашней сети приложению годится, а токену агента — нет
    var secure: Bool { app?.api.map { AgentConfig.secure($0.base) } ?? true }

    /// Источник или плагин, который ходит через агента
    struct Source: Identifiable, Equatable { var id: String; var name: String; var seen: Seen? }
    struct Seen: Equatable { var host: String; var ok: Bool }

    private(set) var status = Status.off
    var id: String? { mine?.id }
    private(set) var info: AgentInfo?
    private(set) var sources: [Source]?
    private(set) var busy = false
    /// Уже настроен на другом компьютере: спрашиваем, прежде чем отключить его
    var asking: AgentInfo?
    var enabled: Bool { status != .off }
    /// Приложение собрано без помощника
    var available: Bool { runner != nil }

    private(set) var homeNetwork = false
    private(set) var thisComputer = false
    private(set) var atLogin = false
    /// Система ждёт разрешения в «Системных настройках»
    private(set) var loginBlocked = false

    @ObservationIgnored private weak var app: AppModel?
    @ObservationIgnored private(set) var runner: (any AgentRunning)?
    @ObservationIgnored private var vault: AgentVault
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private var mine: AgentToken?
    @ObservationIgnored private var server: URL?
    @ObservationIgnored private var seen: [String: Seen] = [:]
    @ObservationIgnored private var watch: Task<Void, Never>?
    @ObservationIgnored private var activity: (any NSObjectProtocol)?

    init(_ kind: Kind = .shared, runner: (any AgentRunning)? = AgentHost.bundled.map { AgentHost(binary: $0) }, vault: AgentVault? = nil, defaults: UserDefaults = .standard) {
        (self.kind, self.runner, self.vault, self.defaults) = (kind, runner, vault ?? .keychain(kind == .own ? Keychain.ownAgent : Keychain.agent), defaults)
        key = kind == .own ? .init(paused: "ownAgentPaused", home: "ownAgentHomeNetwork", computer: "ownAgentThisComputer")
            : .init(paused: "agentPaused", home: "agentHomeNetwork", computer: "agentThisComputer")
    }

    private struct Key { let paused, home, computer: String }
    @ObservationIgnored private let key: Key

    // MARK: Жизнь вместе с входом

    /// Адрес сервера известен: если агент был включён, поднимаем сразу, не дожидаясь экрана.
    func attach(_ app: AppModel) {
        // «Повторить» без связи: агент уже поднят, лишний раз не дёргаем
        guard let api = app.api, !enabled || server != api.base else { return }
        #if DEBUG
        if api.transport is MockTransport { (runner, vault) = MockAgent.parts(kind) }
        #endif
        self.app = app
        server = api.base
        homeNetwork = defaults.bool(forKey: key.home)
        thisComputer = defaults.bool(forKey: key.computer)
        runner?.onEvent = { [weak self] in self?.hear($0) }
        refreshLogin()
        // Вход пропал — токену агента тоже нечего здесь лежать
        guard api.token != nil else { return vault.write(nil, api.base.absoluteString) }
        guard let t = vault.read(api.base.absoluteString) else { return }
        mine = t
        run()
    }

    /// Вход подтверждён: прав администратора больше нет — общему агенту здесь не место. Личному хватает отказа сервера:
    /// вернут доступ — тот же компьютер подключится снова. На сервере без загрузок делать нечего обоим.
    func check(_ me: Me) { if enabled, kind == .shared ? !me.canShareAgent : !me.has(\.downloads) { forget() } }

    /// Останавливает и стирает токен. Сервер не спрашиваем: вызывается и когда вход уже отозван.
    func forget() {
        runner?.stop()
        watch?.cancel()
        watch = nil
        if let activity { ProcessInfo.processInfo.endActivity(activity) }
        activity = nil
        if let server { vault.write(nil, server.absoluteString) }
        let last = app.map { a in a.agents.allSatisfy { $0 === self || !$0.enabled } && !a.homeAgent.enabled } ?? true
        if mine != nil, last, SMAppService.mainApp.status == .enabled { try? SMAppService.mainApp.unregister() }
        for k in [key.paused, key.home, key.computer] { defaults.removeObject(forKey: k) }
        (mine, info, sources, asking) = (nil, nil, nil, nil)
        (homeNetwork, thisComputer, seen) = (false, false, [:])
        status = .off
        refreshLogin()
    }

    /// Выключили сами: сервер тоже забывает токен — но только наш, а не того, кто нас сменил.
    func turnOff() async {
        let id = mine?.id
        forget()
        guard let id, let api = app?.api else { return }
        // Включат снова раньше ответа — отозвали бы уже новый токен
        busy = true
        defer { busy = false }
        if kind == .own { try? await api.call("DELETE", "/api/me/agents/\(id)"); return }
        let now: AgentInfo? = try? await api.get("/api/admin/agent", timeout: 5)
        if now?.token?.id == id { try? await api.call("DELETE", "/api/admin/agent/token") }
    }

    /// Токен приложение просит само. `replacing` — человек согласился отключить другой компьютер.
    func turnOn(replacing: Bool = false) async {
        guard let app, let api = app.api, runner != nil, !busy else { return }
        guard AgentConfig.secure(api.base) else { return app.say(AgentText.insecure) }
        busy = true
        defer { busy = false }
        do {
            guard let t = try await token(api, replacing: replacing) else { return }
            // Пока ждали, могли выйти или сменить сервер
            guard app.api?.base == api.base, app.api?.token != nil else { return }
            vault.write(t, api.base.absoluteString)
            mine = t
            defaults.set(false, forKey: key.paused)
            run()
        } catch let e as APIError where e.isNotFound { app.say(AgentText.oldServer) } catch { app.handle(error) }
    }

    /// nil — сначала вопрос человеку
    private func token(_ api: APIClient, replacing: Bool) async throws -> AgentToken? {
        if kind == .own {
            let now: OwnAgents = try await api.get("/api/me/agents")
            // Доступ забирали и вернули: этот Mac там уже записан
            if let mine, now.computers.contains(where: { $0.id == mine.id }) { return mine }
            return try await api.send("POST", "/api/me/agents", JSONBody(["name": .string(Self.computerName)]))
        }
        let now: AgentInfo = try await api.get("/api/admin/agent")
        info = now
        if let t = now.token, t.id != mine?.id, !replacing { asking = now; return nil }
        return try await api.send("POST", "/api/admin/agent/token")
    }
    private static var computerName: String { Host.current().localizedName ?? "Mac" }

    func pause(_ on: Bool) {
        guard enabled else { return }
        defaults.set(on, forKey: key.paused)
        run()
    }
    func allow(homeNetwork on: Bool) { homeNetwork = on; defaults.set(on, forKey: key.home); run() }
    func allow(thisComputer on: Bool) { thisComputer = on; defaults.set(on, forKey: key.computer); run() }
    /// Приложение закрывается
    func quit() { runner?.stop() }
    /// Приложение сейчас откроется заново: помощник выходит, а настройки и токен остаются
    func leave() async { quit(); await runner?.left() }

    private func run() {
        guard let mine, let server else { return }
        if defaults.bool(forKey: key.paused) {
            runner?.stop()
            status = .paused
        } else {
            status = .connecting
            runner?.start(AgentConfig(server: server.absoluteString, token: mine.token, homeNetwork: homeNetwork, thisComputer: thisComputer,
                                      name: Self.computerName))
        }
        // Без окна система усыпила бы приложение, и упавшего помощника некому было бы поднять
        activity = activity ?? ProcessInfo.processInfo.beginActivity(options: .userInitiatedAllowingIdleSystemSleep, reason: "Home agent")
        watch = watch ?? Task { [weak self] in
            // Роль могли снять, а вход отозвать, пока окна нет
            while (try? await Task.sleep(for: .seconds(60))) != nil { await self?.app?.recheck() }
        }
    }

    private func hear(_ e: AgentEvent) {
        guard enabled, status != .paused else { return }
        switch e {
        // Помощник пробует снова после отказа: показываем отказ, пока не ответят иначе
        case .state(.connecting, _): if case .refused = status {} else { status = .connecting }
        case .state(.online, _):
            status = .online
            Task { await refresh() }
        case .state(.offline, let why): status = .offline(why)
        case .state(.refused, let why):
            status = .refused(why ?? .unknown)
            if why?.isFinal == true { runner?.stop() }
            Task { await refresh() }
        case .request(let source, let host, let ok):
            seen[source] = Seen(host: host, ok: ok)
            sources = sources?.map { var s = $0; s.seen = seen[s.name] ?? s.seen; return s }
        }
    }

    // MARK: Что показать

    func refresh() async {
        guard kind == .shared, let api = app?.api, app?.me?.canShareAgent == true else { return }
        struct Item: Decodable, Sendable { var id: String; var name: String; var kind: String?; var viaAgent: Bool? }
        if let i: AgentInfo = try? await api.get("/api/admin/agent") { info = i }
        async let indexers: [Item]? = api.get("/api/admin/indexers")
        async let plugins: [Item]? = api.get("/api/admin/plugins")
        // Источник из плагина — тот же плагин: показываем один раз
        let a = (try? await indexers)?.filter { $0.kind != "plugin" }, b = try? await plugins
        guard a != nil || b != nil else { return }
        sources = ((a ?? []) + (b ?? [])).filter { $0.viaAgent == true }.map { Source(id: $0.id, name: $0.name, seen: seen[$0.name]) }
    }

    // MARK: Вместе с системой

    func refreshLogin() {
        let s = SMAppService.mainApp.status
        (atLogin, loginBlocked) = (s == .enabled || s == .requiresApproval, s == .requiresApproval)
    }
    func launch(atLogin on: Bool) {
        do { if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() } } catch { app?.say(error.localizedDescription) }
        refreshLogin()
    }
}
