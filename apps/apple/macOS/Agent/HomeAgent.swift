import Foundation
import Observation

/// Кто говорит с помощником `dalycinema-agent hub --stdio`.
@MainActor
protocol HomeRunning: AnyObject {
    var onLine: ((String) -> Void)? { get set }
    func start(_ arguments: [String], _ line: Data)
    func send(_ line: Data)
    func stop()
    func left() async
}

/// Состояние агента, каким его видят все приложения Daly на этом Mac.
struct HomeStatus: Decodable, Equatable, Sendable {
    enum State: String, LenientEnum { case unlinked, off, connecting, active, standby, offline, refused; static let fallback = State.connecting }
    enum Reason: String, LenientEnum {
        case unreachable, unlinked, replaced, oldAgent = "old_agent", insecure, broken, other
        static let fallback = Reason.other
    }
    var state: State
    var reason: Reason?
    /// Агент живёт в этом приложении; если нет — в `hostApp`
    var here = false
    var hostApp: String?
    /// Работающий компьютер, если это не этот
    var primary: String?
    var sub: String?
    var homeNetwork = false
    var thisComputer = false

    /// Незнакомое слово помощника: он может быть новее приложения
    enum Word: Equatable {
        case status(HomeStatus), register(fingerprint: String, name: String, os: String), request(source: String, host: String, ok: Bool), failed
        init?(line: String) {
            struct Kind: Decodable { var type: String }
            struct Me: Decodable { var fingerprint: String; var name: String; var os: String }
            struct Went: Decodable { var source: String; var host: String; var ok: Bool }
            let d = Data(line.utf8), j = JSONDecoder()
            switch (try? j.decode(Kind.self, from: d))?.type {
            case "status": guard let s = try? j.decode(HomeStatus.self, from: d) else { return nil }; self = .status(s)
            case "register": guard let m = try? j.decode(Me.self, from: d) else { return nil }; self = .register(fingerprint: m.fingerprint, name: m.name, os: m.os)
            case "request": guard let r = try? j.decode(Went.self, from: d) else { return nil }; self = .request(source: r.source, host: r.host, ok: r.ok)
            case "failed": self = .failed
            default: return nil
            }
        }
    }
}

/// Домашний агент DalyHub: один на компьютер и общий с DalyWave. Живёт в том из открытых приложений, которое успело первым, а когда
/// его закрывают, место занимает другое. Работает, когда сервер подключён к Хабу и человек вошёл через него; без Хаба остаются
/// прежние агенты (`AgentModel`).
@MainActor @Observable
final class HomeAgent {
    private(set) var hub: MyHub?
    private(set) var seen: HomeStatus?
    private(set) var busy = false
    /// Приостановили из строки меню: значок остаётся, чтобы было откуда продолжить
    private var paused = false

    /// Здесь правит Хаб: прежних агентов не показываем
    var rules: Bool { hub?.rules == true && runner != nil }
    /// Этот Mac привязан к другому человеку: включить — значит забрать его себе
    var foreign: Bool { seen?.sub.map { $0 != hub?.sub } ?? false }

    var status: AgentModel.Status {
        guard rules, let s = seen, !foreign else { return .off }
        return switch s.state {
        case .unlinked: .off
        case .off: paused ? .paused : .off
        case .connecting: .connecting
        case .active: .online
        case .standby: .replaced
        case .offline: .offline(.unreachable)
        case .refused: switch s.reason {
            case .unlinked, .broken: .refused(.badToken)
            case .insecure: .refused(.insecure)
            case .oldAgent: .refused(.oldAgent)
            default: .refused(.unknown)
            }
        }
    }
    /// Положение переключателя: отвязанный компьютер — это выключенный, включить заново и значит привязать
    var enabled: Bool { status != .off && status != .refused(.badToken) }
    /// Держит приложение без окна. Агент в соседнем приложении — его забота
    var holds: Bool { enabled && seen?.here == true }
    var homeNetwork: Bool { seen?.homeNetwork == true && !foreign }
    var thisComputer: Bool { seen?.thisComputer == true && !foreign }

    @ObservationIgnored private weak var app: AppModel?
    @ObservationIgnored private(set) var runner: (any HomeRunning)?
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let folder: URL
    @ObservationIgnored private var running = false
    /// Помощник отвечает на «чем привязать» следующей строкой
    @ObservationIgnored private var asked: CheckedContinuation<HomeStatus.Word?, Never>?
    @ObservationIgnored private var activity: (any NSObjectProtocol)?
    /// В этом приложении входил человек с Хабом: помощника поднимаем сразу, не дожидаясь сервера, а при выходе отпускаем компьютер
    private static let joined = "homeAgent"

    init(runner: (any HomeRunning)? = AgentHost.bundled.map { AgentHost(binary: $0) }, folder: URL = HomeAgent.shared, defaults: UserDefaults = .standard) {
        (self.runner, self.folder, self.defaults) = (runner, folder, defaults)
    }

    /// Папка всех приложений Daly. DalyCinema живёт в песочнице, поэтому общее место — папка группы приложений; в сборке без
    /// подписи группы нет, и общая папка обычная.
    nonisolated static let shared: URL = {
        let group = (SecTaskCreateFromSelf(nil).flatMap { SecTaskCopyValueForEntitlement($0, "com.apple.security.application-groups" as CFString, nil) } as? [String])?
            .first { $0.hasSuffix(".rest.daly") }
        return group.flatMap { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: $0) }?.appending(path: "Agent")
            ?? URL.homeDirectory.appending(path: ".config/daly")
    }()

    // MARK: Жизнь вместе с входом

    func attach(_ app: AppModel) {
        self.app = app
        #if DEBUG
        if app.api?.transport is MockTransport { runner = MockHome.current }
        #endif
        runner?.onLine = { [weak self] in self?.hear($0) }
        if app.api?.token != nil, defaults.bool(forKey: Self.joined) { run() }
    }

    /// Вход подтверждён. Сервер не ответил — остаётся прежнее: из-за пропавшей на минуту сети компьютер не отвязывают.
    func check(_ me: Me) async {
        guard runner != nil, let api = app?.api else { return }
        let new: MyHub
        do { new = try await api.get("/api/me/hub") } catch let e as APIError where e.isNotFound { new = MyHub(connected: false, account: false) } catch { return }
        guard app?.api?.base == api.base, app?.api?.token != nil else { return }
        guard new.rules, me.canOwnAgent || me.canShareAgent else { return forget() }
        hub = new
        defaults.set(true, forKey: Self.joined)
        run()
        settle()
        await adopt()
    }

    /// Вышли. Компьютер остаётся привязан, только пока тот же человек вошёл в соседнем приложении: решает сам помощник.
    func forget() {
        guard hub != nil || defaults.bool(forKey: Self.joined) else { return }
        if defaults.bool(forKey: Self.joined) {
            run()
            tell(["type": .string("leave")])
            defaults.removeObject(forKey: Self.joined)
        }
        quit()
        if enabled { login(false) }
        (hub, seen, paused) = (nil, nil, false)
        settle()
    }

    /// Приложение закрывается
    func quit() {
        runner?.stop()
        running = false
        asked?.resume(returning: nil)
        asked = nil
    }
    func left() async { await runner?.left() }

    // MARK: Что просит человек

    func turnOn() async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        // Отказ сам не пройдёт — привязываем заново
        if seen?.sub != nil, !foreign, !status.isTrouble { set("enabled", true) } else { await tie() }
        paused = false
    }
    func turnOff() { paused = false; login(false); set("enabled", false) }
    func pause(_ on: Bool) { paused = on; set("enabled", !on) }
    func allow(homeNetwork on: Bool) { set("homeNetwork", on) }
    func allow(thisComputer on: Bool) { set("thisComputer", on) }

    /// Токен моста есть только у сервера: он и привязывает компьютер от имени вошедшего.
    private func tie() async {
        guard let api = app?.api, running else { return }
        let word = await withCheckedContinuation { c in
            asked?.resume(returning: nil)
            asked = c
            tell(["type": .string("register"), "name": .string(Host.current().localizedName ?? "Mac"), "os": .string("macOS")])
        }
        guard case .register(let fingerprint, let name, let os) = word else { app?.say(HomeText.failed); return }
        struct Tied: Codable, Sendable { var machineId: String; var token: String; var hubUrl: String; var tunnelUrl: String; var sub: String? }
        do {
            let t: Tied = try await api.send("POST", "/api/me/hub/computer", JSONBody(["fingerprint": .string(fingerprint), "name": .string(name), "os": .string(os)]))
            // Пока ждали, могли выйти
            guard app?.api?.base == api.base, app?.api?.token != nil, running else { return }
            var link: [String: JSONBody.Value] = ["type": .string("link"), "machineId": .string(t.machineId), "token": .string(t.token), "hubUrl": .string(t.hubUrl), "tunnelUrl": .string(t.tunnelUrl)]
            if let sub = t.sub { link["sub"] = .string(sub) }
            tell(link)
            await until { $0.sub == t.sub && $0.state != .unlinked }
        } catch { app?.handle(error) }
    }

    /// Прежний агент был включён — человек уже согласился, что этот Mac работает. Переезжает и разрешённое, прежний прощается с сервером.
    private func adopt() async {
        guard rules, let app, let old = app.agents.first(where: \.enabled) else { return }
        await until { _ in true }
        if !enabled {
            let (home, here) = (app.agents.contains { $0.enabled && $0.homeNetwork }, app.agents.contains { $0.enabled && $0.thisComputer })
            await turnOn()
            guard enabled else { return }
            if home { allow(homeNetwork: true) }
            if here { allow(thisComputer: true) }
            if old.status == .paused { pause(true) }
        }
        for a in app.agents where a.enabled { await a.turnOff() }
    }

    // MARK: Помощник

    private func run() {
        guard !running, let runner else { return }
        running = true
        runner.start(["hub", "--stdio"], Self.line(["dir": .string(folder.path(percentEncoded: false)), "app": .string("DalyCinema")]))
    }
    /// Без агента запускаться при входе в систему незачем
    private func login(_ on: Bool) { if let a = app?.ownAgent, a.atLogin { a.launch(atLogin: on) } }
    /// Система запустила приложение при входе: окно закрывают, только узнав, работает ли агент
    func known() async { if running { await until { $0.state != .connecting || $0.hostApp != nil } } }
    private func set(_ key: String, _ on: Bool) { tell(["type": .string("set"), key: .bool(on)]) }
    private func tell(_ order: [String: JSONBody.Value]) { if running { runner?.send(Self.line(order)) } }
    static func line(_ order: [String: JSONBody.Value]) -> Data { ((try? JSONEncoder().encode(JSONBody(order))) ?? Data("{}".utf8)) + Data("\n".utf8) }
    /// Помощник меняет настройки сам, чуть позже: переключатель не должен дёрнуться назад.
    private func until(_ ok: (HomeStatus) -> Bool) async {
        for _ in 0..<150 where running && !(seen.map(ok) ?? false) { try? await Task.sleep(for: .milliseconds(20)) }
    }

    private func hear(_ line: String) {
        switch HomeStatus.Word(line: line) {
        case .status(let s):
            let mine = s.sub != nil && s.sub == hub?.sub
            // Привязали в соседнем приложении: здесь вошёл тот же человек
            if mine, seen?.sub != s.sub { tell(["type": .string("join")]) }
            seen = s
            settle()
        case .register?, .failed?:
            asked?.resume(returning: HomeStatus.Word(line: line))
            asked = nil
        case .request?, nil: break
        }
    }
    /// Без окна система усыпила бы приложение, а с ним и помощника
    private func settle() {
        if holds { activity = activity ?? ProcessInfo.processInfo.beginActivity(options: .userInitiatedAllowingIdleSystemSleep, reason: "Home agent") } else if let a = activity {
            ProcessInfo.processInfo.endActivity(a)
            activity = nil
        }
    }
}
