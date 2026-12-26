import SwiftUI

/// Главная из двух половин: всё кино и своё.
@MainActor @Observable
final class HomeModel {
    private let home = Loader<Home>()
    private let explore = Loader<Explore>()
    private let own = Loader<[OwnRow]>()
    private var late = false

    /// Половины появляются вместе, но отставшую долго не ждём: одна не должна прятать другую
    var ready: Bool { (home.settled && explore.settled && own.settled) || (late && (home.value != nil || explore.value != nil)) }
    var slides: [Slide] { Slide.all(explore.value, home.value) }
    var rows: [HomeRow] { HomeRow.mix(explore.value, home.value, own.value) }
    var error: String? { home.error }
    var recap: RecapInvite? { home.value?.recap }
    /// Без ключа TMDB витрина неполная
    var closed: Bool { explore.value?.enabled == false }

    func load(_ app: AppModel) async {
        async let mine: Void = home.load(app) { try await $0.get("/api/home") }
        async let wide: Void = explore.load(app) { try await Explore.fetch($0, .all) }
        async let shelves: Void = own.load(app) { try await OwnRow.fetch($0, on: "home") }
        let timer = Task { try? await Task.sleep(for: .seconds(2.5)); late = true }
        _ = await (mine, wide, shelves)
        timer.cancel()
    }
}

extension Explore {
    static func fetch(_ api: APIClient, _ scope: Scope) async throws -> Explore {
        do { return try await api.get("/api/explore", ["section": scope.rawValue]) } catch let e as APIError where e.isNotFound {
            // Старый сервер показывает только своё
            return Explore(enabled: false, spotlight: [], shelves: [], brands: [])
        }
    }
}

/// Сказать о ключе есть смысл только тому, кто может его добавить.
struct ExploreNote: View {
    let closed: Bool
    @Environment(AppModel.self) private var app
    @Environment(\.openURL) private var openURL
    var body: some View {
        if closed, let me = app.me, me.roles.contains(.admin), me.has(\.catalogs) {
            VStack(alignment: .leading, spacing: 0) {
                Text(L("Без ключа TMDB здесь видно не\u{00A0}всё кино."))
                #if os(tvOS)
                Text(L("Добавьте его в\u{00A0}админке на\u{00A0}сайте"))
                #else
                if let url = app.api?.resolve("/admin/system") {
                    Button(L("Добавить ключ")) { openURL(url) }.buttonStyle(PlainPress()).foregroundStyle(Color.text1).frame(minHeight: 44)
                }
                #endif
            }
            .font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text3).padding(.horizontal, Metrics.pad)
        }
    }
}

struct EmptyHome: View {
    let model: HomeModel
    var body: some View {
        VStack(spacing: 0) {
            MessageView(symbol: "film.stack", title: L("В зале пока пусто"), text: L("Добавьте папку с видео в настройках сервера на сайте — после сканирования всё появится здесь"))
            ExploreNote(closed: model.closed).padding(.bottom, 40)
        }
    }
}

// MARK: Полки

struct RowsView: View {
    let rows: [HomeRow]
    var scope = Scope.all
    var onFocus: BackdropFocus?
    @Environment(\.open) private var open

    /// Первая полка тайтлов — кадрами, остальные — постерами: ряды не сливаются в одинаковую стену
    private var stillId: String? {
        rows.first { switch $0 { case .explore, .own: true; case .mine(let s): !s.isContinue; case .brands, .sagas: false } }?.id
    }

    var body: some View {
        ForEach(rows) { row in
            let still = row.id == stillId, width = still ? Metrics.still : Metrics.poster
            switch row {
            case .mine(let s):
                shelf(s.title, s.reason, all: s.query.map { .list(title: s.title, query: $0) }, still: still || s.isContinue) {
                    switch s.items {
                    case .resume(let items): ForEach(items) { ContinueCard(item: $0, onFocus: onFocus) }
                    case .titles(let items): ForEach(items) { PosterCard(card: $0, width: width, still: still, onFocus: onFocus) }
                    }
                }
            case .explore(let s) where s.switches != nil: ChoiceShelf(shelf: s, scope: scope, onFocus: onFocus)
            case .explore(let s):
                shelf(s.title, s.reason, all: s.more ? .explore(s.id, title: s.title, scope: scope) : nil, still: still) {
                    ForEach(s.items, id: \.key) { DiscoverCard(item: $0, width: width, still: still, telling: s.id == "anime-season", onFocus: onFocus) }
                }
            case .own(let o):
                shelf(o.shelf.title, nil, all: .own(o.shelf), own: o.shelf, still: still) {
                    switch o.items {
                    case .titles(let items): ForEach(items) { PosterCard(card: $0, width: width, still: still, onFocus: onFocus) }
                    case .wide(let items): ForEach(items, id: \.key) { DiscoverCard(item: $0, width: width, still: still, onFocus: onFocus) }
                    }
                }
            case .brands(let items):
                shelf(L("Студии"), nil, all: nil, still: false) { ForEach(items) { BrandCard(brand: $0, scope: scope, onFocus: onFocus) } }
            case .sagas(let items):
                shelf(L("Саги"), nil, all: nil, still: true) { ForEach(items) { SagaCard(saga: $0, onFocus: onFocus) } }
            }
        }
    }

    private func shelf(_ title: String, _ reason: String?, all: Route?, own: OwnShelf? = nil, still: Bool, @ViewBuilder _ cards: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: Metrics.scale > 1 ? 0 : 12) {
            ShelfHeader(title: title, reason: reason, own: own, all: all.map { r in { open(r) } })
            ShelfRow {
                cards()
                #if os(tvOS)
                // Заголовок пультом не нажать: вся полка открывается последней карточкой
                if let all { AllCard(title: title, still: still) { open(all) } }
                #endif
            }
        }
    }
}

#if os(tvOS)
/// «Показать все» в конце ряда, размером с карточку.
struct AllCard: View {
    let title: String
    var still = false
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            Text(L("Показать все")).font(.onest(15, .semibold)).foregroundStyle(Color.text1)
                .frame(width: still ? Metrics.still : Metrics.poster, height: still ? Metrics.still * 9 / 16 : Metrics.poster * 1.5).background(Color.ink3)
        }
        .buttonStyle(.card).accessibilityLabel(L("\(title): показать все"))
    }
}
#endif

// MARK: Витрина

/// Кнопки кадра витрины: одно главное действие, остальные тихие.
struct SlideActions: View {
    let slide: Slide
    /// Телефон: главная во всю ширину, рядом только значки
    var compact = false
    #if os(tvOS)
    /// После листания пульт возвращается на главную кнопку
    @FocusState.Binding var focus: Bool
    #endif
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var busy = false

    private var listed: Bool { switch slide { case .mine(let s): app.inList(s.card); case .wide(let d): app.inList(d) } }
    private var main: (label: String, symbol: String, run: () -> Void)? {
        switch slide {
        case .mine(let s): (Format.play(s.target), "play.fill", { app.play(s.target) })
        case .wide(let d):
            if d.available, let id = d.titleId { (L("Смотреть"), "play.fill", { app.play(PlaybackRequest(titleId: id)) }) }
            else if app.me?.canFind == true { (L("Найти раздачу"), "magnifyingglass", { open(d, releases: true) }) }
            else { nil }
        }
    }
    private func info() {
        switch slide { case .mine(let s): open(.title(s.card.id, card: s.card)); case .wide(let d): open(d) }
    }

    var body: some View {
        let first = main ?? (L("Подробнее"), "info.circle", info)
        HStack(spacing: 10 * (Metrics.scale > 1 ? 2.4 : 1)) {
            Button(action: first.run) { Label(first.label, systemImage: first.symbol) }.buttonStyle(PlayButtonStyle(wide: compact))
            #if os(tvOS)
                .focused($focus)
            #endif
            if main != nil {
                Button(action: info) { if compact { Image(systemName: "info.circle") } else { Label(L("Подробнее"), systemImage: "info.circle") } }
                    .buttonStyle(GhostButtonStyle()).accessibilityLabel(L("Подробнее"))
            }
            Button { toggle() } label: {
                // Тайтл из витрины сначала заводится, это несколько секунд
                Image(systemName: listed ? "checkmark" : "plus").opacity(busy ? 0 : 1).overlay { if busy { ProgressView().tint(Color(white: 0.55)) } }
            }
            .buttonStyle(GhostButtonStyle()).accessibilityLabel(listed ? L("В списке") : L("В список")).accessibilityAddTraits(listed ? .isSelected : [])
        }
    }

    private func toggle() {
        guard !busy else { return }
        busy = true
        Task {
            switch slide {
            case .mine(let s): _ = await app.setInList(s.card.id, !listed)
            case .wide(let d): await app.toggleList(d)
            }
            busy = false
        }
    }
}

struct SlideText: View {
    let slide: Slide
    let size: CGFloat
    let logo: CGSize
    var body: some View {
        let c = slide.card
        TitleHeading(card: c, size: size, logo: logo)
        if let r = c.reason { Text(r).font(.onest(16)).lineLimit(2) } else if case .wide = slide, let o = c.overview {
            Text(o).font(.onest(15)).lineSpacing(3).foregroundStyle(Color.text2).lineLimit(2)
        }
        MetaLine(card: c)
        if case .mine(let s) = slide, s.target.state == .resume {
            HStack(spacing: 12 * Metrics.scale) {
                ProgressLine(value: s.target.progress).frame(width: 120 * Metrics.scale)
                Text(Format.left(s.target.leftMs)).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text2)
            }
        }
    }
}

struct SlideDots: View {
    let slides: [Slide]
    let current: String?
    var body: some View {
        HStack(spacing: 7 * Metrics.scale) {
            ForEach(slides) { s in
                Capsule().fill(Color.white.opacity(s.id == current ? 0.9 : 0.3)).frame(width: (s.id == current ? 16 : 6) * Metrics.scale, height: 6 * Metrics.scale)
            }
        }
        .animation(.easeOut(duration: 0.24), value: current)
        .accessibilityHidden(true)
    }
}

// MARK: Каталог

/// Полка целиком или всё от одной студии.
struct ExploreScreen: View {
    let id: String
    let title: String
    let scope: Scope
    @State private var found: String?
    private var name: String { title.isEmpty ? found ?? "" : title }
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16 * Metrics.scale) {
                #if os(tvOS)
                Text(name).font(.onest(28, .bold)).foregroundStyle(Color.text1).padding(.horizontal, Metrics.pad)
                #endif
                ExploreCatalog(id: id, scope: scope, onTitle: { found = $0 })
            }
            .padding(.vertical, 16)
        }
        .background(Color.page)
        .tvEdges()
        #if !os(tvOS)
        .navigationTitle(name)
        #endif
    }
}

struct ExploreCatalog: View {
    let id: String
    let scope: Scope
    var shelf: OwnShelf?
    var choosing: Binding<Bool>?
    /// Выбрано ли что-нибудь: над отобранным полкам раздела не место
    var onFilter: (Bool) -> Void = { _ in }
    var onTitle: (String) -> Void = { _ in }
    @Environment(AppModel.self) private var app
    @State private var filter: CatalogFilter
    @State private var fields = Loader<CatalogFields>()
    @State private var found: Found?
    @State private var sheet = false

    init(id: String, scope: Scope, shelf: OwnShelf? = nil, choosing: Binding<Bool>? = nil, onFilter: @escaping (Bool) -> Void = { _ in }, onTitle: @escaping (String) -> Void = { _ in }) {
        (self.id, self.scope, self.shelf, self.choosing, self.onFilter, self.onTitle) = (id, scope, shelf, choosing, onFilter, onTitle)
        _filter = State(initialValue: shelf?.filter ?? CatalogFilter(.all))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16 * Metrics.scale) {
            if !CatalogFilter.personal(id) {
                // У полки свой порядок, у каталога — сначала популярное
                FilterHead(filter: $filter, fields: fields.value ?? CatalogFields(), sorts: (id == "all" ? [] : [("popular", L("Сначала популярные"))]) + [("rating", L("По оценке")), ("new", L("Сначала новые"))],
                           usual: id == "all" ? L("Сначала популярные") : L("По умолчанию"), found: found, section: id == "all" && scope != .all ? scope : nil, shelf: shelf, choosing: choosing ?? $sheet)
                    .task { if fields.value == nil { await fields.load(app) { [scope, id] in try await .explore($0, scope, kinds: CatalogFilter.anyKind(id, scope)) } } }
            }
            PagedGrid(token: .init(query: "\(scope)/\(id)/\(query)"), source: source, onTitle: onTitle, onFound: { found = $0 }) {
                DiscoverCard(item: $0, width: $1, telling: id == "anime-season")
            } empty: { NothingFound(filtered: !filter.isEmpty) }
        }
        .onChange(of: filter.isEmpty) { onFilter(!$1) }
    }

    /// Собранное под человека сервер не фильтрует
    private var query: String { CatalogFilter.personal(id) ? "" : CatalogFilter.text(filter.query(old: app.shelves.old)) }
    private var source: PageSource<DiscoverItem> {
        PageSource(key: \.key) { [id, scope, query] api, at in
            let p: ExplorePage = try await api.get("/api/explore/\(id)?\(query)", ["section": scope.rawValue, "page": at ?? "1"])
            return Chunk(items: p.items, next: p.page < p.pages ? String(p.page + 1) : nil, title: p.title,
                         found: p.pages <= 1 ? Found(n: p.items.count, exact: true) : p.total.map { Found(n: $0, exact: false) })
        }
    }
}

/// «Сбросить» и сами метки — прямо над этим местом.
struct NothingFound: View {
    let filtered: Bool
    var body: some View {
        MessageView(symbol: "magnifyingglass", title: L("Ничего не нашлось"), text: filtered ? L("Уберите один из\u{00A0}фильтров: они действуют все вместе.") : nil)
    }
}
