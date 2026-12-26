import SwiftUI
import UserNotifications

/// Уведомления, когда приложение закрыто. Работают, только если администратор вставил на сервере ключ Apple.
@MainActor @Observable
final class DevicePush: NSObject, @preconcurrency UNUserNotificationCenterDelegate {
    enum Problem: Equatable { case denied, other(String) }
    private(set) var state: PushState?
    private(set) var problem: Problem?
    private(set) var busy = false
    var mine: PushDevice? { state?.devices.first(where: \.current) }

    @ObservationIgnored private var waiting: CheckedContinuation<Data, any Error>?
    @ObservationIgnored private weak var app: AppModel?

    func load(_ app: AppModel) async {
        // Старый сервер уведомлений на устройства не знает: раздела просто нет
        do { state = try await app.api?.get("/api/me/push") } catch let e as APIError where e.isNotFound { state = nil } catch {}
    }
    /// При входе и запуске: Apple могла сменить адрес. Разрешения не спрашивает.
    func start(_ app: AppModel) async {
        await load(app)
        guard state?.apple == true, mine != nil, let token = try? await token() else { return }
        try? await send(app, token, renew: true)
    }
    func forget() { (state, problem) = (nil, nil) }

    /// По нажатию: система спросит разрешение.
    func turn(_ on: Bool, _ app: AppModel) async {
        busy = true
        defer { busy = false }
        problem = nil
        do {
            if on {
                guard try await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) else { problem = .denied; return }
                try await send(app, try await token())
            } else if let d = mine { try await app.api?.call("DELETE", "/api/me/push/\(d.id)") }
            await load(app)
        } catch let e as APIError { app.handle(e) } catch is Unsigned {
            problem = .other(L("Приложение собрали без права на\u{00A0}уведомления Apple. Скажите об этом тому, кто его установил."))
        } catch { problem = .other(error.localizedDescription) }
    }
    func remove(_ d: PushDevice, _ app: AppModel) async {
        do { try await app.api?.call("DELETE", "/api/me/push/\(d.id)"); await load(app) } catch { app.handle(error) }
    }
    func test(_ app: AppModel) async {
        struct Answer: Codable, Sendable { var ok: Bool; var error: String? }
        busy = true
        defer { busy = false }
        do {
            guard let r: Answer = try await app.api?.send("POST", "/api/me/push/test") else { return }
            app.say(r.ok ? L("Отправили") : L("Не дошло: \(r.error ?? L("причина неизвестна"))"))
            if !r.ok { await load(app) }
        } catch { app.handle(error) }
    }

    // MARK: Адрес у Apple

    private struct Unsigned: Error {}
    private func token() async throws -> Data {
        guard waiting == nil else { throw CancellationError() }
        // Без сети система может не ответить вовсе
        let late = Task { try await Task.sleep(for: .seconds(20)); registered(.failure(URLError(.timedOut))) }
        defer { late.cancel() }
        return try await withCheckedThrowingContinuation {
            waiting = $0
            #if os(macOS)
            NSApplication.shared.registerForRemoteNotifications()
            #else
            UIApplication.shared.registerForRemoteNotifications()
            #endif
        }
    }
    func registered(_ r: Result<Data, any Error>) {
        let w = waiting
        waiting = nil
        // 3000 — в подписи нет aps-environment
        w?.resume(with: r.mapError { e in let n = e as NSError; return n.domain == NSCocoaErrorDomain && n.code == 3000 ? Unsigned() : e })
    }
    private func send(_ app: AppModel, _ token: Data, renew: Bool = false) async throws {
        let address: [String: JSONBody.Value] = ["token": .string(token.map { String(format: "%02x", $0) }.joined()), "topic": .string(Bundle.main.bundleIdentifier ?? "")]
        try await app.api?.call("PUT", "/api/me/push", JSONBody(["apple": .object(address)].merging(renew ? ["renew": .bool(true)] : [:]) { $1 }))
    }

    // MARK: Показ и нажатие

    func listen(_ app: AppModel) {
        self.app = app
        UNUserNotificationCenter.current().delegate = self
    }
    func userNotificationCenter(_ c: UNUserNotificationCenter, willPresent n: UNNotification, withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void) {
        if let app { Task { await app.inbox.refresh(app) } }
        // Кино баннером не перебиваем
        done(app?.playerVisible == true ? [.list] : [.banner, .list, .sound])
    }
    func userNotificationCenter(_ c: UNUserNotificationCenter, didReceive r: UNNotificationResponse, withCompletionHandler done: @escaping () -> Void) {
        let info = r.notification.request.content.userInfo
        let (id, kind, href) = (info["id"] as? String, info["kind"] as? String, info["href"] as? String)
        if r.actionIdentifier == UNNotificationDefaultActionIdentifier, let app, let href { Task { await open(app, id, kind.flatMap(NoticeKind.init) ?? .unknown, href) } }
        done()
    }
    private func open(_ app: AppModel, _ id: String?, _ kind: NoticeKind, _ href: String) async {
        // Приложение могло запуститься от этого нажатия
        for _ in 0..<100 where app.me == nil && app.phase == .launching { try? await Task.sleep(for: .milliseconds(100)) }
        guard app.me != nil else { return }
        if app.playerVisible { await app.closePlayer() }
        app.jump = app.route(href, kind) ?? (kind == .invite ? nil : .notices)
        if let id, UUID(uuidString: id) != nil {
            try? await app.api?.call("POST", "/api/notifications/read", JSONBody(["ids": .strings([id])]))
            await app.inbox.refresh(app)
        }
    }
}

struct PushScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(\.openURL) private var openURL
    private var push: DevicePush { app.push }

    /// Те же группы, что на сайте: только о том, что этому человеку приходит
    private static func topics(_ me: Me) -> [(name: String, kinds: [String])] {
        [(L("Новые серии"), ["episode"]), (me.has(\.downloads) ? L("Фильм вышел в\u{00A0}хорошем качестве") : L("Фильм вышел"), ["released"])]
            + (me.has(\.requests) ? [(L("Мои заявки"), ["available", "approved", "declined"])] : [])
            + [(L("Приглашения в\u{00A0}комнату"), ["invite"]), (L("Друзья и\u{00A0}их советы"), ["friend", "advice"])]
            + (me.canApprove ? [(L("Чужие заявки"), ["request"])] : []) + (me.roles.contains(.admin) ? [(L("Неполадки сервера"), ["problem"])] : [])
    }
    private var wishes: NotifySettings { app.me?.settings.notify ?? NotifySettings() }

    var body: some View {
        Form {
            Group {
            Section {
                Toggle(L("Уведомления на\u{00A0}это устройство"), isOn: Binding { push.mine != nil } set: { v in Task { await push.turn(v, app) } }).tint(.amber).disabled(push.busy)
                if push.mine != nil { Button(L("Проверить")) { Task { await push.test(app) } }.disabled(push.busy) }
                #if os(iOS) || os(visionOS)
                if push.problem == .denied { Button(L("Открыть настройки")) { if let u = URL(string: UIApplication.openNotificationSettingsURLString) { openURL(u) } } }
                #endif
            } footer: {
                switch push.problem {
                case .denied: Text(L("Уведомления запрещены в\u{00A0}настройках системы. Разрешите их там и\u{00A0}включите ещё раз."))
                case .other(let text): Text(text)
                case nil: Text(push.mine?.error.map { L("Не дошло: \($0)") } ?? L("Придут, даже когда приложение закрыто."))
                }
            }
            if let list = push.state?.devices, !list.isEmpty {
                Section {
                    ForEach(app.me.map(Self.topics) ?? [], id: \.name) { t in
                        Toggle(t.name, isOn: Binding { wishes.wants(t.kinds) } set: { v in save { $0.set(t.kinds, on: v) } }).tint(.amber)
                    }
                } header: { Text(L("О чём сообщать")) } footer: { Text(L("На\u{00A0}устройства. В\u{00A0}колокольчике останется всё.")) }
                Section {
                    Toggle(L("Тихие часы"), isOn: Binding { wishes.quiet != nil } set: { v in save { $0.quiet = v ? Self.hours("23:00", "08:00") : nil } }).tint(.amber)
                    if let q = wishes.quiet {
                        hour(L("С"), q.from) { v in save { $0.quiet = Self.hours(v, q.to) } }
                        hour(L("До"), q.to) { v in save { $0.quiet = Self.hours(q.from, v) } }
                    }
                } footer: { Text(L("Всё, что придёт за\u{00A0}это время, покажем после.")) }
                if list.contains(where: { !$0.current }) {
                    Section(L("Где ещё включены")) {
                        ForEach(list.filter { !$0.current }) { d in
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(d.name).foregroundStyle(Color.text1)
                                    Text(d.error.map { L("Не дошло: \($0)") } ?? L("Было на связи \(Format.ago(d.lastSeenAt))")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                                }
                                Spacer()
                                Button(L("Убрать")) { Task { await push.remove(d, app) } }.foregroundStyle(Color.text2).buttonStyle(.borderless).accessibilityLabel(L("Убрать: \(d.name)"))
                            }
                        }
                    }
                }
            }
            }
            .quietRows()
        }
        .quietForm(L("Уведомления"))
        .task { await push.load(app) }
    }

    private func hour(_ name: String, _ clock: String, _ set: @escaping (String) -> Void) -> some View {
        let day = Calendar.current.startOfDay(for: .now)
        return DatePicker(name, selection: Binding { Calendar.current.date(byAdding: .minute, value: NotifySettings.minutes(clock), to: day) ?? day } set: { d in
            let c = Calendar.current.dateComponents([.hour, .minute], from: d)
            set(NotifySettings.clock((c.hour ?? 0) * 60 + (c.minute ?? 0)))
        }, displayedComponents: .hourAndMinute)
    }
    private static func hours(_ from: String, _ to: String) -> NotifySettings.Quiet {
        .init(from: from, to: to, zone: TimeZone.current.identifier, offset: TimeZone.current.secondsFromGMT() / 60)
    }
    private func save(_ change: (inout NotifySettings) -> Void) {
        var n = wishes
        change(&n)
        let quiet = n.quiet.map { q in JSONBody.Value.object(["from": .string(q.from), "to": .string(q.to), "zone": .string(q.zone ?? ""), "offset": .int(q.offset ?? 0)]) }
        Task { await app.updateSettings(JSONBody(["notify": .object(["off": .strings(n.off ?? []), "quiet": quiet ?? .null])])) }
    }
}
