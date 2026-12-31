import SwiftUI

/// Настройки → «Мои компьютеры»: через них плагины ходят от имени человека. Включается на компьютере, здесь — что с ними.
struct ComputersScreen: View {
    @Environment(AppModel.self) private var app
    @State private var state = Loader<OwnAgents>()
    @State private var hub: MyHub?

    var body: some View {
        Form {
            #if os(macOS)
            if app.homeAgent.rules {
                HomeSwitch(agent: app.homeAgent)
                if app.homeAgent.enabled { AgentLogin(agent: app.ownAgent) }
            } else {
                AgentSwitch(agent: app.ownAgent)
                if app.ownAgent.enabled { AgentLogin(agent: app.ownAgent) }
            }
            #endif
            if let hub, hub.rules { home(hub).quietRows() } else if let s = state.value {
                Group {
                Section {
                    ForEach(s.computers) { c in
                        row(c.name, c.main && s.computers.count > 1 ? L("Основной, \(status(c).lowercased())") : status(c), online: c.online)
                    }
                    if s.computers.isEmpty { Text(L("Пока ни одного")).foregroundStyle(Color.text3) }
                } header: { if named { Text(L("Мои компьютеры")) } } footer: { Text(hint).font(.onest(13, relativeTo: .footnote)) }
                Section {
                    if !s.computers.isEmpty || only { onlyMine }
                    if let shared = s.shared { row(L("Общий компьютер сервера"), shared.online ? L("На\u{00A0}связи. Работает за\u{00A0}тех, у\u{00A0}кого нет своего") : L("Не на\u{00A0}связи"), online: shared.online) }
                }
                }
                .quietRows()
            } else if let e = state.error { Text(e).foregroundStyle(Color.text3) } else { ProgressView() }
        }
        .quietForm(title)
        .task { while !Task.isCancelled { await load(); try? await Task.sleep(for: .seconds(10)) } }
        #if os(macOS)
        .onChange(of: app.ownAgent.status) { Task { await load() } }
        .onChange(of: app.homeAgent.status) { Task { await load() } }
        #endif
    }

    /// Компьютеры человека и сервера ведёт DalyHub: здесь видно, на связи ли они, остальное — у него
    @ViewBuilder private func home(_ hub: MyHub) -> some View {
        Section {
            if let c = hub.agent?.own { row(c.name, c.online ? L("На\u{00A0}связи") : L("Не на\u{00A0}связи"), online: c.online) } else { Text(L("Пока ни одного")).foregroundStyle(Color.text3) }
            #if !os(tvOS)
            if let url = hub.url.flatMap(URL.init(string:)) { Link(L("Все компьютеры\u{00A0}— в\u{00A0}DalyHub"), destination: url.appending(path: "apps")).foregroundStyle(Color.text2) }
            #endif
        } header: { if named { Text(L("Мой компьютер")) } }
        Section {
            if hub.agent?.own != nil || only { onlyMine }
            if let c = hub.agent?.shared { row(L("Общий компьютер сервера"), c.online ? L("На\u{00A0}связи. Работает за\u{00A0}тех, у\u{00A0}кого нет своего") : L("Не на\u{00A0}связи"), online: c.online) }
        }
    }
    private var onlyMine: some View {
        Toggle(isOn: Binding { only } set: { v in Task { await app.updateSettings(JSONBody(["onlyOwnAgent": .bool(v)])) } }) {
            VStack(alignment: .leading, spacing: 2) {
                Text(L("Только через мой компьютер"))
                Text(L("Не на\u{00A0}связи — плагины подождут")).font(.onest(13, relativeTo: .footnote)).opacity(0.6)
            }
        }
        .tint(.amber)
    }

    private var only: Bool { app.me?.settings.onlyOwnAgent == true }
    #if os(macOS)
    private var title: String { app.homeAgent.rules ? HomeText.title : L("Мой компьютер") }
    private var named: Bool { true }
    private var hint: String { L("Другие компьютеры подключают на\u{00A0}сайте") }
    #else
    private var title: String { L("Мои компьютеры") }
    /// На телефоне то же самое уже написано в заголовке экрана, а на телевизоре его нет
    #if os(tvOS)
    private var named: Bool { true }
    #else
    private var named: Bool { false }
    #endif
    private var hint: String { L("Подключают в\u{00A0}приложении для Mac или на\u{00A0}сайте") }
    #endif

    private func load() async {
        // Сервер постарше о Хабе не знает
        if let h: MyHub = try? await app.api?.get("/api/me/hub") { hub = h }
        if hub?.rules != true { await state.load(app) { try await $0.get("/api/me/agents") } }
    }
    private func status(_ c: OwnAgents.Computer) -> String {
        if c.online { return L("На\u{00A0}связи") }
        guard let seen = c.lastSeenAt else { return L("Ещё не\u{00A0}подключался") }
        return L("Был на\u{00A0}связи \(seen.formatted(.relative(presentation: .named).locale(Lang.now.locale)))")
    }
    private func row(_ name: String, _ note: String, online: Bool) -> some View {
        HStack(spacing: 12) {
            Image(systemName: online ? "laptopcomputer" : "laptopcomputer.slash").imageScale(.small).opacity(online ? 1 : 0.5).frame(width: 24).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(name)
                Text(note).font(.onest(13, relativeTo: .footnote)).opacity(0.6)
            }
            Spacer(minLength: 0)
        }
        #if os(tvOS)
        .focusable()
        #endif
        .accessibilityElement(children: .combine)
    }
}
