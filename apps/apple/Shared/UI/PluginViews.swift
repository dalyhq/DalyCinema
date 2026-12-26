import Charts
import SwiftUI

/// Значок плагина. SVG система не рисует, поэтому сервер отдаёт его готовой картинкой; прежний сервер не умеет — тогда спокойный знак.
struct PluginIcon: View {
    let icon: String?
    var symbol = "puzzlepiece.extension"
    var size: CGFloat = 32
    @Environment(AppModel.self) private var app
    @State private var image: CGImage?
    var body: some View {
        let side = size * Metrics.scale
        Color.ink3
            .overlay {
                if let image { Image(decorative: image, scale: 1).resizable().scaledToFit() } else { Image(systemName: symbol).font(.system(size: side * 0.45)).foregroundStyle(Color.text2) }
            }
            .frame(width: side, height: side).clipShape(.rect(cornerRadius: side * 0.22))
            .task(id: icon) {
                guard let icon, !icon.hasPrefix("data:image/svg"), let url = app.api?.resolve(icon) else { return }
                image = await ImageStore.shared.image(icon.hasPrefix("/api/") ? url.appending(queryItems: [URLQueryItem(name: "png", value: "192")]) : url)
            }
            .accessibilityHidden(true)
    }
}

// MARK: Пункты меню

/// Дела плагинов для тайтла или серии. Меню открывается сразу, поэтому пункты готовятся заранее.
@MainActor @Observable
final class PluginActions {
    private(set) var items: [PluginAction] = []
    /// У серий плагинам тоже есть что предложить
    private(set) var forEpisodes = false
    var asking: PluginAction?
    var link: (text: String, url: URL)?
    /// Серия, для которой спросили отдельно
    var episode: Episode?
    var choosing = false
    private(set) var choices: [PluginAction] = []
    /// Серия, к которой относится начатое дело
    private var target: String?
    private var busy = false
    private var title = ""

    private func ask(_ app: AppModel, _ episode: String?) async -> [PluginAction] {
        // Плагин не ответил или сервер старше — меню просто короче
        (try? await app.api?.get("/api/plugins/actions", ["title": title, "episode": episode])) ?? []
    }
    func prepare(_ app: AppModel, title: String, episode: String?) async {
        self.title = title
        async let own = ask(app, nil)
        async let theirs = episode == nil ? [] : ask(app, episode)
        (items, forEpisodes) = await (own, !theirs.isEmpty)
    }
    func open(_ app: AppModel, _ e: Episode) async {
        let found = await ask(app, e.id)
        if found.isEmpty { return app.say(L("Для этой серии плагинам предложить нечего")) }
        (episode, choices, choosing) = (e, found, true)
    }

    func start(_ app: AppModel, _ a: PluginAction, episode e: String? = nil, refresh: @escaping () async -> Void) {
        target = e
        if a.confirm != nil { asking = a } else { run(app, a, refresh: refresh) }
    }
    func run(_ app: AppModel, _ a: PluginAction, refresh: @escaping () async -> Void) {
        guard !busy else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                let r: PluginDone? = try await app.api?.send("POST", "/api/plugins/\(a.pluginId)/actions/\(a.key)", JSONBody(["titleId": .string(title), "episodeId": .maybe(target)]), timeout: APIClient.patient)
                let text = r?.message ?? L("«\(a.label)»: готово")
                if let s = r?.link, let url = Self.safe(s, app) { link = (text, url) } else { app.say(text) }
                if r?.refresh == true { await refresh() }
            } catch { app.handle(error) }
        }
    }
    /// Страница своего сервера или https: ни `tel:`, ни других приложений
    static func safe(_ s: String, _ app: AppModel) -> URL? {
        if s.hasPrefix("/"), !s.hasPrefix("//"), !s.hasPrefix("/\\") { return app.api?.resolve(s) }
        guard let u = URL(string: s), u.scheme?.lowercased() == "https", u.host() != nil else { return nil }
        return u
    }
}

struct PluginMenuItems: View {
    let actions: PluginActions
    let refresh: () async -> Void
    @Environment(AppModel.self) private var app
    var body: some View {
        if !actions.items.isEmpty {
            Section { ForEach(actions.items) { a in Button(a.label, systemImage: a.symbol) { actions.start(app, a, refresh: refresh) } } }
        }
    }
}

private struct PluginAsks: ViewModifier {
    @Bindable var actions: PluginActions
    let model: TitleModel
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @Environment(\.openURL) private var openURL
    private func refresh() async { await model.load(app) }
    func body(content: Content) -> some View {
        content
            .task(id: model.value?.id) { if let d = model.value { await actions.prepare(app, title: d.id, episode: d.rest.target?.episodeId ?? model.season.flatMap { model.episodes[$0]?.first?.id }) } }
            .confirmationDialog(actions.asking?.confirm ?? "", isPresented: Binding { actions.asking != nil } set: { if !$0 { actions.asking = nil } }, titleVisibility: .visible, presenting: actions.asking) { a in
                Button(a.label, role: a.icon == "trash" ? .destructive : nil) { actions.run(app, a, refresh: refresh) }
                Button(L("Отмена"), role: .cancel) {}
            }
            .confirmationDialog(actions.episode.map { Format.heading(app.safe($0)) } ?? "", isPresented: $actions.choosing, titleVisibility: .visible) {
                ForEach(actions.choices) { a in Button(a.label) { actions.start(app, a, episode: actions.episode?.id, refresh: refresh) } }
                Button(L("Отмена"), role: .cancel) {}
            }
            .alert(actions.link?.text ?? "", isPresented: Binding { actions.link != nil } set: { if !$0 { actions.link = nil } }, presenting: actions.link) { l in
                let own = l.url.host() == app.api?.base.host() ? app.route(l.url.path(), .unknown) : nil
                #if os(tvOS)
                if let own { Button(L("Открыть")) { open(own) } }
                #else
                Button(L("Открыть")) { if let own { open(own) } else { openURL(l.url) } }
                #endif
                Button(L("Закрыть"), role: .cancel) {}
            } message: { l in Text(l.url.host() ?? "") }
    }
}
extension View {
    /// Пункты плагинов у страницы тайтла: готовятся, как только она загрузилась
    func plugins(_ a: PluginActions, _ model: TitleModel) -> some View { modifier(PluginAsks(actions: a, model: model)) }
}

// MARK: Страница

/// Страницы, которые уже открывали: показываются сразу, свежее едет следом. До перезапуска.
@MainActor private enum PluginPages { static var known: [String: PluginPage] = [:] }

struct PluginPageScreen: View {
    let id: String
    let title: String
    @State private var place: PluginPlace
    @State private var page: PluginPage?
    @State private var error: APIError?
    @State private var busy = false
    @State private var typing = false
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @Environment(\.scenePhase) private var phase

    init(id: String, title: String, path: String) {
        (self.id, self.title) = (id, title)
        _place = State(initialValue: PluginPlace(path: path))
    }

    var body: some View {
        Group {
            if let page {
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        #if os(tvOS)
                        Text(page.title).font(.onest(28, .bold)).foregroundStyle(Color.text1).padding(.horizontal, Metrics.pad).padding(.bottom, 32)
                        #endif
                        PluginBlocks(blocks: page.blocks, busy: busy, typing: $typing, go: { open(.plugin(id, title: page.title, path: $0)) }, turn: { place = $0 }, send: send)
                    }
                    .padding(.vertical, 16 * Metrics.scale).frame(maxWidth: 1100 * Metrics.scale, alignment: .leading).frame(maxWidth: .infinity)
                }
                .refreshable { await load() }
            } else if let error {
                if case .server(_, let code, let text) = error, code == "plugin_account" || code == "plugin_login" {
                    MessageView(symbol: "person.crop.circle.badge.questionmark", title: L("Нужен ваш аккаунт"), text: text, action: (L("Мои аккаунты"), { open(.account(id, name: title)) }))
                } else {
                    MessageView(symbol: "wifi.exclamationmark", title: L("Не загрузилось"), text: error.localizedDescription, action: (L("Повторить"), { Task { await load() } }))
                }
            } else { LoadingView() }
        }
        .background(Color.page)
        #if !os(tvOS)
        .navigationTitle(page?.title ?? title)
        #endif
        .task(id: place) {
            page = PluginPages.known[key] ?? page
            await load()
            // Обновляется сама, пока на неё смотрят и ничего в ней не пишут
            while let every = page?.refreshMs, !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(max(5000, every)))
                if !Task.isCancelled, phase == .active, !busy, !typing { await load() }
            }
        }
    }

    private var key: String { "\(id)\n\(place.path)\n\(place.q ?? "")\n\(place.page ?? 1)" }
    private func load() async {
        guard let api = app.api else { return }
        let at = key
        do {
            let fresh: PluginPage = try await api.get("/api/plugins/\(id)/page", ["path": place.path, "q": place.q, "page": place.page.map(String.init)], timeout: APIClient.patient)
            guard at == key, !Task.isCancelled else { return }
            PluginPages.known[at] = fresh
            (page, error) = (fresh, nil)
        } catch is CancellationError {} catch let e as APIError {
            if e == .unauthorized { app.handle(e) }
            // Прежнее на экране полезнее ошибки, если только она не просит войти
            if case .server(_, "plugin_account", _) = e { page = nil }
            error = e
        } catch {}
    }
    /// После отправки формы плагин отвечает уже новой страницей
    private func send(_ path: String, _ form: [String: JSONBody.Value]) {
        guard !busy, let api = app.api else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                let next: PluginPage = try await api.send("POST", "/api/plugins/\(id)/page", JSONBody(["path": .string(path), "form": .object(form)]), timeout: APIClient.patient)
                page = next
                PluginPages.known[key] = nil
                if let m = next.message { app.say(m) }
            } catch { app.handle(error) }
        }
    }
}

/// Блоки плагина родными средствами: он присылает данные, рисует приложение.
struct PluginBlocks: View {
    let blocks: [PluginBlock]
    var busy = false
    var typing: Binding<Bool> = .constant(false)
    let go: (String) -> Void
    var turn: (PluginPlace) -> Void = { _ in }
    var send: (String, [String: JSONBody.Value]) -> Void = { _, _ in }
    @State private var asking: PluginPress?
    @Environment(\.openURL) private var openURL
    @Environment(AppModel.self) private var app
    private let s = Metrics.scale

    var body: some View {
        VStack(alignment: .leading, spacing: 24 * s) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, b in
                if case .cards(let title, let items) = b {
                    VStack(alignment: .leading, spacing: 12) {
                        if let title { ShelfHeader(title: title) }
                        ShelfRow { ForEach(Array(items.enumerated()), id: \.offset) { PosterCard(card: $1) } }
                    }
                } else { block(b).padding(.horizontal, Metrics.pad) }
            }
        }
        .confirmationDialog(asking?.confirm ?? "", isPresented: Binding { asking != nil } set: { if !$0 { asking = nil } }, titleVisibility: .visible, presenting: asking) { p in
            Button(p.label, role: p.icon == "trash" ? .destructive : nil) { send(p.path, [:]) }
            Button(L("Отмена"), role: .cancel) {}
        }
        // Ссылки в тексте плагина ведут только на сайты
        .environment(\.openURL, OpenURLAction { ["https", "http"].contains($0.scheme) ? .systemAction : .discarded })
    }

    private static func number(_ n: Double) -> String { n.formatted(.number.locale(Locale(identifier: "ru"))) }
    private func press(_ p: PluginPress) { if p.confirm != nil { asking = p } else { send(p.path, [:]) } }

    @ViewBuilder private func block(_ b: PluginBlock) -> some View {
        switch b {
        case .heading(let t): header(t)
        case .text(let t): Text(Self.markdown(t)).font(.onest(15)).lineSpacing(3 * s).foregroundStyle(Color.text2).tint(.text1).frame(maxWidth: 700 * s, alignment: .leading).readable()
        case .divider: Rectangle().fill(Color.hair).frame(height: 1)
        case .stats(let items):
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 130 * s), spacing: 20 * s, alignment: .topLeading)], alignment: .leading, spacing: 18 * s) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, x in
                    VStack(alignment: .leading, spacing: 3 * s) {
                        Text(x.value).font(.onest(26, .semibold, relativeTo: .title)).foregroundStyle(Color.text1).minimumScaleFactor(0.6).lineLimit(1)
                        Text([x.label, x.note].compactMap(\.self).joined(separator: " · ")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                    }
                    .accessibilityElement(children: .combine)
                }
            }
            .readable()
        case .table(let columns, let rows): table(columns, rows)
        case .list(let items):
            VStack(spacing: 0) { ForEach(Array(items.enumerated()), id: \.offset) { _, x in line(x) } }
        case .button(let p): Button(p.label) { press(p) }.buttonStyle(GhostButtonStyle()).disabled(busy)
        case .chart(let title, let unit, let points): chart(title, unit, points)
        case .image(let url, let note): PluginPicture(path: url, note: note)
        case .progress(let label, let value, let max, let note):
            VStack(alignment: .leading, spacing: 8 * s) {
                HStack(alignment: .firstTextBaseline) {
                    Text(label).foregroundStyle(Color.text1)
                    Spacer(minLength: 12)
                    Text(note ?? "\(Self.number(value)) / \(Self.number(max))").foregroundStyle(Color.text3)
                }
                .font(.onest(15))
                ProgressLine(value: max > 0 ? value / max : 0)
            }
            .accessibilityElement(children: .combine).readable()
        case .tabs(let items, let current):
            ScrollView(.horizontal) {
                HStack(spacing: 8 * s) {
                    ForEach(items, id: \.path) { t in
                        Button { turn(PluginPlace(path: t.path)) } label: { Text(t.title).foregroundStyle(t.path == current ? Color.amber : .text1) }
                            .buttonStyle(TextButtonStyle()).padding(.trailing, 14).accessibilityAddTraits(t.path == current ? .isSelected : [])
                    }
                }
            }
            .scrollIndicators(.hidden).scrollClipDisabled()
        case .search(let path, let value, let label):
            PluginSearch(label: label ?? L("Поиск"), value: value, typing: typing) { turn(PluginPlace(path: path, q: $0)) }
        case .pager(let path, let page, let pages, let q):
            HStack(spacing: 14 * s) {
                Button { turn(PluginPlace(path: path, q: q, page: page - 1)) } label: { Image(systemName: "chevron.left") }.disabled(page < 2).accessibilityLabel(L("Назад"))
                Text(L("\(page) из\u{00A0}\(pages)")).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2).monospacedDigit()
                Button { turn(PluginPlace(path: path, q: q, page: page + 1)) } label: { Image(systemName: "chevron.right") }.disabled(page >= pages).accessibilityLabel(L("Дальше"))
            }
            .buttonStyle(TextButtonStyle())
        case .form(let path, let fields, let submit):
            #if os(tvOS)
            Text(L("Форму удобнее заполнить на\u{00A0}телефоне или на\u{00A0}сайте")).font(.onest(14)).foregroundStyle(Color.text3).readable()
            #else
            PluginFormView(fields: fields, submit: submit, busy: busy, typing: typing) { send(path, $0) }
            #endif
        case .cards, .unknown: EmptyView()
        }
    }

    private func header(_ t: String) -> some View { Text(t).font(.onest(20, .semibold, relativeTo: .title3)).foregroundStyle(Color.text1).accessibilityAddTraits(.isHeader) }
    private static func markdown(_ s: String) -> AttributedString {
        (try? AttributedString(markdown: s, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace))) ?? AttributedString(s)
    }

    private func table(_ columns: [String], _ rows: [[String]]) -> some View {
        ScrollView(.horizontal) {
            Grid(alignment: .leading, horizontalSpacing: 24 * s, verticalSpacing: 10 * s) {
                GridRow { ForEach(Array(columns.enumerated()), id: \.offset) { Text($1).foregroundStyle(Color.text3) } }
                ForEach(Array(rows.enumerated()), id: \.offset) { _, r in
                    Divider().overlay(Color.hair).gridCellUnsizedAxes(.horizontal)
                    GridRow { ForEach(Array(r.enumerated()), id: \.offset) { Text($1).foregroundStyle(Color.text1) } }
                }
            }
            .font(.onest(14, relativeTo: .subheadline)).padding(.bottom, 4)
        }
        .readable()
    }

    private func line(_ x: PluginLine) -> some View {
        HStack(spacing: 8 * s) {
            let url = x.link.flatMap { PluginActions.safe($0, app) }
            let text = VStack(alignment: .leading, spacing: 3 * s) {
                Text(x.title).font(.onest(15, .medium)).foregroundStyle(Color.text1)
                if let n = x.note { Text(n).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3) }
            }
            .multilineTextAlignment(.leading).frame(maxWidth: .infinity, minHeight: 44 * s, alignment: .leading)
            if let path = x.path { row(text, "chevron.right") { go(path) } } else if let url, Self.links { row(text, "arrow.up.right") { openURL(url) } } else { text.readable() }
            ForEach(Array((x.buttons ?? []).enumerated()), id: \.offset) { _, p in
                Button { press(p) } label: {
                    if let i = p.icon { Image(systemName: PluginAction.symbol(i)).frame(minWidth: 44 * s, minHeight: 44 * s) } else { Text(p.label) }
                }
                .buttonStyle(TextButtonStyle()).disabled(busy).accessibilityLabel("\(p.label): \(x.title)")
            }
        }
        .padding(.vertical, 8 * s)
        .overlay(alignment: .bottom) { Rectangle().fill(Color.hair).frame(height: 1) }
    }
    #if os(tvOS)
    private static let links = false
    #else
    private static let links = true
    #endif
    private func row(_ text: some View, _ symbol: String, _ run: @escaping () -> Void) -> some View {
        Button(action: run) {
            HStack { text; Image(systemName: symbol).imageScale(.small).foregroundStyle(Color.text3).accessibilityHidden(true) }.contentShape(.rect)
            #if os(tvOS)
                .padding(.horizontal, 20)
            #endif
        }
        #if os(tvOS)
        .buttonStyle(TVRowStyle())
        #else
        .buttonStyle(PlainPress())
        #endif
    }

    private func chart(_ title: String, _ unit: String?, _ points: [PluginPoint]) -> some View {
        VStack(alignment: .leading, spacing: 14 * s) {
            header(title)
            // Подписи повторяются («пн» двух недель), поэтому столбцы различает номер
            let step = max(1, Int((Double(points.count) / 8).rounded(.up)))
            Chart(Array(points.enumerated()), id: \.offset) { i, p in
                BarMark(x: .value("", String(i)), y: .value(unit ?? "", max(0, p.value))).foregroundStyle(Color.text4).cornerRadius(3)
                    .accessibilityLabel(p.label).accessibilityValue([Self.number(p.value), unit].compactMap(\.self).joined(separator: " "))
            }
            .chartXAxis {
                AxisMarks { v in
                    if v.index % step == 0, points.indices.contains(v.index) { AxisValueLabel { Text(points[v.index].label).font(.onest(11, relativeTo: .caption2)).foregroundStyle(Color.text3) } }
                }
            }
            .chartYAxis {
                AxisMarks(position: .leading, values: .automatic(desiredCount: 3)) { v in
                    AxisGridLine().foregroundStyle(Color.hair)
                    AxisValueLabel { if let n = v.as(Double.self) { Text(Self.number(n)).font(.onest(11, relativeTo: .caption2)).foregroundStyle(Color.text3) } }
                }
            }
            .frame(height: 170 * s).frame(maxWidth: 700 * s).readable()
        }
    }
}

private extension View {
    /// Пульт листает по фокусу: до того, что только читают, он иначе не дойдёт.
    func readable() -> some View {
        #if os(tvOS)
        focusable()
        #else
        self
        #endif
    }
}

/// Картинка целиком, в своих пропорциях.
private struct PluginPicture: View {
    let path: String
    let note: String?
    @Environment(AppModel.self) private var app
    @State private var image: CGImage?
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            // Только с нашего сервера: чужой сайт о человеке знать не должен
            if path.hasPrefix("/"), !path.hasPrefix("//") {
                Group {
                    if let image { Image(decorative: image, scale: 1).resizable().scaledToFit() } else { Color.ink2.aspectRatio(16 / 9, contentMode: .fit) }
                }
                .frame(maxWidth: 700 * Metrics.scale, maxHeight: 460 * Metrics.scale, alignment: .leading).clipShape(.rect(cornerRadius: 10 * Metrics.scale))
                .accessibilityElement().accessibilityLabel(note ?? L("Картинка")).accessibilityAddTraits(.isImage)
                .task(id: path) { if let u = app.api?.image(path, width: 1280) { image = await ImageStore.shared.image(u) } }
                .readable()
            }
            if let note { Text(note).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3) }
        }
    }
}

private struct PluginSearch: View {
    let label: String
    let value: String
    let typing: Binding<Bool>
    let run: (String) -> Void
    @State private var text = ""
    @FocusState private var focused: Bool
    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "magnifyingglass").foregroundStyle(Color.text3)
            TextField(label, text: $text).focused($focused).submitLabel(.search).autocorrectionDisabled()
                .onSubmit { run(text.trimmingCharacters(in: .whitespaces)) }
            #if !os(tvOS)
                .textFieldStyle(.plain)
            #endif
        }
        .font(.onest(15)).foregroundStyle(Color.text1)
        #if !os(tvOS)
        .padding(.horizontal, 14).frame(minHeight: 46).background(Color.fill1, in: .rect(cornerRadius: 10))
        #endif
        .frame(maxWidth: 420 * Metrics.scale)
        .onAppear { text = value }
        .onChange(of: focused) { typing.wrappedValue = focused }
    }
}

// MARK: Поля

#if !os(tvOS)
/// Одно поле, как его описал плагин.
struct PluginField: View {
    let field: PluginSetting
    @Binding var value: PluginValue
    var kept = false
    /// Рамка вокруг самого поля; без неё рамку рисует тот, кто поле ставит
    var boxed = false
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            switch field.kind {
            case "switch": Toggle(field.label, isOn: Binding { value == .flag(true) } set: { value = .flag($0) }).tint(.amber)
            case "choice" where field.many == true:
                Text(field.label).foregroundStyle(Color.text2)
                ForEach(field.options ?? [], id: \.value) { o in
                    Toggle(o.label, isOn: Binding { list.contains(o.value) } set: { on in value = .list(list.filter { $0 != o.value } + (on ? [o.value] : [])) }).tint(.amber)
                }
            case "choice":
                Picker(field.label, selection: Binding { value.shown } set: { value = .text($0) }) {
                    if value.shown.isEmpty { Text(L("Не выбрано")).tag("") }
                    ForEach(field.options ?? [], id: \.value) { Text($0.label).tag($0.value) }
                }
            default:
                Text(field.label).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text2)
                Group {
                    if field.kind == "secret" { SecureField(kept ? L("Сохранён, можно заменить") : "", text: text).secretInput() } else if field.kind == "list" || field.kind == "text-long" {
                        TextField(hint, text: text, axis: .vertical).lineLimit(3...8)
                    } else { TextField(hint, text: text).plainInput() }
                }
                .textFieldStyle(.plain).accessibilityLabel(field.label)
                #if os(iOS) || os(visionOS)
                    .keyboardType(field.kind == "number" ? .decimalPad : .default)
                #endif
                .inputBox(boxed)
            }
            if let n = field.note, n != hint || !typed { Text(n).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3) }
        }
        .font(.onest(15))
    }
    private var typed: Bool { !["switch", "choice", "secret"].contains(field.kind) }
    /// Пустое поле без рамки — это просто пустое место, поэтому в нём стоит подсказка
    private var hint: String { field.default?.shown ?? field.note ?? "" }
    private var text: Binding<String> { Binding { value.shown } set: { value = .text($0) } }
    private var list: [String] { if case .list(let l) = value { l } else { [] } }
}

private struct PluginFormView: View {
    let submit: String
    let busy: Bool
    let typing: Binding<Bool>
    let send: ([String: JSONBody.Value]) -> Void
    @State private var form: PluginForm
    @FocusState private var focused: String?
    init(fields: [PluginSetting], submit: String, busy: Bool, typing: Binding<Bool>, send: @escaping ([String: JSONBody.Value]) -> Void) {
        (self.submit, self.busy, self.typing, self.send) = (submit, busy, typing, send)
        _form = State(initialValue: PluginForm(fields))
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            ForEach(form.shown) { f in
                VStack(alignment: .leading, spacing: 6) {
                    PluginField(field: f, value: Binding { form.values[f.key] ?? .text("") } set: { form.values[f.key] = $0 }).focused($focused, equals: f.key)
                        .padding(.horizontal, 14).padding(.vertical, 10).background(Color.fill1, in: .rect(cornerRadius: 10))
                    if form.values[f.key]?.shown.isEmpty == false, let e = form.issue(f) { Text(e).font(.onest(13, relativeTo: .footnote)).foregroundStyle(.red) }
                }
            }
            Button(submit) { focused = nil; send(form.all) }.buttonStyle(PlayButtonStyle())
                .disabled(busy || form.shown.contains { form.issue($0) != nil })
        }
        .frame(maxWidth: 520, alignment: .leading)
        .onChange(of: focused) { typing.wrappedValue = focused != nil }
    }
}
#endif

// MARK: Раздел у фильма

/// Блоки плагинов на странице тайтла: страница их не ждёт, а нечего показать — раздела нет.
struct PluginSections: View {
    let titleId: String
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var list: [PluginSection] = []
    var body: some View {
        VStack(alignment: .leading, spacing: 40) {
            ForEach(list) { p in
                VStack(alignment: .leading, spacing: 16 * Metrics.scale) {
                    HStack(spacing: 12 * Metrics.scale) {
                        PluginIcon(icon: p.icon)
                        Text(p.title).font(.onest(22, .semibold, relativeTo: .title3)).foregroundStyle(Color.text1).accessibilityAddTraits(.isHeader)
                    }
                    .padding(.horizontal, Metrics.pad)
                    PluginBlocks(blocks: p.blocks, go: { open(.plugin(p.pluginId, title: p.plugin, path: $0)) })
                }
            }
        }
        .task(id: titleId) {
            guard !titleId.isEmpty, let r: [PluginSection] = try? await app.api?.get("/api/plugins/sections", ["title": titleId], timeout: APIClient.patient) else { return }
            withAnimation(.easeOut(duration: 0.24)) { list = r }
        }
    }
}
