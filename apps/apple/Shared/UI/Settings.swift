import SwiftUI

enum SettingsPart: String, Hashable, Sendable {
    case watching = "Просмотр", sound = "Озвучка и субтитры", devices = "Устройства", account = "Аккаунт"
}

/// Короткий список разделов: внутри раздела — только его строки.
struct SettingsScreen: View {
    /// Шире строка не читается: название и значение теряют друг друга
    static let column = 640 * Metrics.scale
    @Environment(AppModel.self) private var app
    @State private var plugins = false
    @Environment(\.open) private var open

    var body: some View {
        ScrollView {
            if let me = app.me {
                VStack(alignment: .leading, spacing: 28 * Metrics.scale) {
                    #if os(tvOS)
                    Text(L("Настройки")).font(.onest(28, .bold)).foregroundStyle(Color.text1)
                    #endif
                    #if SELF_UPDATE
                    if let new = app.updates.offer { UpdateRow(version: new.version, step: app.updates.step) { app.updates.run(app) } }
                    #endif
                    Button { open(.part(.account)) } label: {
                        HStack(spacing: 14 * Metrics.scale) {
                            Avatar(name: me.name, url: me.avatarUrl, size: 48)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(me.name).font(.onest(17, .semibold))
                                Text(app.serverHost).font(.onest(13, relativeTo: .footnote)).opacity(0.6)
                            }
                            Spacer(minLength: 0)
                            Image(systemName: "chevron.right").imageScale(.small).opacity(0.4).accessibilityHidden(true)
                        }
                        .frame(minHeight: 64 * Metrics.scale).contentShape(.rect)
                    }
                    .buttonStyle(SettingsPress()).accessibilityLabel(L("Аккаунт: \(me.name)"))
                    group {
                        part(.watching, "play.circle")
                        part(.sound, "captions.bubble")
                        #if os(tvOS)
                        row(L("Уведомления"), "bell", note: app.inbox.unread > 0 ? String(app.inbox.unread) : nil) { open(.notices) }
                        #else
                        if let p = app.push.state, p.apple { row(L("Уведомления"), "bell", note: app.push.mine == nil ? L("Выключены") : nil) { open(.push) } }
                        #endif
                        #if !os(tvOS)
                        if me.offline == true || !app.downloads.items.isEmpty {
                            row(L("Загрузки"), "arrow.down.to.line", note: app.downloads.usedBytes > 0 ? Format.size(app.downloads.usedBytes) : nil) { open(.downloads) }
                        }
                        #endif
                        part(.devices, "laptopcomputer.and.iphone")
                    }
                    group {
                        row(L("Друзья"), "person.2") { open(.friends) }
                        if me.usesRequests { row(L("Заявки"), "hand.raised", note: app.inbox.pending > 0 ? String(app.inbox.pending) : nil) { open(.requests) } }
                        #if !os(tvOS)
                        if let own = app.shelves.list { row(L("Мои полки"), "bookmark", note: own.isEmpty ? nil : String(own.count)) { open(.shelves) } }
                        #endif
                        if plugins || me.ownPlugins == true { row(L("Плагины"), "puzzlepiece.extension") { open(.plugins) } }
                    }
                }
                .frame(maxWidth: Self.column, alignment: .leading)
                .padding(.horizontal, Metrics.pad).padding(.vertical, 16 * Metrics.scale).frame(maxWidth: .infinity)
            }
        }
        .background(Color.page)
        #if !os(tvOS)
        .navigationTitle(L("Настройки"))
        #if os(iOS) || os(visionOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .task { await app.push.load(app) }
        #endif
        .task(id: app.revision) { await app.shelves.refresh(app) }
        // Сервер старше или плагинов для человека нет — строки просто нет
        .task { if let api = app.api, let all = try? await MyPluginsScreen.All.load(api) { plugins = !all.isEmpty } }
    }

    private func group(@ViewBuilder _ rows: () -> some View) -> some View { VStack(spacing: 0) { rows() } }
    private func part(_ p: SettingsPart, _ symbol: String) -> some View { row(p.rawValue.local, symbol) { open(.part(p)) } }
    private func row(_ name: String, _ symbol: String, note: String? = nil, _ run: @escaping () -> Void) -> some View {
        Button(action: run) {
            HStack(spacing: 16 * Metrics.scale) {
                Image(systemName: symbol).font(.system(size: 17 * Metrics.scale)).opacity(0.6).frame(width: 26 * Metrics.scale).accessibilityHidden(true)
                Text(name).font(.onest(16))
                Spacer(minLength: 8)
                if let note { Text(note).font(.onest(14, relativeTo: .subheadline)).monospacedDigit().opacity(0.6) }
                Image(systemName: "chevron.right").imageScale(.small).opacity(0.4).accessibilityHidden(true)
            }
            .frame(minHeight: 54 * Metrics.scale).contentShape(.rect)
        }
        .buttonStyle(SettingsPress())
        #if !os(tvOS)
        .overlay(alignment: .bottom) { Rectangle().fill(Color.hair).frame(height: 1).padding(.leading, 42) }
        #endif
        .accessibilityElement(children: .combine)
    }
}

/// Строка настроек: на телевизоре выделяется в фокусе, на остальных гаснет при нажатии.
private struct SettingsPress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration) }
    private struct Face: View {
        let configuration: Configuration
        @Environment(\.isFocused) private var focused
        var body: some View {
            #if os(tvOS)
            configuration.label.foregroundStyle(focused ? Color.black : .text1).padding(.horizontal, 28)
                .background(focused ? Color.text1 : .clear, in: .rect(cornerRadius: 18))
            #else
            configuration.label.foregroundStyle(Color.text1).opacity(configuration.isPressed ? 0.6 : 1)
            #endif
        }
    }
}

/// Строка внутри раздела: ведёт дальше.
struct SettingsRow: View {
    let name: String
    let note: String?
    let run: () -> Void
    init(_ name: String, note: String? = nil, _ run: @escaping () -> Void) { (self.name, self.note, self.run) = (name, note, run) }
    var body: some View {
        Button(action: run) {
            HStack {
                Text(name)
                Spacer()
                if let note { Text(note).monospacedDigit().opacity(0.6) }
                Image(systemName: "chevron.right").imageScale(.small).opacity(0.4).accessibilityHidden(true)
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
}

#if os(iOS) || os(visionOS)
/// Та же колонка, что у списка настроек: на iPad строки не тянутся от боковой панели до края экрана.
private struct QuietColumn: ViewModifier {
    private struct Room: Equatable { var width: CGFloat = 0; var leading: CGFloat = 0; var trailing: CGFloat = 0 }
    @State private var room = Room()
    func body(content: Content) -> some View {
        // Боковая панель лежит поверх экрана: ширина — уже без неё, а поля отсчитываются из-под неё. У строк есть свои шесть точек с каждой стороны
        let side = max(Metrics.pad, (room.width - SettingsScreen.column) / 2) - 6
        content.contentMargins(.leading, room.leading + side, for: .scrollContent).contentMargins(.trailing, room.trailing + side, for: .scrollContent)
            .onGeometryChange(for: Room.self) { Room(width: $0.size.width, leading: $0.safeAreaInsets.leading, trailing: $0.safeAreaInsets.trailing) } action: { room = $0 }
    }
}
#endif

extension View {
    /// Строки на чёрном, без плашек.
    func quietForm(_ title: String) -> some View {
        #if os(tvOS)
        // Во всю ширину экрана подпись и значение терялись друг от друга
        font(.onest(15)).frame(maxWidth: 1100).frame(maxWidth: .infinity).background(Color.page)
        #else
        formStyle(.grouped).font(.onest(16)).tint(.text2).scrollContentBackground(.hidden).background(Color.page).navigationTitle(title)
        #if os(iOS) || os(visionOS)
            .navigationBarTitleDisplayMode(.inline).modifier(QuietColumn())
        #endif
        #endif
    }
    func quietRows() -> some View {
        #if os(tvOS)
        self
        #elseif os(iOS) || os(visionOS)
        listRowBackground(Color.clear).listRowSeparatorTint(Color.hair).listRowInsets(EdgeInsets(top: 10, leading: 6, bottom: 10, trailing: 6))
            .alignmentGuide(.listRowSeparatorTrailing) { $0.width }
        #else
        listRowBackground(Color.clear).listRowSeparatorTint(Color.hair)
        #endif
    }
}

struct SettingsPartScreen: View {
    let part: SettingsPart
    @Environment(AppModel.self) private var app
    @State private var devices = Loader<[Device]>()
    @State private var confirmExit = false
    @State private var confirmDelete = false
    @State private var deleting = false
    /// За какие годы есть «Итоги года»
    @State private var years: [Int] = []
    @State private var choosingYear = false
    #if !os(tvOS)
    @State private var lists = false
    #endif
    @Environment(\.open) private var open

    private static var langs: [(String, String)] { [("orig", L("Язык оригинала")), ("ru", L("Русский")), ("uk", L("Украинский")), ("en", L("Английский")), ("de", L("Немецкий")), ("ja", L("Японский"))] }

    var body: some View {
        Form {
            if let me = app.me {
                Group {
                    switch part {
                    case .watching: watching(me.settings)
                    case .sound: sound(me.settings)
                    case .devices: machines(me)
                    case .account: account(me)
                    }
                }
                .quietRows()
            }
        }
        .quietForm(part.rawValue.local)
        .task { if part == .account, let api = app.api, let all: [Int] = try? await api.get("/api/recap/years") { years = all } }
        #if !os(tvOS)
        .task { if part == .account, let api = app.api, let _: ListExport = try? await api.get("/api/lists/export") { lists = true } }
        #endif
        .confirmationDialog(L("Выйти на этом устройстве?"), isPresented: $confirmExit, titleVisibility: .visible) {
            Button(L("Выйти"), role: .destructive) { Task { await app.signOut() } }
            Button(L("Сменить сервер")) { Task { await app.changeServer() } }
            Button(L("Остаться"), role: .cancel) {}
        } message: {
            #if !os(tvOS)
            if !app.downloads.items.isEmpty { Text(L("Скачанное на\u{00A0}это устройство удалится.")) }
            #endif
        }
        .task { if part == .devices { await devices.load(app) { try await $0.get("/api/me/devices") } } }
    }

    @ViewBuilder private func watching(_ s: UserSettings) -> some View {
        Section {
            Toggle(L("Следующая серия сама"), isOn: bind(s.autoplayNext) { ["autoplayNext": .bool($0)] }).tint(.amber)
            Toggle(isOn: bind(s.noSpoilers ?? false) { ["noSpoilers": .bool($0)] }) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(L("Без спойлеров"))
                    Text(L("Прячем кадр и\u{00A0}описание серий, до которых вы ещё не дошли")).font(.onest(13, relativeTo: .footnote)).opacity(0.6)
                }
            }
            .tint(.amber)
            Picker(L("Качество"), selection: bind(s.quality) { ["quality": .string($0.rawValue)] }) {
                ForEach(Quality.allCases, id: \.self) { Text(Format.quality($0)).tag($0) }
            }
        }
        Section {
            skip(L("Пересказ"), "recap", s.skip.recap)
            skip(L("Опенинг"), "opening", s.skip.opening)
            skip(L("Эндинг"), "ending", s.skip.ending)
            skip(L("Титры фильма"), "credits", s.skip.credits)
        } header: { Text(L("Пропуск")) }
    }
    @ViewBuilder private func sound(_ s: UserSettings) -> some View {
        Section {
            Picker(L("Язык озвучки"), selection: bind(s.audioLangs.first ?? "ru") { v in
                ["audioLangs": .strings([v] + s.audioLangs.filter { $0 != v })]
            }) { ForEach(Self.langs, id: \.0) { Text($0.1).tag($0.0) } }
            SettingsRow(L("Любимая озвучка"), note: s.audioStudios.isEmpty ? nil : String(s.audioStudios.count)) { open(.studios) }
            Picker(L("Субтитры"), selection: bind(s.subtitleMode) { ["subtitleMode": .string($0.rawValue)] }) {
                Text(L("Выключены")).tag(SubtitleMode.off)
                Text(L("Только надписи и песни")).tag(SubtitleMode.forced)
                Text(L("Когда нет нужной озвучки")).tag(SubtitleMode.auto)
                Text(L("Всегда")).tag(SubtitleMode.always)
            }
            Picker(L("Язык субтитров"), selection: bind(s.subtitleLang ?? "ru") { ["subtitleLang": .string($0)] }) {
                ForEach(Self.langs.dropFirst(), id: \.0) { Text($0.1).tag($0.0) }
            }
        }
    }
    @ViewBuilder private func machines(_ me: Me) -> some View {
        #if os(macOS)
        if app.homeAgent.rules {
            Section { SettingsRow(HomeText.title, note: app.homeAgent.enabled ? AgentText.status(app.homeAgent.status) : nil) { open(.computers) } }
        } else if me.canOwnAgent || app.ownAgent.enabled || me.canShareAgent {
            Section {
                if me.canOwnAgent || app.ownAgent.enabled { SettingsRow(AgentText.title(.own), note: app.ownAgent.enabled ? AgentText.status(app.ownAgent.status) : nil) { open(.computers) } }
                if me.canShareAgent { SettingsRow(AgentText.title(.shared), note: app.agent.enabled ? AgentText.status(app.agent.status) : nil) { open(.agent) } }
            }
        }
        #else
        if me.canOwnAgent { Section { SettingsRow(L("Мои компьютеры")) { open(.computers) } } }
        #endif
        Section(L("Где вы вошли")) {
            if let list = devices.value {
                ForEach(list) { d in
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(d.name).foregroundStyle(Color.text1)
                            Text(d.current ? L("Это устройство") : L("Было на связи \(d.lastSeenAt.formatted(.relative(presentation: .named).locale(Lang.now.locale)))"))
                                .font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                        }
                        Spacer()
                        if !d.current {
                            Button(L("Отключить")) { Task { await revoke(d) } }.foregroundStyle(Color.text2)
                            #if !os(tvOS)
                                .buttonStyle(.borderless)
                            #endif
                        }
                    }
                }
            } else if let e = devices.error { Text(e).foregroundStyle(Color.text3) } else { ProgressView() }
        }
    }
    @ViewBuilder private func account(_ me: Me) -> some View {
        Section {
            LabeledContent(L("Имя"), value: me.name)
            if let e = me.email { LabeledContent(L("Почта"), value: e) }
            LabeledContent(L("Сервер"), value: app.serverHost)
            Picker(L("Язык приложения"), selection: Binding { Lang.chosen ?? "" } set: { app.speak($0.isEmpty ? nil : $0) }) {
                Text(L("Автоматически")).tag("")
                ForEach(Lang.all, id: \.code) { Text($0.name).tag($0.code) }
            }
        }
        Section {
            if let first = years.first {
                SettingsRow(L("Итоги года"), note: years.count == 1 ? String(first) : nil) { if years.count == 1 { app.recapping = RecapAsk(year: first) } else { choosingYear = true } }
                    .confirmationDialog(L("Итоги года"), isPresented: $choosingYear, titleVisibility: .visible) {
                        ForEach(years, id: \.self) { y in Button(String(y)) { app.recapping = RecapAsk(year: y) } }
                        Button(L("Отмена"), role: .cancel) {}
                    }
            }
            #if !os(tvOS)
            // Прежний сервер переносить списки не умеет — строки просто нет
            if lists { SettingsRow(L("Импорт и\u{00A0}экспорт")) { open(.lists) } }
            #endif
            if me.safety == true { SettingsRow(L("Заблокированные")) { open(.blocked) } }
            if me.problems != nil { SettingsRow(L("Сообщить о\u{00A0}проблеме")) { open(.problem) } }
            if me.problems == "developers" {
                Toggle(isOn: bind(me.settings.shareProblems ?? true) { ["shareProblems": .bool($0)] }) {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(L("Отправлять сообщения разработчикам"))
                        Text(me.errors == true ? L("Без имён, адресов и\u{00A0}названий. Сюда входят и\u{00A0}ошибки приложения. Выключите, и\u{00A0}разработчики ничего не\u{00A0}получат.") : L("Выключите, и\u{00A0}сообщения о\u{00A0}проблемах увидит только администратор сервера.")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                    }
                }
                .tint(.amber)
            }
            PolicyButton(url: policy(me))
            #if os(macOS)
                .buttonStyle(.plain)
            #elseif os(iOS) || os(visionOS)
                .tint(.text1)
            #else
                .tint(.primary)
            #endif
        }
        Section {
            Button(role: .destructive) { confirmExit = true } label: {
                Text(L("Выйти"))
                #if os(iOS) || os(visionOS)
                    .frame(maxWidth: .infinity, alignment: .leading)
                #endif
            }
            if me.canDelete == true {
                Button(L("Удалить аккаунт"), role: .destructive) { confirmDelete = true }.disabled(deleting)
                .confirmationDialog(L("Удалить аккаунт?"), isPresented: $confirmDelete, titleVisibility: .visible) {
                    Button(L("Удалить"), role: .destructive) { deleting = true; Task { await app.deleteAccount(); deleting = false } }
                    Button(L("Отмена"), role: .cancel) {}
                } message: {
                    Text(L("Сотрутся просмотры, списки, оценки, друзья и\u{00A0}сообщения на\u{00A0}«\(app.serverHost)»\(kept ? L(", а\u{00A0}с\u{00A0}этого устройства\u{00A0}— скачанное") : ""). Вернуть их нельзя."))
                }
            }
        }
    }
    /// Прежний сервер своей страницы не имеет
    private func policy(_ me: Me) -> URL { me.canDelete == nil ? PolicyButton.project : app.api?.resolve("/privacy") ?? PolicyButton.project }
    private var kept: Bool {
        #if os(tvOS)
        false
        #else
        !app.downloads.items.isEmpty
        #endif
    }

    private func bind<V: Equatable>(_ value: V, _ body: @escaping (V) -> [String: JSONBody.Value]) -> Binding<V> {
        Binding { value } set: { v in if v != value { Task { await app.updateSettings(JSONBody(body(v))) } } }
    }
    private func skip(_ name: String, _ key: String, _ mode: SkipMode) -> some View {
        Picker(name, selection: bind(mode) { ["skip": .object([key: .string($0.rawValue)])] }) {
            Text(L("Спрашивать")).tag(SkipMode.ask)
            Text(L("Пропускать")).tag(SkipMode.auto)
            Text(L("Не предлагать")).tag(SkipMode.never)
        }
    }
    private func revoke(_ d: Device) async {
        do {
            try await app.api?.call("DELETE", "/api/me/devices/\(d.id)")
            devices.mutate { $0.removeAll { $0.id == d.id } }
        } catch { app.handle(error) }
    }
}
