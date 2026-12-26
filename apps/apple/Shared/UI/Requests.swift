import SwiftUI

// MARK: Действия

extension AppModel {
    /// Дело, после которого меняются страницы: при ошибке говорит о ней сам.
    @discardableResult
    func act(_ done: String? = nil, _ work: @Sendable (APIClient) async throws -> Void) async -> Bool {
        guard let api else { return false }
        do {
            try await work(api)
            if let done { say(done) }
            touch()
            return true
        } catch { handle(error); return false }
    }

    func ask(_ titleId: String, seasons: [Int], note: String) async -> Bool {
        var b: [String: JSONBody.Value] = ["titleId": .string(titleId)]
        if !seasons.isEmpty { b["seasons"] = .ints(seasons) }
        if !note.isEmpty { b["note"] = .string(note) }
        let body = JSONBody(b)
        return await act(L("Попросили. Ответ появится на\u{00A0}странице тайтла")) { try await $0.call("POST", "/api/requests", body) }
    }
    func cancel(_ r: TitleRequest) async { await act(L("Заявка отменена")) { try await $0.call("DELETE", "/api/requests/\(r.id)") } }
    func approve(_ r: TitleRequest, _ action: FollowAction = .download) async {
        await act(L("«\(r.title.title)»: ищем раздачу")) { try await $0.call("POST", "/api/requests/\(r.id)/approve", JSONBody(["action": .string(action.rawValue)])) }
    }
    func decline(_ r: TitleRequest, why: String = "") async {
        await act(L("«\(r.title.title)»: заявка отклонена")) { try await $0.call("POST", "/api/requests/\(r.id)/decline", JSONBody(why.isEmpty ? [:] : ["reason": .string(why)])) }
    }

    func follow(_ titleId: String, mode: FollowMode, season: Int?, action: FollowAction, profile: String?) async -> Bool {
        var b: [String: JSONBody.Value] = ["mode": .string(mode.rawValue), "action": .string(action.rawValue)]
        if mode == .season, let season { b["season"] = .int(season) }
        // Профиль выбирают на сайте: здесь его только не теряем
        if let profile { b["profileId"] = .string(profile) }
        let body = JSONBody(b)
        return await act(L("Следим. Найдём и\u{00A0}добавим сами")) { try await $0.call("PUT", "/api/titles/\(titleId)/follow", body) }
    }
    func unfollow(_ titleId: String) async -> Bool { await act(L("Больше не\u{00A0}следим")) { try await $0.call("DELETE", "/api/titles/\(titleId)/follow") } }
    func searchNow(_ titleId: String) async {
        guard let api else { return }
        do {
            let r: FollowSearch = try await api.send("POST", "/api/titles/\(titleId)/follow/search", nil, timeout: APIClient.patient)
            say(r.message.isEmpty ? L("Поискали") : r.message)
            touch()
        } catch { handle(error) }
    }
}

// MARK: На странице тайтла

/// Слежение загрузчика, чужая заявка или своя. В шапке — то, что ждёт решения, слежение за сериалом — в разделе «Серии».
struct TitleStatus: View {
    enum Place { case top, episodes }
    let model: TitleModel
    var place = Place.top
    @Environment(AppModel.self) private var app
    @State private var busy = false
    @State private var searching = false

    private var request: TitleRequest? {
        guard let d = model.value, let r = d.request, r.state != .available, !(d.card.kind == .movie && d.available) else { return nil }
        return r
    }
    private var decides: Bool { app.me?.canApprove == true && request?.state == .pending }

    var body: some View {
        if let d = model.value {
            if let f = d.follow, (place == .episodes) == (d.card.kind == .series && !d.rest.seasons.isEmpty) {
                line("binoculars", Format.follow(f, d.card.kind)) {
                    if searching { ProgressView().frame(minWidth: 44, minHeight: 44) } else if f.missing > 0 {
                        Button(L("Искать сейчас")) { searching = true; Task { await app.searchNow(d.id); searching = false } }.buttonStyle(TextButtonStyle())
                    }
                    Button(L("Изменить")) { model.wantsFollow = true }.buttonStyle(TextButtonStyle(quiet: true)).accessibilityLabel(L("Изменить слежение"))
                }
            }
            if place == .top, let r = request {
                if decides {
                    line("hand.raised", [L("\(r.user.name) просит"), Format.seasons(r.seasons), r.note.map { L("«\($0)»") }].compactMap(\.self).joined(separator: " · ")) {
                        Button(L("Одобрить")) { run { await app.approve(r) } }.buttonStyle(TextButtonStyle())
                        Button(L("Отклонить")) { run { await app.decline(r) } }.buttonStyle(TextButtonStyle(quiet: true))
                    }
                } else if d.follow == nil {
                    mine(r)
                }
            }
            if place == .top, let p = d.premiere {
                line("film", p.line()) {
                    // Одобренная заявка и так сообщит, когда фильм появится
                    if d.request?.state != .approved {
                        let on = app.waiting(d.id, p)
                        Button { run { await app.toggleWait(d.id, p) } } label: { Label(on ? L("Сообщим, когда выйдет") : L("Сообщить, когда выйдет"), systemImage: on ? "bell.fill" : "bell") }
                            .buttonStyle(TextButtonStyle()).accessibilityAddTraits(on ? .isSelected : [])
                    }
                }
            }
        }
    }

    @ViewBuilder private func mine(_ r: TitleRequest) -> some View {
        let text = [r.state == .pending ? L("Вы попросили, ждём ответа") : r.state == .approved ? L("Заявку одобрили, ищем раздачу") : L("Заявку отклонили"),
                    Format.seasons(r.seasons), r.state == .declined ? r.reason : nil].compactMap(\.self).joined(separator: " · ")
        line(r.state == .declined ? "nosign" : r.state == .approved ? "checkmark.circle" : "hourglass", text) {
            if r.state == .pending { Button(L("Отменить заявку")) { run { await app.cancel(r) } }.buttonStyle(TextButtonStyle(quiet: true)) }
            if r.state == .declined { Button(L("Попросить ещё раз")) { model.ask(app) }.buttonStyle(TextButtonStyle()) }
        }
    }

    private func run(_ work: @escaping () async -> Void) {
        busy = true
        Task { await work(); busy = false }
    }
    private func line(_ symbol: String, _ text: String, @ViewBuilder _ buttons: () -> some View) -> some View {
        let words = HStack(alignment: .firstTextBaseline, spacing: 10 * Metrics.scale) {
            Image(systemName: symbol).foregroundStyle(Color.text3)
            Text(text).foregroundStyle(Color.text2).multilineTextAlignment(.leading)
        }
        .font(.onest(14, relativeTo: .subheadline)).accessibilityElement(children: .combine)
        let actions = HStack(spacing: 18 * Metrics.scale) { buttons() }.disabled(busy)
        return ViewThatFits(in: .horizontal) {
            HStack(spacing: 18 * Metrics.scale) { words; actions }
            VStack(alignment: .leading, spacing: 2) { words; actions.padding(.leading, 28 * Metrics.scale) }
        }
    }
}

extension View {
    /// Окна заявки и слежения страницы тайтла.
    func asking(_ model: TitleModel) -> some View { modifier(AskPresenter(model: model)) }
}
private struct AskPresenter: ViewModifier {
    @Bindable var model: TitleModel
    func body(content: Content) -> some View {
        content.panel(Binding { model.wantsAsk && model.value != nil } set: { model.wantsAsk = $0 }) { AskSheet(model: model) }.panel($model.wantsFollow) { FollowSheet(model: model) }
    }
}

/// Какие сезоны добавить.
private struct AskSheet: View {
    let model: TitleModel
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var picked: Set<Int> = []
    @State private var note = ""
    @State private var busy = false

    private var seasons: [Season] { model.value?.rest.seasons ?? [] }
    /// Спецвыпуски просят только нарочно
    private var all: Set<Int> { Set(seasons.map(\.number).filter { $0 > 0 }) }
    private var whole: Bool { all.isSubset(of: picked) }

    var body: some View {
        Panel(title: L("Попросить"), tall: false) {
            VStack(alignment: .leading, spacing: 22 * Metrics.scale) {
                if seasons.count > 1 {
                    VStack(alignment: .leading, spacing: 10 * Metrics.scale) {
                        FieldLabel(L("Какие сезоны"))
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 112 * (Metrics.scale > 1 ? 2 : 1)), spacing: 8 * Metrics.scale)], alignment: .leading, spacing: 8 * Metrics.scale) {
                            chip(L("Все сезоны"), whole) { picked = whole ? [] : all }
                            ForEach(seasons) { s in chip(Format.season(s), picked.contains(s.number)) { picked.formSymmetricDifference([s.number]) } }
                        }
                    }
                }
                #if !os(tvOS)
                VStack(alignment: .leading, spacing: 8) {
                    FieldLabel(L("Пожелание"))
                    InputField(label: L("Пожелание"), hint: L("Например, какая нужна озвучка"), text: $note, limit: 300)
                }
                #endif
                Button { send() } label: { Text(L("Попросить")) }.buttonStyle(PlayButtonStyle(wide: Metrics.scale == 1)).disabled(busy || picked.isEmpty && !all.isEmpty)
            }
        }
        .onAppear { picked = model.value?.available == true ? model.season.map { [$0] } ?? all : all }
    }
    private func chip(_ text: String, _ on: Bool, _ run: @escaping () -> Void) -> some View {
        Button(action: run) {
            HStack(spacing: 6 * Metrics.scale) { if on { Image(systemName: "checkmark").imageScale(.small) }; Text(text) }
        }
        .buttonStyle(GhostButtonStyle(wide: true, compact: true)).opacity(on ? 1 : 0.7).accessibilityAddTraits(on ? .isSelected : [])
    }
    private func send() {
        busy = true
        Task {
            if await app.ask(model.id, seasons: whole ? [] : picked.sorted(), note: note.trimmingCharacters(in: .whitespacesAndNewlines)) { dismiss() }
            busy = false
        }
    }
}

/// За чем следить и что делать с найденным. Профиль качества выбирают на сайте.
private struct FollowSheet: View {
    let model: TitleModel
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var mode = FollowMode.all
    @State private var action = FollowAction.download
    @State private var season: Int?
    @State private var busy = false

    private static var modes: [(FollowMode, String, String)] { [
        (.all, L("Всё"), L("Вышедшее сейчас и\u{00A0}новые серии, как только появятся")), (.future, L("Только новое"), L("То, что выйдет с\u{00A0}этого дня")),
        (.missing, L("Только недостающее"), L("Заполним пропуски и\u{00A0}остановимся")), (.season, L("Один сезон"), L("Остальные сезоны не\u{00A0}трогаем")),
    ] }
    private var follow: Follow? { model.value?.follow }
    private var seasons: [Season] { model.value?.rest.seasons ?? [] }
    private var series: Bool { model.value?.card.kind == .series }

    var body: some View {
        Panel(title: L("Следить")) {
            VStack(alignment: .leading, spacing: 24 * Metrics.scale) {
                if series {
                    VStack(alignment: .leading, spacing: 6 * Metrics.scale) {
                        FieldLabel(L("Что искать"))
                        ForEach(Self.modes.filter { $0.0 != .season || !seasons.isEmpty }, id: \.0) { m in OptionRow(name: m.1, meta: m.2, selected: mode == m.0) { mode = m.0 } }
                        if mode == .season {
                            Menu {
                                Picker(L("Сезон"), selection: $season) { ForEach(seasons) { Text(Format.season($0)).tag(Int?.some($0.number)) } }
                            } label: { FilterLabel(text: seasons.first { $0.number == season }.map(Format.season) ?? L("Сезон")) }
                                .menuStyleQuiet()
                            if let more = follow?.seasons.filter({ $0 != season }), !more.isEmpty {
                                Text(L("Сейчас ищем ещё сезоны из\u{00A0}заявок: \(Format.ranges(more)). Останется только выбранный.")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                            }
                        }
                    }
                }
                VStack(alignment: .leading, spacing: 6 * Metrics.scale) {
                    FieldLabel(L("Что делать с\u{00A0}найденным"))
                    OptionRow(name: L("Скачивать"), meta: L("Останется в\u{00A0}медиатеке"), selected: action == .download) { action = .download }
                    OptionRow(name: L("Только смотреть"), meta: L("Место займёт только просмотренное"), selected: action == .watch) { action = .watch }
                }
                HStack(spacing: 14 * Metrics.scale) {
                    Button { save() } label: { Text(follow == nil ? L("Следить") : L("Сохранить")) }.buttonStyle(PlayButtonStyle())
                    if follow != nil { Button(L("Больше не\u{00A0}следить")) { stop() }.buttonStyle(TextButtonStyle(quiet: true)) }
                }
                .disabled(busy)
            }
        }
        .onAppear {
            mode = follow?.mode ?? .all
            action = follow?.action ?? .download
            season = follow?.season ?? model.season ?? seasons.last?.number
        }
    }
    private func save() { go { await app.follow(model.id, mode: series ? mode : .all, season: season, action: action, profile: follow?.profileId) } }
    private func stop() { go { await app.unfollow(model.id) } }
    private func go(_ work: @escaping () async -> Bool) {
        busy = true
        Task { if await work() { dismiss() }; busy = false }
    }
}

// MARK: Все заявки

struct RequestsScreen: View {
    @Environment(AppModel.self) private var app
    @State private var loader = Loader<[TitleRequest]>()
    @State private var refusing: TitleRequest?
    @State private var why = ""
    private var decides: Bool { app.me?.canApprove == true }

    var body: some View {
        Loadable(loader: loader, retry: { Task { await load() } }) { all in
            if all.isEmpty {
                MessageView(symbol: "hand.raised", title: L("Заявок нет"), text: decides ? L("Здесь появится то, что попросят добавить зрители") : L("Найдите фильм или сериал и\u{00A0}нажмите «Попросить»"))
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 32 * Metrics.scale) {
                        #if os(tvOS)
                        Text(L("Заявки")).font(.onest(28, .bold)).foregroundStyle(Color.text1)
                        #endif
                        let (waits, rest) = (all.filter { $0.state == .pending }, all.filter { $0.state != .pending })
                        if !waits.isEmpty { group(L("Ждут ответа"), waits) }
                        if !rest.isEmpty { group(L("Разобранные"), rest) }
                    }
                    .frame(maxWidth: 820 * Metrics.scale, alignment: .leading).padding(.horizontal, Metrics.pad).padding(.vertical, 20).frame(maxWidth: .infinity)
                }
                .tvEdges()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.page)
        #if !os(tvOS)
        .navigationTitle(L("Заявки"))
        #endif
        .task(id: app.revision) { await load() }
        .alert(L("Отклонить «\(refusing?.title.title ?? "")»?"), isPresented: Binding { refusing != nil } set: { if !$0 { refusing = nil } }, presenting: refusing) { r in
            TextField(L("Причина, её увидит автор заявки"), text: $why)
            Button(L("Отклонить"), role: .destructive) { Task { await app.decline(r, why: why) } }
            Button(L("Отмена"), role: .cancel) {}
        }
    }
    private func load() async { await loader.load(app) { try await $0.get("/api/requests") } }

    private func group(_ title: String, _ items: [TitleRequest]) -> some View {
        VStack(alignment: .leading, spacing: 8 * Metrics.scale) {
            Text(title).font(.onest(20, .semibold, relativeTo: .title3)).foregroundStyle(Color.text1).accessibilityAddTraits(.isHeader)
            ForEach(items) { r in
                RequestRow(request: r, decides: decides) { why = ""; refusing = r }
                    .padding(.vertical, 12 * Metrics.scale)
                    .overlay(alignment: .top) { Rectangle().fill(Color.hair).frame(height: 1) }
            }
        }
    }
}

private struct RequestRow: View {
    let request: TitleRequest
    let decides: Bool
    let refuse: () -> Void
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var busy = false

    var body: some View {
        #if os(tvOS)
        HStack(spacing: 40) { about; actions }.focusSection()
        #else
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 20) { about.frame(minWidth: 300); actions }
            VStack(alignment: .leading, spacing: 4) { about; actions.padding(.leading, 62) }
        }
        #endif
    }

    private var about: some View {
        let r = request
        let what = r.title.kind == .movie ? Format.kind(.movie, anime: r.title.anime) : Format.seasons(r.seasons) ?? L("Все сезоны")
        return Button { open(.title(r.title.id, card: r.title)) } label: {
            HStack(alignment: .top, spacing: 14 * Metrics.scale) {
                RemoteImage(path: r.title.poster ?? r.title.backdrop, width: 48 * Metrics.scale).frame(width: 48 * Metrics.scale, height: 72 * Metrics.scale).clipShape(.rect(cornerRadius: 4 * Metrics.scale))
                VStack(alignment: .leading, spacing: 3 * Metrics.scale) {
                    Text(r.title.title).font(.onest(16, .semibold)).foregroundStyle(Color.text1).lineLimit(2)
                    Text([what, decides ? r.user.name : nil, Format.ago(r.createdAt)].compactMap(\.self).joined(separator: " · ")).foregroundStyle(Color.text3)
                    if let n = r.note { Text(L("«\(n)»")).foregroundStyle(Color.text2) }
                    if let s = state { Text([s, r.reason].compactMap(\.self).joined(separator: " · ")).foregroundStyle(Color.text2) }
                }
                .font(.onest(13, relativeTo: .footnote)).multilineTextAlignment(.leading)
                Spacer(minLength: 0)
            }
            #if os(tvOS)
            .padding(18)
            #endif
        }
        #if os(tvOS)
        .buttonStyle(TVRowStyle())
        #else
        .buttonStyle(PlainPress())
        #endif
    }
    private var state: String? {
        switch request.state { case .approved: L("Одобрена, ищем"); case .declined: L("Отклонена"); case .available: L("Уже на\u{00A0}сервере"); case .pending, .unknown: nil }
    }

    @ViewBuilder private var actions: some View {
        if request.state == .pending {
            HStack(spacing: 14 * Metrics.scale) {
                if decides {
                    Button(L("Одобрить")) { run { await app.approve(request) } }.buttonStyle(GhostButtonStyle(compact: true))
                    Button(L("Отклонить")) { run { await app.decline(request) } }.buttonStyle(TextButtonStyle(quiet: true))
                    Menu {
                        Button(L("Одобрить без скачивания"), systemImage: "play") { run { await app.approve(request, .watch) } }
                        Button(L("Отклонить с\u{00A0}причиной…"), systemImage: "text.bubble", action: refuse)
                    } label: { Image(systemName: "ellipsis").font(.system(size: 16 * Metrics.scale, weight: .semibold)).foregroundStyle(Color.text1).frame(minWidth: 44, minHeight: 44).contentShape(.rect) }
                        .menuStyleQuiet().tint(.text1).accessibilityLabel(L("Ещё: \(request.title.title)"))
                } else {
                    Button(L("Отменить заявку")) { run { await app.cancel(request) } }.buttonStyle(TextButtonStyle(quiet: true))
                }
            }
            .disabled(busy).fixedSize()
        }
    }
    private func run(_ work: @escaping () async -> Void) {
        busy = true
        Task { await work(); busy = false }
    }
}
