import SwiftUI

/// Свои полки человека: одни и те же в разделе, на главной и в настройках.
@MainActor @Observable
final class OwnShelves {
    /// nil — ещё не спрашивали или сервер их не знает
    private(set) var list: [OwnShelf]?
    /// Сервер без своих полок: точного отбора у него тоже нет
    private(set) var old = false

    func clear() { (list, old) = (nil, false) }
    func refresh(_ app: AppModel) async {
        guard let api = app.api else { return }
        do {
            let all: [OwnShelf] = try await api.get("/api/shelves")
            (list, old) = (all, false)
        } catch let e as APIError where e.isNotFound { (list, old) = (nil, true) } catch {}
    }
    func edit(_ app: AppModel, _ s: OwnShelf, _ body: [String: JSONBody.Value], done: String) async -> Bool {
        await app.act(done) { try await $0.call("PATCH", "/api/shelves/\(s.id)", JSONBody(body)) }
    }
    /// Порядок виден сразу, а при сбое возвращается прежний
    func order(_ app: AppModel, _ all: [OwnShelf]) async {
        let was = list
        list = all
        if !(await app.act(nil) { try await $0.call("PUT", "/api/shelves/order", JSONBody(["ids": .strings(all.map(\.id))])) }) { list = was }
    }
}

#if !os(tvOS)
/// Отбор на экране можно оставить полкой, а у открытой своей полки — поправить.
struct SaveShelf: View {
    let section: Scope
    let filter: CatalogFilter
    let name: String
    @State var opened: String?
    @Environment(AppModel.self) private var app
    @State private var naming = false

    var body: some View {
        let shelf = app.shelves.list?.first { $0.id == opened }
        Group {
            if let shelf {
                if shelf.filter != filter {
                    Menu {
                        Button(L("Изменить полку «\(shelf.title)»"), systemImage: "checkmark") {
                            Task { _ = await app.shelves.edit(app, shelf, ["query": .string(filter.text)], done: L("Полка «\(shelf.title)» изменена")) }
                        }
                        Button(L("Новая полка"), systemImage: "bookmark") { naming = true }
                    } label: { label(L("Сохранить")) }.menuStyleQuiet().tint(.text1)
                }
            } else { Button { naming = true } label: { label(L("Полка")) }.buttonStyle(PlainPress()).accessibilityLabel(L("Сохранить как полку")) }
        }
        .sheet(isPresented: $naming) { ShelfForm(draft: (section, filter, name)) { opened = $0.id } }
    }
    private func label(_ text: String) -> some View {
        HStack(spacing: 7) { Image(systemName: "bookmark").imageScale(.small); Text(text) }
            .font(.onest(14, .semibold, relativeTo: .subheadline)).foregroundStyle(Color.text1).frame(minHeight: 44).contentShape(.rect)
    }
}

/// Название полки: новой — из отбора, своей — другое.
private struct ShelfForm: View {
    var shelf: OwnShelf?
    var draft: (section: Scope, filter: CatalogFilter, name: String)?
    var saved: (OwnShelf) -> Void = { _ in }
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var title: String
    @State private var home: Bool
    @State private var busy = false
    @FocusState private var typing: Bool

    init(shelf: OwnShelf? = nil, draft: (Scope, CatalogFilter, String)? = nil, saved: @escaping (OwnShelf) -> Void = { _ in }) {
        (self.shelf, self.draft, self.saved) = (shelf, draft, saved)
        _title = State(initialValue: shelf?.title ?? String(draft?.2.prefix(60) ?? ""))
        _home = State(initialValue: shelf?.home ?? false)
    }
    private var clean: String { title.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        Panel(title: shelf == nil ? L("Своя полка") : L("Переименовать"), tall: false) {
            VStack(alignment: .leading, spacing: 20) {
                InputField(label: L("Название полки"), text: $title, limit: 60).focused($typing).onSubmit(save)
                Toggle(L("Показывать и\u{00A0}на\u{00A0}главной"), isOn: $home).font(.onest(15)).tint(.amber).frame(minHeight: 44)
                Button(L("Сохранить"), action: save).buttonStyle(PlayButtonStyle(wide: true)).disabled(busy || clean.isEmpty)
            }
        }
        .onAppear { typing = shelf != nil }
    }
    private func save() {
        guard !clean.isEmpty, !busy, let api = app.api else { return }
        busy = true
        var b: [String: JSONBody.Value] = ["title": .string(clean), "home": .bool(home)]
        if let draft { b.merge(["section": .string(draft.section.rawValue), "source": .string(draft.filter.source.rawValue), "query": .string(draft.filter.text)]) { $1 } }
        let body = JSONBody(b)
        Task {
            defer { busy = false }
            do {
                let s: OwnShelf = if let shelf { try await api.send("PATCH", "/api/shelves/\(shelf.id)", body) } else { try await api.send("POST", "/api/shelves", body) }
                await app.shelves.refresh(app)
                app.say(L("Полка «\(s.title)» сохранена"))
                app.touch()
                dismiss()
                saved(s)
            } catch { app.handle(error) }
        }
    }
}

/// Что можно сделать со своей полкой.
struct OwnShelfMenu: View {
    let shelf: OwnShelf
    /// Уже на странице этой полки или в списке всех
    var here = false
    var removed: () -> Void = {}
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var renaming = false
    @State private var removing = false

    var body: some View {
        Menu {
            if !here { Button(L("Изменить отбор"), systemImage: "slider.horizontal.3") { open(.own(shelf)) } }
            Button(L("Переименовать"), systemImage: "pencil") { renaming = true }
            Button(shelf.home ? L("Убрать с\u{00A0}главной") : L("Показать на\u{00A0}главной"), systemImage: "house") {
                Task { _ = await app.shelves.edit(app, shelf, ["home": .bool(!shelf.home)], done: shelf.home ? L("Полки «\(shelf.title)» на\u{00A0}главной больше нет") : L("Полка «\(shelf.title)» теперь и\u{00A0}на\u{00A0}главной")) }
            }
            if !here { Button(L("Все мои полки"), systemImage: "list.bullet") { open(.shelves) } }
            Divider()
            Button(L("Удалить полку"), systemImage: "trash", role: .destructive) { removing = true }
        } label: { Image(systemName: "ellipsis").foregroundStyle(Color.text2).frame(width: 44, height: 44).contentShape(.rect) }
            .menuStyleQuiet().tint(.text1).accessibilityLabel(L("Действия с\u{00A0}полкой «\(shelf.title)»"))
            .sheet(isPresented: $renaming) { ShelfForm(shelf: shelf) }
            .confirmationDialog(L("Удалить полку «\(shelf.title)»?"), isPresented: $removing, titleVisibility: .visible) {
                Button(L("Удалить"), role: .destructive) { Task { if await app.act(nil, { [shelf] in try await $0.call("DELETE", "/api/shelves/\(shelf.id)") }) { removed() } } }
                Button(L("Оставить"), role: .cancel) {}
            } message: { Text(L("Сами фильмы и\u{00A0}сериалы останутся на\u{00A0}месте.")) }
    }
}

/// Все свои полки: порядок — перетаскиванием. Новую заводят в каталоге, здесь об этом и сказано.
struct ShelvesScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open

    var body: some View {
        let all = app.shelves.list ?? []
        List {
            Section {
                ForEach(all) { s in
                    HStack(spacing: 12) {
                        Image(systemName: "line.3.horizontal").foregroundStyle(Color.text4).accessibilityHidden(true)
                        Button { open(.own(s)) } label: {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(s.title).font(.onest(15, .medium)).foregroundStyle(Color.text1)
                                Text(note(s)).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                            }
                            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading).contentShape(.rect)
                        }
                        .buttonStyle(PlainPress())
                        OwnShelfMenu(shelf: s, here: true)
                    }
                    .listRowBackground(Color.clear).listRowSeparatorTint(Color.hair)
                }
                .onMove { from, to in
                    var next = all
                    next.move(fromOffsets: from, toOffset: to)
                    Task { await app.shelves.order(app, next) }
                }
            } footer: {
                Text(L("Новая полка — это сохранённый отбор из\u{00A0}каталога"))
                    .font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3).padding(.top, 8).listRowSeparator(.hidden)
            }
        }
        .listStyle(.plain).scrollContentBackground(.hidden).frame(maxWidth: 760).frame(maxWidth: .infinity).background(Color.page)
        .navigationTitle(L("Мои полки"))
        #if os(iOS) || os(visionOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .task(id: app.revision) { await app.shelves.refresh(app) }
    }
    private func note(_ s: OwnShelf) -> String {
        ([s.section.name] + (s.source == .server ? [L("на\u{00A0}сервере")] : []) + (s.home ? [L("на\u{00A0}главной")] : [])).joined(separator: " · ")
    }
}
#endif

/// Своя полка целиком: её отбор можно тут же поменять.
struct OwnShelfScreen: View {
    let shelf: OwnShelf
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    private var now: OwnShelf { app.shelves.list?.first { $0.id == shelf.id } ?? shelf }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16 * Metrics.scale) {
                #if os(tvOS)
                Text(now.title).font(.onest(28, .bold)).foregroundStyle(Color.text1).padding(.horizontal, Metrics.pad)
                #endif
                if shelf.source == .server { LibraryCatalog(scope: shelf.section, shelf: shelf) } else { ExploreCatalog(id: "all", scope: shelf.section, shelf: shelf) }
            }
            .padding(.vertical, 16)
        }
        .background(Color.page)
        .tvEdges()
        #if !os(tvOS)
        .navigationTitle(now.title)
        .toolbar { ToolbarItem(placement: .primaryAction) { OwnShelfMenu(shelf: now, here: true) { dismiss() } } }
        #endif
    }
}
