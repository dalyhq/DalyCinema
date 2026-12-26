import AuthenticationServices
import SwiftUI
import UniformTypeIdentifiers

/// Плагины глазами человека: свои аккаунты на их сайтах и что им можно рассказать.
struct MyPluginsScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var all = Loader<All>()
    @State private var asking: MyPlugin?

    struct All: Sendable {
        var mine: [MyPlugin]
        var doors: [PluginDoor]
        var isEmpty: Bool { mine.isEmpty && doors.isEmpty }
        /// Сервер старше приложения отвечает 404: плагинов для людей на нём нет
        static func load(_ api: APIClient) async throws -> Self {
            func old<T: Sendable>(_ work: () async throws -> [T]) async throws -> [T] {
                do { return try await work() } catch let e as APIError where e.isNotFound { return [] }
            }
            let mine: [MyPlugin] = try await old { try await api.get("/api/me/plugins") }
            let doors: [PluginDoor] = try await old { try await api.get("/api/plugins/pages") }
            return All(mine: mine, doors: doors.filter { $0.audience == "everyone" })
        }
    }

    var body: some View {
        Loadable(loader: all, retry: { Task { await load() } }) { all in
            let own = all.mine.filter { $0.own == true }, common = all.mine.filter { $0.own != true && $0.asks }, listeners = all.mine.filter { $0.watching != nil && $0.enabled != false }
            if all.isEmpty { MessageView(symbol: "puzzlepiece.extension", title: L("Плагинов пока нет"), text: may ? L("Поставьте из\u{00A0}каталога: работать они будут только у\u{00A0}вас.") : L("Их ставит администратор."), action: may ? (L("Открыть каталог"), { open(.pluginCatalog) }) : nil) } else {
                Form {
                    Group {
                        if !own.isEmpty || may {
                            Section(L("Мои")) {
                                ForEach(own, content: row)
                                if may { SettingsRow(L("Добавить из\u{00A0}каталога")) { open(.pluginCatalog) } }
                            }
                        }
                        if !common.isEmpty { Section(L("Плагины сервера")) { ForEach(common, content: row) } }
                        if !listeners.isEmpty { Section(L("Рассказывать о\u{00A0}просмотре")) { ForEach(listeners, content: listener) } }
                        if !all.doors.isEmpty { Section(L("Страницы")) { ForEach(all.doors) { d in SettingsRow(d.title) { open(.plugin(d.pluginId, title: d.title, path: "")) } } } }
                    }
                    .quietRows()
                }
                .quietForm(L("Плагины"))
            }
        }
        .background(Color.page)
        .alert(L("Рассказывать «\(asking?.name ?? "")»?"), isPresented: Binding { asking != nil } set: { if !$0 { asking = nil } }, presenting: asking) { p in
            Button(L("Разрешить")) { Task { await tell(p, true) } }
            Button(L("Отмена"), role: .cancel) {}
        } message: { _ in
            Text(L("Он узнает, что вы начали, досмотрели, оценили или добавили в\u{00A0}список. Имени, почты и\u{00A0}прежней истории не\u{00A0}получит."))
        }
        // Вернулись со страницы аккаунта: состояние там могло смениться
        .onAppear { Task { await load() } }
    }

    private var may: Bool { app.me?.ownPlugins == true }
    private func load() async { await all.load(app) { try await All.load($0) } }
    private func tell(_ p: MyPlugin, _ on: Bool) async {
        do {
            guard let next: MyPlugin = try await app.api?.send("PATCH", "/api/me/plugins/\(p.id)", JSONBody(["watching": .bool(on)])) else { return }
            all.mutate { $0.mine = $0.mine.map { $0.id == next.id ? next : $0 } }
        } catch { app.handle(error) }
    }

    private func row(_ p: MyPlugin) -> some View {
        Button { open(.account(p.id, name: p.name)) } label: {
            HStack(spacing: 12 * Metrics.scale) {
                PluginIcon(icon: p.icon)
                VStack(alignment: .leading, spacing: 2) {
                    Text(p.name)
                    Text(p.mood().text).font(.onest(13, relativeTo: .footnote)).opacity(0.6)
                }
                Spacer()
                if p.mood() == .login { Image(systemName: "exclamationmark.circle").foregroundStyle(.red).accessibilityHidden(true) }
                Image(systemName: "chevron.right").imageScale(.small).opacity(0.5).accessibilityHidden(true)
            }
            #if !os(tvOS)
            .foregroundStyle(Color.text1).contentShape(.rect)
            #endif
        }
        #if os(macOS)
        .buttonStyle(.plain)
        #elseif os(tvOS)
        .tint(.primary)
        #endif
        .accessibilityElement(children: .combine)
    }
    private func listener(_ p: MyPlugin) -> some View {
        Toggle(isOn: Binding { p.watching == true } set: { on in if on { asking = p } else { Task { await tell(p, false) } } }) {
            VStack(alignment: .leading, spacing: 2) {
                Text(p.name)
                Text(p.site.map { L("Отправляет на\u{00A0}\($0.replacing("*.", with: ""))") } ?? L("В\u{00A0}интернет не\u{00A0}ходит")).font(.onest(13, relativeTo: .footnote)).opacity(0.6)
            }
        }
        .tint(switchTint)
    }
}
#if os(tvOS)
/// На телевизоре цвет красит не переключатель, а всю строку
private let switchTint = Color.primary
#else
private let switchTint = Color.amber
#endif

extension MyPlugin.Mood {
    var text: String {
        switch self {
        case .none: L("Не\u{00A0}подключён")
        case .connected: L("Подключён")
        case .login: L("Нужно войти заново")
        case .soon: L("Вход скоро закончится")
        case .shared: L("Работает общий аккаунт")
        case .free: L("Работает")
        case .off: L("Выключен")
        }
    }
}

extension View {
    /// Строка во всю ширину: черта под ней иначе короче остальных
    func whole() -> some View { frame(maxWidth: .infinity, alignment: .leading).contentShape(.rect) }
    /// Действие-строка: на Mac кнопка в форме иначе растягивается серой плашкой и теряет красный
    func lineAction(red: Bool = false) -> some View {
        #if os(macOS)
            buttonStyle(.plain).foregroundStyle(red ? Color.red : Color.text1)
        #else
            self
        #endif
    }
}

/// Один плагин: вход на его сайт, личные поля, проверка и «Отключить».
struct MyPluginScreen: View {
    let id: String
    let name: String
    @Environment(AppModel.self) private var app
    @State private var loader = Loader<MyPlugin>()
    @State private var busy = false
    @State private var changing = false
    @State private var leaving = false
    @State private var checked: String?
    @State private var removing = false
    @State private var offer: PluginOffer?
    @Environment(\.dismiss) private var dismiss
    #if !os(tvOS)
    @State private var unsaved: String?
    @State private var form = PluginForm([])
    #endif

    var body: some View {
        Group {
            if let p = loader.value { content(p) } else if let e = loader.error {
                MessageView(symbol: "wifi.exclamationmark", title: L("Не загрузилось"), text: e, action: (L("Повторить"), { Task { await load() } }))
            } else { LoadingView() }
        }
        .background(Color.page)
        .confirmationDialog(L("Отключить «\(name)»?"), isPresented: $leaving, titleVisibility: .visible) {
            Button(L("Отключить"), role: .destructive) { act { put(try await $0.send("DELETE", "\(path)/account"), over: true); changing = false; checked = nil } }
            Button(L("Отмена"), role: .cancel) {}
        } message: { Text(L("Вход и\u{00A0}настройки плагина сотрутся. На\u{00A0}самом сайте аккаунт останется.")) }
        .confirmationDialog(L("Удалить «\(name)»?"), isPresented: $removing, titleVisibility: .visible) {
            Button(L("Удалить"), role: .destructive) { act { try await $0.call("DELETE", path); dismiss() } }
            Button(L("Отмена"), role: .cancel) {}
        } message: { Text(L("Вместе с\u{00A0}ним сотрётся всё, что вы в\u{00A0}него ввели.")) }
        .offers($offer) { take($0) }
        .task { await load() }
    }

    private func content(_ p: MyPlugin) -> some View {
        Form {
            Group {
                if p.own == true { power(p) }
                // Свой плагин, которому ничего от человека не нужно: рассказывать не о чем
                if p.enabled != false, p.asks { state(p) }
                if let ways = p.signIn?.shown, !ways.isEmpty, p.account.state != "connected" || changing {
                    SignIn(p: p, ways: ways) { next in changing = false; put(next); app.say(L("«\(p.name)»: аккаунт подключён")) }
                }
            #if !os(tvOS)
                if !form.shown.isEmpty { settings(p) }
            #else
                if !p.settings.isEmpty, p.signIn?.shown.isEmpty != false { Section { Text(L("Ввести данные можно на\u{00A0}телефоне или на\u{00A0}сайте: «Настройки → Плагины»")).foregroundStyle(Color.text3).focusable() } }
            #endif
                let mine = p.hasAgent || p.ownAgent, common = p.own == true && (p.commonAgent == true || p.viaAgent == true)
                if mine || common {
                    Section {
                        if common {
                            Toggle(isOn: Binding { p.viaAgent == true } set: { on in patch("viaAgent", on) }) {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(L("Через компьютер сервера"))
                                    Text(L("Если сайт не\u{00A0}пускает сам сервер")).font(.onest(13, relativeTo: .footnote)).opacity(0.6)
                                }
                            }
                            .tint(switchTint)
                        }
                        if mine {
                            Toggle(isOn: Binding { p.ownAgent } set: { on in patch("ownAgent", on) }) {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(L("Через мой компьютер"))
                                    Text(L("Сайт увидит ваш домашний адрес")).font(.onest(13, relativeTo: .footnote)).opacity(0.6)
                                }
                            }
                            .tint(switchTint)
                        }
                    }
                }
                if p.own == true { Section { Button(role: .destructive) { removing = true } label: { Text(L("Удалить плагин")).whole() }.lineAction(red: true).disabled(busy) } }
            }
            .quietRows()
        }
        .quietForm(p.name)
    }

    private var path: String { "/api/me/plugins/\(id)" }
    private func load() async {
        await loader.load(app) { [id] in
            guard let p = (try await $0.get("/api/me/plugins") as [MyPlugin]).first(where: { $0.id == id }) else { throw APIError.server(status: 404, code: "not_found", message: L("Этот плагин администратор убрал")) }
            return p
        }
        refill()
    }
    private func patch(_ key: String, _ on: Bool) { act { put(try await $0.send("PATCH", path, JSONBody([key: .bool(on)]))) } }
    private func power(_ p: MyPlugin) -> some View {
        Section {
            Toggle(isOn: Binding { p.enabled != false } set: { on in patch("enabled", on) }) { Text(L("Включён")) }.tint(switchTint)
            if let next = p.update {
                Button { act { api in
                    let o: PluginOffer = try await api.send("POST", "/api/me/plugins/inspect", JSONBody(["key": .string(p.key ?? "")]), timeout: APIClient.patient)
                    if o.asks { offer = o } else { try await install(api, o) }
                } } label: { Text(busy ? L("Обновляем…") : L("Обновить до\u{00A0}\(next)")).whole() }.lineAction().disabled(busy)
            }
        } header: {
            #if os(tvOS)
            Text(p.name)
            #endif
        }
    }
    private func take(_ o: PluginOffer) { act { try await install($0, o) } }
    private func install(_ api: APIClient, _ o: PluginOffer) async throws {
        put(try await api.send("POST", "/api/me/plugins", JSONBody(["token": .string(o.token)]), timeout: APIClient.patient))
        app.say(L("Обновлён"))
    }
    private func put(_ p: MyPlugin, over: Bool = false) { loader.mutate { $0 = p }; refill(over: over) }
    /// Введённое, но не сохранённое переключатель или проверка не стирают
    private func refill(over: Bool = false) {
        #if !os(tvOS)
        if let p = loader.value, over || form.changes.isEmpty { form = PluginForm(p.settings, saved: p.values) }
        #endif
    }
    private func act(_ work: @escaping (APIClient) async throws -> Void) {
        guard !busy, let api = app.api else { return }
        busy = true
        Task {
            defer { busy = false }
            do { try await work(api) } catch { app.handle(error) }
        }
    }

    private func state(_ p: MyPlugin) -> some View {
        Section {
            VStack(alignment: .leading, spacing: 4) {
                Text(p.account.login ?? p.mood().text)
                let more = p.account.error ?? p.account.endsAt.map { L("Действует до\u{00A0}\($0.formatted(.dateTime.day().month(.wide).locale(Lang.now.locale)))") } ?? (p.account.login != nil ? p.mood().text : p.mood() == .none ? L("Без вашего аккаунта плагин у\u{00A0}вас не\u{00A0}работает") : p.mood() == .shared ? L("Можно подключить свой") : nil)
                if let more { Text(more).font(.onest(13, relativeTo: .footnote)).foregroundStyle(p.account.state == "login" ? .red : Color.text3) }
            }
            .whole().accessibilityElement(children: .combine)
            if p.mood() != .none {
                Button {
                    act { api in
                        struct Answer: Decodable, Sendable { var ok: Bool; var error: String? }
                        let r: Answer = try await api.send("POST", "\(path)/test", timeout: APIClient.patient)
                        checked = r.ok ? nil : r.error ?? L("Не\u{00A0}получилось")
                        if r.ok { app.say(p.mood() == .free ? L("Работает") : L("Сайт пускает, всё работает")) }
                        await load()
                    }
                } label: { Text(busy ? L("Проверяем…") : L("Проверить")).whole() }
                .lineAction().disabled(busy)
                if let checked { Text(checked).foregroundStyle(.red).whole() }
            }
            if p.account.state != "none" {
                if p.account.state == "connected", !changing, p.signIn?.shown.isEmpty == false { Button { changing = true } label: { Text(L("Сменить")).whole() }.lineAction() }
                Button(role: .destructive) { leaving = true } label: { Text(L("Отключить")).whole() }.lineAction(red: true).disabled(busy)
            }
        } header: {
            #if os(tvOS)
            if p.own != true { Text(p.name) }
            #endif
        }
    }

    #if !os(tvOS)
    /// Сервер сразу пробует войти с новыми данными: отказ сайта остаётся рядом с полями
    private func save() {
        unsaved = nil
        act { api in
            do {
                put(try await api.send("PATCH", path, JSONBody(["values": .object(form.changes)]), timeout: APIClient.patient), over: true)
                app.say(L("Сохранено"))
            } catch let e as APIError where e != .unauthorized { unsaved = e.localizedDescription }
        }
    }
    private func settings(_ p: MyPlugin) -> some View {
        Section {
            ForEach(form.shown) { f in
                PluginField(field: f, value: Binding { form.values[f.key] ?? .text("") } set: { form.values[f.key] = $0 }, kept: p.hasSecrets.contains(f.key), boxed: true).listRowSeparator(.hidden)
                if form.values[f.key]?.shown.isEmpty == false, let e = form.issue(f, kept: p.hasSecrets) { Text(e).font(.onest(13, relativeTo: .footnote)).foregroundStyle(.red) }
            }
            // Без входа на сайт свой аккаунт и есть эти поля: что с ними делать, видно сразу
            let first = p.signIn == nil && p.account.state == "none" && p.mood() != .free
            if first || !form.changes.isEmpty {
                Button { save() } label: { Text(first ? L("Подключить") : L("Сохранить")).opacity(busy ? 0 : 1).overlay { if busy { ProgressView().controlSize(.small) } } }
                    .buttonStyle(PlayButtonStyle(wide: true)).frame(maxWidth: 520).listRowSeparator(.hidden)
                    .disabled(busy || form.changes.isEmpty || form.shown.contains { form.issue($0, kept: p.hasSecrets) != nil })
            }
            if let unsaved { Text(unsaved).foregroundStyle(.red).whole() }
        }
    }
    #endif
}

/// Вход на сайт плагина: пароль с кодом, cookie, ключ или страница самого сайта. На телевизоре — только код с экрана.
private struct SignIn: View {
    let p: MyPlugin
    let ways: [PluginLogin]
    let done: (MyPlugin) -> Void
    @Environment(AppModel.self) private var app
    @State private var kind: String
    @State private var login = ""
    @State private var secret = ""
    @State private var code = ""
    @State private var askCode: String?
    @State private var agent = ""
    @State private var taken: CookieTaken?
    @State private var problem: String?
    @State private var busy = false
    @State private var device: PluginOAuthStart?
    #if !os(tvOS)
    @State private var picking = false
    @State private var site = SiteLogin()
    #endif

    init(p: MyPlugin, ways: [PluginLogin], done: @escaping (MyPlugin) -> Void) {
        #if os(tvOS)
        let ways = ways.filter { $0.kind == "oauth" }
        #endif
        (self.p, self.ways, self.done) = (p, ways, done)
        _kind = State(initialValue: ways.first { $0.kind == p.account.way }?.kind ?? ways.first?.kind ?? "")
        _login = State(initialValue: p.account.login ?? "")
        _agent = State(initialValue: p.account.userAgent ?? "")
    }
    private var way: PluginLogin? { ways.first { $0.kind == kind } }
    private var path: String { "/api/me/plugins/\(p.id)" }

    var body: some View {
        Section {
            #if os(tvOS)
            if ways.isEmpty { Text(L("Войти можно на\u{00A0}телефоне или на\u{00A0}сайте: «Настройки → Плагины»")).foregroundStyle(Color.text3) }
            #else
            if ways.count > 1 {
                Wrap(spacing: 8, line: 0) {
                    ForEach(ways, id: \.kind) { w in
                        Button { (kind, problem, askCode, code, secret) = (w.kind, nil, nil, "", "") } label: { Text(Self.name(w.kind)).chip(on: w.kind == kind) }
                            .buttonStyle(PlainPress()).accessibilityAddTraits(w.kind == kind ? .isSelected : [])
                    }
                }
                .listRowSeparator(.hidden)
            }
            switch kind {
            case "password":
                field(way?.label ?? L("Имя на\u{00A0}сайте"), TextField(way?.label ?? L("Имя на\u{00A0}сайте"), text: $login)).plainInput()
                field(L("Пароль"), SecureField(L("Пароль"), text: $secret)).secretInput()
                if let askCode {
                    field(L("Одноразовый код"), TextField(L("Одноразовый код"), text: $code)).plainInput()
                    Text(askCode).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3).whole()
                }
            case "token": field(way?.label ?? L("Ключ"), SecureField(way?.label ?? L("Ключ"), text: $secret)).secretInput()
            case "cookie": cookies
            default: EmptyView()
            }
            #endif
            if let n = way?.note { Text(n).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3).whole() }
            if let device { waiting(device) }
            if let problem { Text(problem).foregroundStyle(.red).whole() }
            if kind == "oauth" {
                if p.noOauth == true { Text(L("Администратор ещё не\u{00A0}настроил вход через этот сайт.")).foregroundStyle(Color.text3) } else if device == nil { submit(L("Войти через \(way?.label ?? p.name)"), viaSite) }
            } else if way != nil { submit(askCode == nil ? L("Подключить") : L("Подтвердить"), enter).disabled(!ready) }
        }
    }

    private static func name(_ kind: String) -> String {
        switch kind { case "password": L("Пароль"); case "cookie": "Cookie"; case "token": L("Ключ"); default: L("Через сайт") }
    }
    private func submit(_ label: String, _ run: @escaping () async throws -> Void) -> some View {
        Button {
            guard !busy else { return }
            (busy, problem) = (true, nil)
            Task {
                defer { busy = false }
                do { try await run() } catch is CancellationError {} catch APIError.server(_, "plugin_code", let text) { (askCode, code) = (text, "") } catch APIError.unauthorized { app.handle(APIError.unauthorized) } catch { problem = error.localizedDescription }
            }
        } label: {
            // Крутящийся знак шире подписи её не делает: кнопка на месте
            Text(label).fontWeight(.semibold).opacity(busy ? 0 : 1).overlay { if busy { ProgressView().controlSize(.small) } }
        }
        .disabled(busy)
        #if !os(tvOS)
        .buttonStyle(PlayButtonStyle(wide: true)).frame(maxWidth: 520).listRowSeparator(.hidden)
        #endif
    }
    private var ready: Bool {
        switch kind {
        case "password": !login.isEmpty && !secret.isEmpty && (askCode == nil || !code.isEmpty)
        case "token": !secret.isEmpty
        default: taken != nil
        }
    }
    private func enter() async throws {
        var b: [String: JSONBody.Value] = ["way": .string(kind), "userAgent": .string(agent.trimmingCharacters(in: .whitespacesAndNewlines))]
        switch kind {
        case "password":
            b.merge(["login": .string(login), "password": .string(secret)]) { $1 }
            if askCode != nil { b["code"] = .string(code.trimmingCharacters(in: .whitespaces)) }
        case "token": b["token"] = .string(secret.trimmingCharacters(in: .whitespacesAndNewlines))
        default:
            guard let taken else { return }
            b["cookies"] = .string(taken.line)
            if let h = taken.host { b["site"] = .string(h) }
            if let u = taken.until { b["endsAt"] = .string(u.formatted(.iso8601)) }
        }
        guard let next: MyPlugin = try await app.api?.send("PUT", "\(path)/account", JSONBody(b), timeout: APIClient.patient) else { return }
        done(next)
    }

    // MARK: Через сайт

    private struct Finished: Decodable, Sendable { var done: Bool }
    private func viaSite() async throws {
        guard let api = app.api else { return }
        #if os(tvOS)
        let start: PluginOAuthStart = try await api.send("POST", "\(path)/oauth", JSONBody(["device": .bool(true)]), timeout: APIClient.patient)
        #else
        let start: PluginOAuthStart = try await api.send("POST", "\(path)/oauth", JSONBody(["app": .bool(true)]), timeout: APIClient.patient)
        #endif
        if start.userCode != nil {
            device = start
            defer { device = nil }
            while try await !finish(api, start.state) { try await Task.sleep(for: .milliseconds(max(1000, start.intervalMs ?? 5000))) }
        } else {
            #if os(tvOS)
            throw APIError.server(status: 409, code: "", message: L("Этот сайт не\u{00A0}умеет входить по\u{00A0}коду. Войдите на\u{00A0}телефоне или на\u{00A0}сайте"))
            #else
            guard let url = PluginActions.safe(start.url, app), let back = try await site.open(url) else { return }
            _ = try await finish(api, back)
            #endif
        }
        let all: [MyPlugin] = try await api.get("/api/me/plugins")
        if let next = all.first(where: { $0.id == p.id }) { done(next) }
    }
    private func finish(_ api: APIClient, _ state: String) async throws -> Bool {
        (try await api.send("POST", "\(path)/oauth/finish", JSONBody(["state": .string(state)]), timeout: APIClient.patient) as Finished).done
    }
    private func waiting(_ d: PluginOAuthStart) -> some View {
        let url = PluginActions.safe(d.urlComplete ?? d.url, app)
        return HStack(alignment: .top, spacing: 24 * Metrics.scale) {
            VStack(alignment: .leading, spacing: 10) {
                Text(L("Откройте сайт и\u{00A0}введите там этот код")).foregroundStyle(Color.text2)
                Text(d.userCode ?? "").font(.onest(28, .semibold)).tracking(3).monospacedDigit().foregroundStyle(Color.text1)
                Text(URL(string: d.url).map { "\($0.host() ?? "")\($0.path())" } ?? "").foregroundStyle(Color.text3)
                HStack(spacing: 8) { ProgressView().controlSize(.small); Text(L("Ждём, пока вы подтвердите вход…")).foregroundStyle(Color.text3) }
                #if !os(tvOS)
                if let url { Link(L("Открыть \(way?.label ?? p.name)"), destination: url) }
                #endif
            }
            #if os(tvOS)
            Spacer()
            if let q = url.flatMap({ QR.image($0.absoluteString) }) { Image(decorative: q, scale: 1).interpolation(.none).resizable().frame(width: 220, height: 220).clipShape(.rect(cornerRadius: 12)) }
            #endif
        }
        .padding(.vertical, 8)
        #if os(tvOS)
        .focusable()
        #endif
    }

    // MARK: Cookie

    #if !os(tvOS)
    private func field(_ label: String, _ input: some View) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
            input.textFieldStyle(.plain).labelsHidden().inputBox()
        }
        .listRowSeparator(.hidden)
    }
    @ViewBuilder private var cookies: some View {
        if let t = taken {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(t.host.map { L("Взяли \(t.names.count) для\u{00A0}\($0)") } ?? L("Взяли \(t.names.count)"))
                    if let u = t.until { Text(L("Действуют до\u{00A0}\(u.formatted(.dateTime.day().month(.wide).year().locale(Lang.now.locale)))")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3) }
                }
                Spacer()
                Button(L("Убрать")) { taken = nil }.buttonStyle(.borderless)
            }
        }
        HStack {
            Button(L("Выбрать файл…"), systemImage: "doc") { picking = true }.buttonStyle(PlainPress()).foregroundStyle(Color.text1)
            Spacer()
            PasteButton(payloadType: String.self) { list in Task { @MainActor in read(list.joined(separator: "\n")) } }.tint(.fill3).labelStyle(.titleOnly)
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.text, .json, .commaSeparatedText, .tabSeparatedText]) { r in
            guard case .success(let url) = r else { return }
            let opened = url.startAccessingSecurityScopedResource()
            defer { if opened { url.stopAccessingSecurityScopedResource() } }
            let size = (try? url.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0
            guard size <= 5 << 20, let data = try? Data(contentsOf: url) else { problem = L("Файл не\u{00A0}прочитался. Выгрузка cookie не\u{00A0}бывает больше 5\u{00A0}МБ"); return }
            read(String(decoding: data, as: UTF8.self))
        }
        Text(L("cookies.txt, JSON, таблица. Лишнее не\u{00A0}уйдёт.")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3).whole()
        field("User-Agent", TextField("User-Agent", text: $agent, prompt: Text(L("Тот же браузер, откуда cookie")).foregroundStyle(Color.text4))).plainInput()
    }
    private func read(_ text: String) {
        problem = nil
        let hosts = way?.hosts.flatMap { $0.isEmpty ? nil : $0 } ?? p.hosts
        do { taken = try Cookies.take(Cookies.read(text), hosts: hosts) } catch {
            taken = nil
            problem = switch error {
            case .none: L("Здесь нет cookie. Нужна выгрузка из\u{00A0}браузера или строка «имя=значение»")
            case .alien: L("Здесь cookie других сайтов, а\u{00A0}нужны для\u{00A0}\(hosts.first?.replacing("*.", with: "") ?? "")")
            case .stale: L("Срок этих cookie вышел. Войдите на\u{00A0}сайт в\u{00A0}браузере и\u{00A0}выгрузите их заново")
            }
        }
    }
    #endif
}

extension View {
    /// Видно, куда нажимать, и у пустого поля без подсказки
    @ViewBuilder func inputBox(_ on: Bool = true) -> some View {
        if on { padding(.horizontal, 14).padding(.vertical, 12).frame(maxWidth: 520, minHeight: 48).background(Color.fill1, in: .rect(cornerRadius: 10)) } else { self }
    }
}
#if !os(tvOS)
extension View {
    /// Имена, коды и User-Agent исправлять за человека не надо
    func plainInput() -> some View {
        autocorrectionDisabled()
        #if os(iOS) || os(visionOS)
            .textInputAutocapitalization(.never)
        #endif
    }
    /// Пароли и ключи набирают латиницей, какая бы раскладка ни стояла
    func secretInput() -> some View {
        plainInput()
        #if os(iOS) || os(visionOS)
            .keyboardType(.asciiCapable)
        #endif
    }
}

/// Страница чужого сайта в системном окне: в приложение возвращается только одноразовый `state`, ни кода, ни токена в нём нет.
@MainActor
final class SiteLogin: NSObject, ASWebAuthenticationPresentationContextProviding {
    private var session: ASWebAuthenticationSession?
    /// nil — человек закрыл окно
    func open(_ url: URL) async throws -> String? {
        defer { session = nil }
        return try await withCheckedThrowingContinuation { next in
            let s = ASWebAuthenticationSession(url: url, callback: .customScheme("dalycinema")) { @Sendable back, error in
                if let back { next.resume(returning: URLComponents(url: back, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "oauth" }?.value) } else if (error as? ASWebAuthenticationSessionError)?.code == .canceledLogin { next.resume(returning: nil) } else { next.resume(throwing: error ?? APIError.badResponse) }
            }
            s.presentationContextProvider = self
            session = s
            s.start()
        }
    }
    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        #if os(macOS)
        NSApp.keyWindow ?? ASPresentationAnchor()
        #else
        UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first ?? ASPresentationAnchor()
        #endif
    }
}
#endif

// MARK: Каталог

private extension View {
    /// Короткий вопрос перед установкой: куда плагин ходит и что видит
    func offers(_ offer: Binding<PluginOffer?>, take: @escaping (PluginOffer) -> Void) -> some View {
        alert(offer.wrappedValue.map { $0.replaces == nil ? L("Поставить «\($0.name)»?") : L("Обновить «\($0.name)»?") } ?? "", isPresented: Binding { offer.wrappedValue != nil } set: { if !$0 { offer.wrappedValue = nil } }, presenting: offer.wrappedValue) { o in
            Button(o.replaces == nil ? L("Поставить") : L("Обновить")) { take(o) }
            Button(L("Отмена"), role: .cancel) {}
        } message: { Text($0.rights) }
    }
}

/// Плагины, которые человек может поставить себе. Список ведёт сервер: файлов и адресов здесь не бывает.
struct PluginCatalogScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var loader = Loader<MyCatalog>()
    /// Какой сейчас готовим или ставим
    @State private var busy: String?
    /// Про какой спросили: крутится та же строка
    @State private var chosen = ""
    @State private var offer: PluginOffer?

    var body: some View {
        Loadable(loader: loader, retry: { Task { await load() } }) { c in
            if c.plugins.isEmpty { MessageView(symbol: "puzzlepiece.extension", title: c.allowed ? L("В\u{00A0}каталоге пока пусто") : L("Каталог закрыт"), text: c.allowed ? nil : L("Свои плагины разрешает администратор.")) } else {
                Form {
                    Group {
                        #if os(tvOS)
                        Section(L("Каталог")) { ForEach(c.plugins, content: row) }
                        #else
                        ForEach(c.plugins, content: row)
                        #endif
                    }
                    .quietRows()
                }
                .quietForm(L("Каталог"))
            }
        }
        .background(Color.page)
        .offers($offer) { o in run(chosen) { try await install($0, o) } }
        .onAppear { Task { await load() } }
    }

    private func load() async { await loader.load(app) { try await $0.get("/api/me/plugins/catalog", timeout: APIClient.patient) } }

    private func row(_ p: MyCatalog.Item) -> some View {
        Button { tap(p) } label: {
            HStack(alignment: .top, spacing: 12 * Metrics.scale) {
                PluginIcon(icon: p.icon, size: 40)
                VStack(alignment: .leading, spacing: 3 * Metrics.scale) {
                    Text(p.name)
                    Text(p.description).font(.onest(13, relativeTo: .footnote)).opacity(0.7).multilineTextAlignment(.leading).lineLimit(3)
                    if !p.can.isEmpty { Text(p.can).font(.onest(13, relativeTo: .footnote)).opacity(0.5) }
                }
                Spacer(minLength: 12)
                Group {
                    if busy == p.key { ProgressView().controlSize(.small) } else { Text(state(p)).font(.onest(14, relativeTo: .subheadline)).opacity(p.installed == nil && p.common != true || p.newer ? 1 : 0.6) }
                }
                .padding(.top, 1)
            }
            #if os(tvOS)
            .padding(.vertical, 12)
            #else
            .foregroundStyle(Color.text1).contentShape(.rect)
            #endif
        }
        #if os(macOS)
        .buttonStyle(.plain)
        #elseif os(tvOS)
        .tint(.primary)
        #endif
        .accessibilityElement(children: .combine)
    }
    private func state(_ p: MyCatalog.Item) -> String {
        if p.newer { return L("Обновить") }
        return p.installed != nil ? L("Стоит") : p.common == true ? L("Стоит для\u{00A0}всех") : L("Поставить")
    }
    private func tap(_ p: MyCatalog.Item) {
        guard busy == nil else { return }
        chosen = p.key
        run(p.key) { api in
            if p.installed != nil, !p.newer { return try await show(api, p.key) }
            offer = try await api.send("POST", "/api/me/plugins/inspect", JSONBody(["key": .string(p.key)]), timeout: APIClient.patient)
        }
    }
    /// Уже стоит — открываем его страницу
    private func show(_ api: APIClient, _ key: String) async throws {
        let all: [MyPlugin] = try await api.get("/api/me/plugins")
        if let p = all.first(where: { $0.key == key && $0.own == true }) { open(.account(p.id, name: p.name)) }
    }
    private func install(_ api: APIClient, _ o: PluginOffer) async throws {
        let p: MyPlugin = try await api.send("POST", "/api/me/plugins", JSONBody(["token": .string(o.token)]), timeout: APIClient.patient)
        await load()
        open(.account(p.id, name: p.name))
    }
    private func run(_ key: String, _ work: @escaping (APIClient) async throws -> Void) {
        guard let api = app.api else { return }
        busy = key
        Task {
            defer { busy = nil }
            do { try await work(api) } catch { app.handle(error) }
        }
    }
}
