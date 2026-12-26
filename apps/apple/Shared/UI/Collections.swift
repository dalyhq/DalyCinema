import SwiftUI

/// Своё: список «посмотреть потом» и подборки.
struct MyListScreen: View {
    private enum Part: String, CaseIterable { case list = "Список", collections = "Подборки" }
    @Environment(\.open) private var open
    @State private var part = Part.list
    @State private var creating = false

    var body: some View {
        ScrollView {
            VStack(spacing: 16 * Metrics.scale) {
                #if os(tvOS)
                HStack(spacing: 24) {
                    Text(L("Мой список")).font(.onest(28, .bold))
                    ForEach(Part.allCases, id: \.self) { p in
                        Button { part = p } label: { ChoiceLabel(text: p.rawValue.local, on: part == p) }.buttonStyle(GhostButtonStyle(compact: true)).accessibilityAddTraits(part == p ? .isSelected : [])
                    }
                    Spacer()
                }
                .padding(.horizontal, Metrics.pad).focusSection()
                #else
                HStack {
                    TextTabs(all: Part.allCases, name: { $0 == .list ? L("Мой\u{00A0}список") : $0.rawValue.local }, now: $part)
                    Spacer(minLength: 0)
                    if part == .collections {
                        Button { creating = true } label: { Image(systemName: "plus").font(.system(size: 18, weight: .medium)).foregroundStyle(Color.text1).frame(width: 44, height: 44).contentShape(.rect) }
                            .buttonStyle(PlainPress()).accessibilityLabel(L("Новая подборка")).help(L("Новая подборка"))
                    }
                }
                .padding(.horizontal, Metrics.pad)
                #endif
                switch part {
                case .list: TitleGrid(query: "inList=true&sort=added", empty: ("bookmark", L("Список пуст"), L("Добавляйте сюда то, что хочется посмотреть: кнопка «В список» есть у каждого тайтла")))
                case .collections: CollectionGrid { creating = true }
                }
            }
            .padding(.vertical, 12)
            #if os(visionOS)
            .padding(.top, 12)
            #endif
        }
        .background(Color.page)
        .tvEdges()
        #if !os(tvOS)
        .navigationTitle(L("Мой список"))
        #if os(iOS) || os(visionOS)
        .toolbar(.hidden, for: .navigationBar)
        #endif
        .sheet(isPresented: $creating) { CollectionForm { open(.collection($0.id, title: $0.title)) } }
        #if DEBUG
        .onAppear { if UserDefaults.standard.string(forKey: "part") == "collections" { part = .collections } }
        #endif
        #endif
    }
}

private struct CollectionGrid: View {
    let create: () -> Void
    @Environment(AppModel.self) private var app
    @State private var loader = Loader<[CollectionCard]>()
    private var action: (label: String, run: () -> Void)? {
        #if os(tvOS)
        nil
        #else
        (L("Новая подборка"), create)
        #endif
    }
    var body: some View {
        Loadable(loader: loader, retry: { Task { await load() } }) { list in
            if list.isEmpty {
                MessageView(symbol: "rectangle.stack", title: L("Подборок пока нет"), text: L("Соберите фильмы и\u{00A0}сериалы под настроение, для вечера или для семьи."), action: action).padding(.top, 40)
            } else {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: Metrics.scale > 1 ? 480 : 260), spacing: Metrics.gap * 1.5, alignment: .top)], alignment: .leading, spacing: Metrics.scale > 1 ? 60 : 28) {
                    ForEach(list) { CollectionTile(card: $0) }
                }
                .padding(.horizontal, Metrics.pad)
                #if os(tvOS)
                .padding(.vertical, 20).focusSection()
                #endif
            }
        }
        .frame(minHeight: 300, alignment: .top)
        .task(id: app.revision) { await load() }
    }
    private func load() async { await loader.load(app) { try await $0.get("/api/collections") } }
}

private struct CollectionTile: View {
    let card: CollectionCard
    @Environment(\.open) private var open
    #if os(tvOS)
    @FocusState private var focused: Bool
    #endif
    private var sub: String { Format.titles(card.count) + (card.shared ? L(" · общая") : "") }

    var body: some View {
        #if os(tvOS)
        VStack(alignment: .leading, spacing: 18) {
            Button { open(.collection(card.id, title: card.title)) } label: { art }.buttonStyle(.card).focused($focused).accessibilityLabel("\(card.title), \(sub)")
            CardText(title: card.title, sub: sub).opacity(focused ? 1 : 0.7).accessibilityHidden(true)
        }
        #else
        Button { open(.collection(card.id, title: card.title)) } label: {
            VStack(alignment: .leading, spacing: 9) { art.clipShape(.rect(cornerRadius: Metrics.radius)); CardText(title: card.title, sub: sub) }
        }
        .buttonStyle(PlainPress()).accessibilityLabel("\(card.title), \(sub)")
        #endif
    }
    /// Четыре первые афиши в ряд; пустые места видно, что пустые
    private var art: some View {
        HStack(spacing: 2) {
            ForEach(0..<4, id: \.self) { i in
                Color.ink2.aspectRatio(2 / 3, contentMode: .fit)
                    .overlay { if card.posters.indices.contains(i) { RemoteImage(path: card.posters[i], width: 120 * Metrics.scale, symbol: false) } }.clipped()
            }
        }
        .frame(maxWidth: .infinity).background(Color.ink1)
    }
}

/// Одна подборка: порядок и правка — у хозяина, общие правит и администратор.
struct CollectionScreen: View {
    let id: String
    let title: String
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var loader = Loader<CollectionDetail>()
    @State private var ordering = false
    @State private var editing = false
    @State private var removing = false

    private var editable: Bool { loader.value.map { app.edits($0.card) } ?? false }

    var body: some View {
        Loadable(loader: loader, retry: { Task { await load() } }) { c in
            if c.items.isEmpty {
                MessageView(symbol: "rectangle.stack", title: L("Здесь пока пусто"), text: editable ? L("Откройте «…» у\u{00A0}фильма или сериала и\u{00A0}выберите «В\u{00A0}подборку».") : nil)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 20 * Metrics.scale) {
                        VStack(alignment: .leading, spacing: 6 * Metrics.scale) {
                            #if os(tvOS)
                            Text(c.card.title).font(.onest(28, .bold)).foregroundStyle(Color.text1)
                            #endif
                            Text([Format.titles(c.items.count), c.card.shared ? L("видна всем") : L("видна только вам")].joined(separator: " · "))
                                .font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text3)
                        }
                        PosterGrid {
                            ForEach(c.items) { t in GridCell { PosterCard(card: t, width: $0, onRemove: editable ? { remove(t) } : nil) } }
                        }
                        #if os(tvOS)
                        .focusSection()
                        #endif
                    }
                    .padding(.horizontal, Metrics.pad).padding(.vertical, 16)
                }
                .tvEdges()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.page)
        .task(id: app.revision) { await load() }
        #if !os(tvOS)
        .navigationTitle(loader.value?.card.title ?? title)
        .toolbar {
            if editable {
                ToolbarItem(placement: .primaryAction) {
                    Menu {
                        Button(L("Порядок"), systemImage: "arrow.up.arrow.down") { ordering = true }.disabled((loader.value?.items.count ?? 0) < 2)
                        Button(L("Изменить"), systemImage: "pencil") { editing = true }
                        Divider()
                        Button(L("Удалить подборку"), systemImage: "trash", role: .destructive) { removing = true }
                    } label: { Image(systemName: "ellipsis") }.barTint().accessibilityLabel(L("Действия с\u{00A0}подборкой"))
                }
            }
        }
        .sheet(isPresented: $ordering) { if let c = loader.value { OrderSheet(collection: c) { c in loader.mutate { $0 = c } } } }
        .sheet(isPresented: $editing) { if let c = loader.value { CollectionForm(card: c.card) { _ in } } }
        .confirmationDialog(L("Удалить подборку «\(loader.value?.card.title ?? "")»?"), isPresented: $removing, titleVisibility: .visible) {
            Button(L("Удалить"), role: .destructive) { Task { if await app.act(L("Подборка удалена"), { try await $0.call("DELETE", "/api/collections/\(id)") }) { dismiss() } } }
            Button(L("Отмена"), role: .cancel) {}
        } message: { Text(L("Фильмы и\u{00A0}сериалы останутся в\u{00A0}каталоге.")) }
        #endif
    }
    private func load() async { await loader.load(app) { [id] in try await $0.get("/api/collections/\(id)") } }
    private func remove(_ t: TitleCard) {
        loader.mutate { $0.items.removeAll { $0.id == t.id } }
        Task { await app.act { [id] in try await $0.call("DELETE", "/api/collections/\(id)/titles/\(t.id)") } }
    }
}

extension AppModel {
    /// Правит хозяин, а общую — ещё и администратор
    func edits(_ c: CollectionCard) -> Bool { c.mine || (c.shared && me?.roles.contains(.admin) == true) }
}

#if !os(tvOS)
/// Порядок: перетаскивание за ручку, смахивание убирает.
private struct OrderSheet: View {
    let collection: CollectionDetail
    let saved: (CollectionDetail) -> Void
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var items: [TitleCard]
    @State private var busy = false

    init(collection: CollectionDetail, saved: @escaping (CollectionDetail) -> Void) {
        self.collection = collection
        self.saved = saved
        _items = State(initialValue: collection.items)
    }

    var body: some View {
        NavigationStack {
            List {
                ForEach(items) { t in
                    HStack(spacing: 14) {
                        RemoteImage(path: t.poster ?? t.backdrop, width: 36).frame(width: 36, height: 54).clipShape(.rect(cornerRadius: 4))
                        Text(t.title).font(.onest(15, .medium)).foregroundStyle(Color.text1).lineLimit(2)
                        #if os(macOS)
                        Spacer()
                        Image(systemName: "line.3.horizontal").foregroundStyle(Color.text3)
                        #endif
                    }
                    .listRowBackground(Color.clear).listRowSeparatorTint(Color.hair)
                }
                .onMove { items.move(fromOffsets: $0, toOffset: $1) }
            }
            .listStyle(.plain).scrollContentBackground(.hidden).background(Color.ink1)
            #if os(iOS) || os(visionOS)
            .environment(\.editMode, .constant(.active))
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .navigationTitle(L("Порядок"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(L("Отмена")) { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button(L("Готово")) { save() }.disabled(busy) }
            }
        }
        .tint(.amber)
        #if os(macOS)
        .frame(width: 460, height: 560)
        #endif
    }
    private func save() {
        guard items != collection.items else { return dismiss() }
        busy = true
        Task {
            if await app.act(nil, { [items] in try await $0.call("PATCH", "/api/collections/\(collection.card.id)", JSONBody(["order": .strings(items.map(\.id))])) }) {
                saved(CollectionDetail(card: collection.card, items: items))
                dismiss()
            }
            busy = false
        }
    }
}

/// Название и видимость: новая подборка или правка.
private struct CollectionForm: View {
    var card: CollectionCard?
    let saved: (CollectionCard) -> Void
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @State private var title: String
    @State private var shared: Bool
    @State private var busy = false
    @FocusState private var typing: Bool

    init(card: CollectionCard? = nil, saved: @escaping (CollectionCard) -> Void) {
        self.card = card
        self.saved = saved
        _title = State(initialValue: card?.title ?? "")
        _shared = State(initialValue: card?.shared ?? false)
    }
    private var clean: String { title.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        Panel(title: card == nil ? L("Новая подборка") : L("Изменить подборку"), tall: false) {
            VStack(alignment: .leading, spacing: 20) {
                InputField(label: L("Название"), text: $title).focused($typing).onSubmit(save)
                // Показать всем решает только хозяин
                if card?.mine ?? true {
                    VStack(alignment: .leading, spacing: 4) {
                        Toggle(L("Показывать всем"), isOn: $shared).font(.onest(15)).tint(.amber).frame(minHeight: 44)
                        Text(L("Менять подборку сможете только вы и\u{00A0}администратор.")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                    }
                }
                Button(action: save) { Text(card == nil ? L("Создать") : L("Сохранить")) }.buttonStyle(PlayButtonStyle(wide: true)).disabled(busy || clean.isEmpty)
            }
        }
        .onAppear { typing = card == nil }
    }
    private func save() {
        guard !clean.isEmpty, !busy, let api = app.api else { return }
        busy = true
        var b: [String: JSONBody.Value] = ["title": .string(clean)]
        if card?.mine ?? true { b["shared"] = .bool(shared) }
        let body = JSONBody(b)
        Task {
            defer { busy = false }
            do {
                let c: CollectionCard = if let card { try await api.send("PATCH", "/api/collections/\(card.id)", body) } else { try await api.send("POST", "/api/collections", body) }
                if card == nil { app.say(L("Подборка создана")) }
                app.touch()
                dismiss()
                saved(c)
            } catch { app.handle(error) }
        }
    }
}

/// «В подборку»: отметки против своих подборок и новая прямо здесь.
struct CollectSheet: View {
    let card: TitleCard
    @Environment(AppModel.self) private var app
    @State private var loader = Loader<[CollectionCard]>()
    @State private var name = ""
    @State private var busy = false
    private var clean: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        Panel(title: L("В\u{00A0}подборку")) {
            VStack(alignment: .leading, spacing: 20) {
                Text(card.title).font(.onest(15, .medium)).foregroundStyle(Color.text2)
                Loadable(loader: loader, retry: { Task { await load() } }) { all in
                    VStack(spacing: 0) {
                        ForEach(all.filter(app.edits)) { c in
                            OptionRow(name: c.title, meta: Format.titles(c.count) + (c.shared ? L(" · общая") : ""), selected: c.has == true) { toggle(c) }
                        }
                    }
                }
                HStack(spacing: 10) {
                    InputField(label: L("Новая подборка"), hint: L("Новая подборка"), text: $name).onSubmit(create)
                    Button(L("Создать"), action: create).buttonStyle(GhostButtonStyle()).disabled(clean.isEmpty || busy)
                }
            }
        }
        .task { await load() }
    }
    private func load() async { await loader.load(app) { [id = card.id] in try await $0.get("/api/collections", ["title": id]) } }

    /// Отметка видна сразу, при сбое возвращается
    private func toggle(_ c: CollectionCard) {
        let on = c.has != true
        mark(c.id, on)
        Task { if !(await put(c.id, on)) { mark(c.id, !on) } }
    }
    private func mark(_ id: String, _ on: Bool) {
        loader.mutate { l in if let i = l.firstIndex(where: { $0.id == id }) { l[i].has = on; l[i].count += on ? 1 : -1 } }
    }
    private func put(_ id: String, _ on: Bool) async -> Bool {
        await app.act(nil) { [title = card.id] in try await $0.call(on ? "PUT" : "DELETE", "/api/collections/\(id)/titles/\(title)") }
    }
    private func create() {
        guard !clean.isEmpty, !busy, let api = app.api else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                let c: CollectionCard = try await api.send("POST", "/api/collections", JSONBody(["title": .string(clean)]))
                name = ""
                if await put(c.id, true) { app.say(L("«\(card.title)» в\u{00A0}подборке «\(c.title)»")) }
            } catch { app.handle(error) }
            await load()
        }
    }
}
#endif

#if !os(tvOS)
/// Разделы экрана крупным текстом: они и есть его заголовок.
struct TextTabs<T: Hashable>: View {
    let all: [T]
    let name: (T) -> String
    @Binding var now: T
    var body: some View {
        HStack(spacing: 20) {
            ForEach(all, id: \.self) { x in
                Button { now = x } label: {
                    Text(name(x)).font(.onest(24, .bold, relativeTo: .title2)).foregroundStyle(x == now ? Color.text1 : .text4).lineLimit(1).minimumScaleFactor(0.6).frame(minHeight: 44).contentShape(.rect)
                }
                .buttonStyle(PlainPress()).accessibilityAddTraits(x == now ? .isSelected : [])
            }
        }
    }
}
#endif
