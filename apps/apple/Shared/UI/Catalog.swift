import SwiftUI

/// Кусок списка: что показать и где продолжение.
struct Chunk<Item: Sendable>: Sendable { var items: [Item]; var next: String?; var title: String?; var found: Found? }
struct PageSource<Item: Sendable> {
    let key: KeyPath<Item, String>
    let page: (APIClient, String?) async throws -> Chunk<Item>
}

@MainActor @Observable
final class Pager<Item: Sendable> {
    /// revision — тот же список, но отметки в нём могли измениться
    struct Token: Hashable { var query: String; var revision = 0 }
    private(set) var items: [Item] = []
    private(set) var next: String?
    private(set) var title: String?
    private(set) var found: Found?
    private(set) var error: String?
    private(set) var loaded = false
    /// Прежний список ещё на экране, новый загружается
    private(set) var stale = false
    /// Страница бывает из пары тайтлов: набираем на экран, иначе пульту некуда идти вниз
    private static var screen: Int { 24 }
    private var token: Token?
    private var busy = false
    private var run = 0

    /// Возврат на экран ничего не перезагружает, а обновление отметок сохраняет длину списка: место и фокус остаются.
    func load(_ app: AppModel, _ t: Token, _ source: PageSource<Item>) async {
        guard t != token else { return }
        run += 1
        stale = t.query != token?.query
        await fetch(app, source, reset: t, goal: stale ? Self.screen : items.count)
    }
    func more(_ app: AppModel, _ source: PageSource<Item>) async {
        guard next != nil, !busy else { return }
        await fetch(app, source, reset: nil, goal: items.count + 12)
    }

    private func fetch(_ app: AppModel, _ source: PageSource<Item>, reset: Token?, goal: Int) async {
        guard let api = app.api else { return }
        let own = run
        busy = true
        error = nil
        defer { if own == run { busy = false; stale = false } }
        var all = reset == nil ? items : [], at = reset == nil ? next : nil, empty = 0
        // Чужая база сдвигается между страницами: тайтл приходит дважды, а страница бывает пустой посередине
        var known = Set(all.map { $0[keyPath: source.key] })
        do {
            repeat {
                let p = try await source.page(api, at)
                guard own == run else { return }
                if at == nil { found = p.found }
                let fresh = p.items.filter { known.insert($0[keyPath: source.key]).inserted }
                all += fresh
                at = p.next
                title = p.title
                empty = fresh.isEmpty ? empty + 1 : 0
                if empty == 6 { at = nil }
            } while all.count < goal && at != nil
            items = all
            next = at
            loaded = true
            if let reset { token = reset }
        } catch is CancellationError {} catch {
            guard own == run else { return }
            if reset != nil { items = []; next = nil; token = nil; loaded = false }
            self.error = error.localizedDescription
            if error as? APIError == .unauthorized { app.handle(error) }
        }
    }
}

struct PagedGrid<Item: Sendable, Cell: View, Empty: View>: View {
    let token: Pager<Item>.Token
    let source: PageSource<Item>
    var onTitle: (String) -> Void = { _ in }
    var onFound: (Found?) -> Void = { _ in }
    @ViewBuilder let cell: (Item, CGFloat) -> Cell
    @ViewBuilder let empty: Empty
    @Environment(AppModel.self) private var app
    @State private var pager = Pager<Item>()

    var body: some View {
        Group {
            if pager.items.isEmpty, let e = pager.error {
                MessageView(symbol: "wifi.exclamationmark", title: L("Не загрузилось"), text: e, action: (L("Повторить"), { Task { await pager.load(app, token, source) } }))
            } else if !pager.loaded {
                LoadingView().frame(minHeight: 300)
            } else if pager.items.isEmpty { empty } else {
                PosterGrid {
                    Section {
                        ForEach(pager.items, id: source.key) { item in
                            GridCell { cell(item, $0) }
                                .onAppear { if item[keyPath: source.key] == pager.items.suffix(12).first?[keyPath: source.key] { more() } }
                        }
                    } footer: { footer }
                }
                .padding(.horizontal, Metrics.pad)
                .opacity(pager.stale ? 0.4 : 1).animation(.easeOut(duration: 0.18), value: pager.stale)
            }
        }
        .task(id: token) { await pager.load(app, token, source) }
        .onChange(of: pager.title) { if let t = $1 { onTitle(t) } }
        .onChange(of: pager.found) { onFound($1) }
    }

    @ViewBuilder private var footer: some View {
        if let e = pager.error {
            HStack(spacing: 14 * Metrics.scale) {
                Text(e).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text3)
                Button(L("Повторить"), action: more).buttonStyle(GhostButtonStyle(compact: true))
            }
        } else if let next = pager.next {
            // После короткой страницы конец всё ещё на виду: у новой страницы новый конец, и он попросит следующую
            ProgressView().frame(maxWidth: .infinity, minHeight: 60).id(next).onAppear(perform: more)
        }
    }
    private func more() { Task { await pager.more(app, source) } }
}

/// Сетка постеров. Размер — по ширине окна, а не по устройству: у iPhone Duo и окна iPad она меняется на ходу
struct PosterGrid<Content: View>: View {
    @ViewBuilder let content: Content
    #if os(iOS) || os(visionOS)
    @Environment(\.horizontalSizeClass) private var hSize
    private var columns: [GridItem] { [GridItem(.adaptive(minimum: hSize == .regular ? 140 : 104, maximum: 200), spacing: Metrics.gap, alignment: .top)] }
    #else
    private var columns: [GridItem] { [GridItem(.adaptive(minimum: Metrics.poster, maximum: Metrics.poster), spacing: Metrics.gap * (Metrics.scale > 1 ? 1 : 1.6), alignment: .top)] }
    #endif
    var body: some View { LazyVGrid(columns: columns, alignment: .leading, spacing: 24 * Metrics.scale) { content } }
}

/// На iPhone и iPad постер растягивается по колонке, на остальных ширина постоянная.
struct GridCell<Content: View>: View {
    @ViewBuilder let content: (CGFloat) -> Content
    #if os(iOS) || os(visionOS)
    @State private var width: CGFloat = 110
    var body: some View {
        content(width).frame(maxWidth: .infinity, alignment: .leading)
            .background { Color.clear.onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 } }
    }
    #else
    var body: some View { content(Metrics.poster) }
    #endif
}

/// Тайтлы сервера по запросу GET /api/titles.
struct TitleGrid: View {
    let query: String
    static var nothing: (symbol: String, title: String, text: String) { ("film.stack", L("Здесь пока пусто"), L("Когда на сервере появятся видео, они окажутся здесь")) }
    var empty = Self.nothing
    var onFound: (Found?) -> Void = { _ in }
    /// Отбор, из-за которого может быть пусто
    var filter: CatalogFilter?
    @Environment(AppModel.self) private var app
    var body: some View {
        PagedGrid(token: .init(query: query, revision: app.revision), source: PageSource(key: \.id) { [query] api, at in
            let p: Page<TitleCard> = try await api.get("/api/titles?\(query)", ["cursor": at, "limit": "60"])
            return Chunk(items: p.items, next: p.nextCursor, found: p.total.map { Found(n: $0, exact: true) })
        }, onFound: onFound) { PosterCard(card: $0, width: $1) } empty: {
            if let filter, !filter.isEmpty { NothingFound(filtered: true) } else { MessageView(symbol: empty.symbol, title: empty.title, text: empty.text) }
        }
    }
}

/// Раздел «Фильмы», «Сериалы», «Аниме»: всё кино, рядом — только то, что на сервере.
struct SectionScreen: View {
    let scope: Scope
    /// Раздел внутри чужой прокрутки: как вернуть её наверх
    var toTop: (() -> Void)?
    @Environment(AppModel.self) private var app
    @State private var explore = Loader<Explore>()
    @State private var mine = Loader<[MyShow]>()
    @State private var own = Loader<[OwnRow]>()
    @State private var late = false
    @State private var server = false
    @State private var dubs = Loader<MyDubs>()
    @State private var choosing = false
    @State private var filtered = false

    /// Без ключа TMDB показать нечего, кроме своего
    private var closed: Bool { explore.value.map { !$0.enabled && $0.shelves.isEmpty } ?? false }
    /// Без внешнего каталога и своих полок фильтры и так сразу под шапкой: строка стояла бы пустой
    private var headed: Bool {
        #if os(tvOS)
        true
        #else
        !closed || own.value?.contains { $0.shelf.source == .server && !$0.isEmpty } == true
        #endif
    }
    /// Полки и каталог появляются вместе: иначе полки сдвинули бы то, на что уже смотрят
    private var ready: Bool { explore.settled && (own.settled || late) && (scope != .series || mine.settled) }

    var body: some View {
        Group {
            if let toTop { content(toTop) } else {
                ScrollViewReader { p in
                    ScrollView { content { p.scrollTo("top", anchor: .top) }.padding(.top, Metrics.scale > 1 ? 0 : 12).padding(.bottom, 40).id("top") }
                        .background(Color.page)
                        .tvEdges()
                }
                #if !os(tvOS)
                .navigationTitle(scope.name)
                #endif
            }
        }
        .task(id: app.revision) {
            async let wide: Void = explore.load(app) { [scope] in try await Explore.fetch($0, scope) }
            async let rows: Void = own.load(app) { [scope] in try await OwnRow.fetch($0, on: scope.rawValue) }
            let timer = Task { try? await Task.sleep(for: .seconds(1.5)); late = true }
            if scope == .series { await mine.load(app) { [scope] in try await MyShowsRow.fetch($0, scope) } }
            _ = await (wide, rows)
            timer.cancel()
        }
        .task { if scope == .anime { await dubs.load(app) { try await $0.get("/api/anime/dubs") } } }
    }

    private func content(_ toTop: @escaping () -> Void) -> some View {
        // Отобранное встаёт сразу под шапку, на место полок
        let onFilter = { (on: Bool) in
            #if !os(tvOS)
            filtered = on
            toTop()
            #endif
        }
        return VStack(alignment: .leading, spacing: (Metrics.scale > 1 ? 34 : 28)) {
            if headed {
                HStack(spacing: 20 * Metrics.scale) {
                    #if os(tvOS)
                    Text(scope.name).font(.onest(28, .bold)).foregroundStyle(Color.text1)
                    #endif
                    if explore.settled, !closed {
                        HStack(spacing: 4 * Metrics.scale) { choice(L("Всё"), false); choice(L("На\u{00A0}сервере"), true) }
                    }
                    Spacer(minLength: 0)
                    #if os(tvOS)
                    if scope == .anime { DubsButton() }
                    #endif
                    #if !os(tvOS)
                    // Сам каталог ниже полок, а отобрать можно не листая до него
                    if ready, !app.shelves.old, !filtered {
                        Button { choosing = true } label: { Image(systemName: "slider.horizontal.3").foregroundStyle(Color.text1).frame(width: 44, height: 44).contentShape(.rect) }
                            .buttonStyle(PlainPress()).accessibilityLabel(L("Подобрать по\u{00A0}фильтрам"))
                    }
                    #endif
                }
                .padding(.horizontal, Metrics.pad)
                #if os(tvOS)
                .focusSection()
                #endif
            }
            ExploreNote(closed: explore.value?.enabled == false)
            if let s = dubs.value?.suggest, !filtered { DubAsk(mine: dubs, studio: s) }
            // Полки и каталог появляются вместе: иначе полки сдвинули бы то, на что уже смотрят
            if scope == .series, !server, !filtered, ready { MyShowsRow(shows: mine.value ?? []) }
            if !ready { LoadingView().frame(minHeight: 400) } else if closed || server {
                if !filtered { RowsView(rows: HomeRow.mix(nil, nil, own.value?.filter { $0.shelf.source == .server }), scope: scope) }
                LibraryCatalog(scope: scope, choosing: $choosing, onFilter: onFilter)
            } else {
                if !filtered { RowsView(rows: HomeRow.mix(explore.value, nil, own.value), scope: scope) }
                VStack(alignment: .leading, spacing: 12 * Metrics.scale) {
                    if !filtered { ShelfHeader(title: L("Весь каталог")) }
                    ExploreCatalog(id: "all", scope: scope, choosing: $choosing, onFilter: onFilter)
                }
            }
        }
    }

    private func choice(_ name: String, _ value: Bool) -> some View {
        Button { (server, filtered) = (value, false) } label: { ChoiceLabel(text: name, on: server == value) }
        #if os(tvOS)
            .buttonStyle(GhostButtonStyle(compact: true))
        #else
            .buttonStyle(PlainPress())
        #endif
            .accessibilityAddTraits(server == value ? .isSelected : [])
    }
}

/// Один из двух-трёх видов: выбранный светлый, как и любая выбранная метка.
struct ChoiceLabel: View {
    let text: String
    let on: Bool
    var body: some View {
        #if os(tvOS)
        HStack(spacing: 12) { if on { Image(systemName: "checkmark").imageScale(.small) }; Text(text) }
        #else
        Text(text).font(.onest(14, .medium, relativeTo: .subheadline)).foregroundStyle(on ? Color.black : .text2)
            .padding(.horizontal, 14).frame(minHeight: 34).background(on ? Color.text1 : .clear, in: .capsule).frame(minHeight: 44).contentShape(.capsule)
        #endif
    }
}

/// То, что лежит на сервере.
struct LibraryCatalog: View {
    let scope: Scope
    var shelf: OwnShelf?
    var choosing: Binding<Bool>?
    var onFilter: (Bool) -> Void = { _ in }
    @Environment(AppModel.self) private var app
    @State private var filter: CatalogFilter
    @State private var fields = Loader<CatalogFields>()
    @State private var found: Found?
    @State private var sheet = false

    init(scope: Scope, shelf: OwnShelf? = nil, choosing: Binding<Bool>? = nil, onFilter: @escaping (Bool) -> Void = { _ in }) {
        (self.scope, self.shelf, self.choosing, self.onFilter) = (scope, shelf, choosing, onFilter)
        _filter = State(initialValue: shelf?.filter ?? CatalogFilter(.server))
    }

    private var base: String {
        switch scope { case .movies: "kind=movie&anime=false"; case .series: "kind=series&anime=false"; case .anime: "anime=true"; case .all: "" }
    }
    private var query: String {
        var p = filter.query(old: app.shelves.old)
        p["sort"] = filter.sort ?? "added"
        p["order"] = filter.order ?? (filter.sort == "title" ? "asc" : "desc")
        return "\(base)&\(CatalogFilter.text(p))"
    }
    private var fresh: CatalogFields {
        var f = fields.value ?? CatalogFields()
        if app.shelves.old { f.dubbed = false }
        return f
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 16 * Metrics.scale) {
            FilterHead(filter: $filter, fields: fresh, sorts: [("title", L("По названию")), ("year", L("По году")), ("rating", L("По оценке"))], usual: L("Сначала новые"), found: found,
                       section: scope == .all ? nil : scope, shelf: shelf, choosing: choosing ?? $sheet)
            TitleGrid(query: query, onFound: { found = $0 }, filter: filter)
        }
        .task { if fields.value == nil { await fields.load(app) { [scope, base] in try await .library($0, scope, base: base) } } }
        .onChange(of: filter.isEmpty) { onFilter(!$1) }
    }
}

// MARK: Фильтры

struct FilterBar<Content: View>: View {
    @ViewBuilder let content: Content
    var body: some View {
        #if os(tvOS)
        ScrollView(.horizontal) { HStack(spacing: 18) { content }.padding(.horizontal, Metrics.pad) }.scrollIndicators(.hidden).scrollClipDisabled().focusSection()
        #else
        // На телефоне фильтры не помещаются в ширину
        ScrollView(.horizontal) { HStack(spacing: 8) { content }.menuStyleQuiet().padding(.horizontal, Metrics.pad) }.scrollIndicators(.hidden)
        #endif
    }
}

/// any — подпись «не выбрано»; без неё что-нибудь выбрано всегда.
struct FilterMenu<V: Hashable>: View {
    let name: String
    var any: String?
    let options: [(V, String)]
    @Binding var value: V?
    /// Порядок — не фильтр: выбранный не подсвечивается
    var quiet = false
    /// Подпись вместо выбранного: когда выбрано не одно
    var label: String?
    var body: some View {
        let shown = label ?? options.first { $0.0 == value }?.1 ?? any ?? name
        Menu {
            Picker(name, selection: $value) {
                if let any { Text(any).tag(V?.none) }
                ForEach(options, id: \.0) { Text($0.1).tag(V?.some($0.0)) }
            }
        } label: { FilterLabel(text: shown, active: (value != nil || label != nil) && !quiet) }
            .accessibilityLabel(name).accessibilityValue(shown)
    }
}

struct FilterLabel: View {
    let text: String
    var active = false
    var body: some View {
        HStack(spacing: 6 * Metrics.scale) {
            Text(text).lineLimit(1)
            Image(systemName: "chevron.down").imageScale(.small).opacity(0.5)
        }
        .font(.onest(14, .medium, relativeTo: .subheadline))
        #if os(tvOS)
        .fixedSize()
        #else
        .foregroundStyle(active ? Color.black : .text1)
        .padding(.horizontal, 14).frame(minHeight: 36).background(active ? Color.text1 : .fill1, in: .capsule).frame(minHeight: 44).contentShape(.capsule)
        #endif
    }
}

extension View {
    /// Поля экрана на телевизоре — свои: системные добавились бы к ним и съели колонку
    @ViewBuilder func tvEdges() -> some View {
        #if os(tvOS)
        scrollClipDisabled().ignoresSafeArea(edges: .horizontal)
        #else
        self
        #endif
    }
    @ViewBuilder func menuStyleQuiet() -> some View {
        #if os(macOS)
        menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden).fixedSize(horizontal: false, vertical: true)
        #elseif os(visionOS)
        // Своя подложка у метки уже есть: вторая, системная, лишняя
        menuStyle(.button).buttonStyle(PlainPress())
        #else
        self
        #endif
    }
}

struct ListScreen: View {
    let title: String
    let query: String
    var body: some View {
        ScrollView {
            #if os(tvOS)
            Text(title).font(.onest(28, .bold)).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, Metrics.pad)
            #endif
            TitleGrid(query: query).padding(.vertical, 16)
        }
        .background(Color.page)
        .tvEdges()
        #if !os(tvOS)
        .navigationTitle(title)
        #endif
    }
}

struct PersonScreen: View {
    let id: String
    let name: String
    @Environment(AppModel.self) private var app
    @State private var loader = Loader<PersonDetail>()
    var body: some View {
        Loadable(loader: loader, retry: { Task { await load() } }) { p in
            ScrollView {
                VStack(alignment: .leading, spacing: 24 * Metrics.scale) {
                    HStack(alignment: .top, spacing: 20 * Metrics.scale) {
                        RemoteImage(path: p.photo, width: 120 * Metrics.scale).frame(width: 120 * Metrics.scale, height: 120 * Metrics.scale).clipShape(.circle)
                        VStack(alignment: .leading, spacing: 8) {
                            Text(p.name).font(.onest(28, .bold, relativeTo: .title)).foregroundStyle(Color.text1)
                            if let b = p.bio { Text(b).font(.onest(15)).foregroundStyle(Color.text2).lineLimit(8) }
                        }
                    }
                    .padding(.horizontal, Metrics.pad)
                    ShelfHeader(title: L("На сервере"))
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: Metrics.poster), spacing: Metrics.gap, alignment: .top)], alignment: .leading, spacing: 24) {
                        ForEach(p.titles) { PosterCard(card: $0) }
                    }
                    .padding(.horizontal, Metrics.pad)
                }
                .padding(.vertical, 24)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.page)
        #if !os(tvOS)
        .navigationTitle(loader.value?.name ?? name)
        #endif
        .task { await load() }
    }
    private func load() async { await loader.load(app) { [id] in try await $0.get("/api/people/\(id)") } }
}

struct SearchScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var text = ""
    @State private var loader = Loader<SearchResult>()
    @State private var genres = Loader<[Genre]>()

    private var clean: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        ScrollView {
            if clean.isEmpty { browse } else if let r = loader.value {
                if !r.isEmpty { results(r) }
                DiscoverSection(query: clean, alone: r.isEmpty).id(clean).padding(.top, r.isEmpty ? 20 : 8).padding(.bottom, 20)
            } else if let e = loader.error {
                MessageView(symbol: "wifi.exclamationmark", title: L("Поиск не ответил"), text: e).padding(.top, 60)
            } else { LoadingView().padding(.top, 80) }
        }
        .background(Color.page)
        .searchable(text: $text, prompt: L("Фильм, сериал, актёр"))
        #if !os(tvOS)
        .navigationTitle(L("Поиск"))
        #endif
        .task(id: clean) {
            guard !clean.isEmpty else { return }
            // Короткая пауза, чтобы не спрашивать сервер на каждую букву
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
            await loader.load(app) { [clean] in try await $0.get("/api/search", ["q": clean]) }
        }
        .task { await genres.load(app) { try await $0.get("/api/genres") } }
        #if DEBUG
        .onAppear { if let q = UserDefaults.standard.string(forKey: "q"), text.isEmpty { text = q } }
        #endif
    }

    private var browse: some View {
        VStack(alignment: .leading, spacing: 14 * Metrics.scale) {
            if let g = genres.value, !g.isEmpty {
                ShelfHeader(title: L("Жанры"))
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 150 * Metrics.scale), spacing: 10 * Metrics.scale)], spacing: 10 * Metrics.scale) {
                    ForEach(g) { genre in
                        Button {
                            open(.list(title: genre.name, query: "genre=\(genre.name.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? "")&sort=rating&order=desc"))
                        } label: {
                            HStack { Text(genre.name); Spacer(); Text(String(genre.count)).foregroundStyle(Color.text3) }
                        }
                        .buttonStyle(GhostButtonStyle(wide: true))
                    }
                }
                .padding(.horizontal, Metrics.pad)
            }
        }
        .padding(.vertical, 20)
    }

    private func results(_ r: SearchResult) -> some View {
        VStack(alignment: .leading, spacing: 28 * Metrics.scale) {
            if !r.titles.isEmpty {
                VStack(alignment: .leading, spacing: 12) {
                    ShelfHeader(title: L("Фильмы и сериалы"))
                    ShelfRow { ForEach(r.titles) { PosterCard(card: $0) } }
                }
            }
            if !r.episodes.isEmpty {
                VStack(alignment: .leading, spacing: 12) {
                    ShelfHeader(title: L("Серии"))
                    ShelfRow {
                        ForEach(r.episodes) { f in
                            MediaCard(image: f.episode.still, width: Metrics.still, aspect: 16 / 9, title: app.safe(f.episode).title ?? L("\(f.episode.number) серия"),
                                      sub: L("\(f.titleName) · \(f.episode.season) сезон, \(f.episode.number) серия"), veiled: app.hides(f.episode),
                                      action: { app.play(PlaybackRequest(titleId: f.titleId, episodeId: f.episode.id)) }) { EmptyView() }
                        }
                    }
                }
            }
            if !r.people.isEmpty {
                VStack(alignment: .leading, spacing: 12) {
                    ShelfHeader(title: L("Люди"))
                    ShelfRow { ForEach(r.people) { PersonView(person: $0) } }
                }
            }
        }
        .padding(.vertical, 20)
    }
}
