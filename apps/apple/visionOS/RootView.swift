import SwiftUI

struct RootView: View {
    @Environment(AppModel.self) private var app
    @Environment(Hall.self) private var hall
    @Environment(\.scenePhase) private var phase
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow
    var body: some View {
        ZStack {
            // Каталог остаётся под плеером: закрыли фильм — вернулись туда, откуда пришли
            Group { if app.me != nil { Tabs(watching: watched != nil).transition(.opacity) } else { GateView() } }
                .id(app.lang).opacity(watched == nil ? 1 : 0).allowsHitTesting(watched == nil).accessibilityHidden(watched != nil)
            if let p = watched { VisionPlayer(model: p).transition(.opacity).zIndex(1) }
        }
        .animation(.easeOut(duration: 0.24), value: app.me != nil)
        .animation(.easeOut(duration: 0.24), value: watched == nil)
        .toasts(app, bottom: 40)
        .task { await app.launch() }
        .task(id: [app.me?.id, phase == .background ? nil : ""]) { if phase != .background { await app.listen() } }
        .onChange(of: phase) { app.downloads.scene(active: phase != .background) }
        .task(id: [app.me != nil, phase == .active]) {
            while app.me != nil, phase == .active, !Task.isCancelled {
                await app.inbox.refresh(app)
                try? await Task.sleep(for: .seconds(60))
            }
        }
        .task(id: app.me?.id) { if app.me != nil { await app.push.start(app) } }
        .onOpenURL { u in Task { await app.open(u) } }
        .onChange(of: watched?.together?.id) { if $1 != nil { openWindow(id: Scenes.room) } else { dismissWindow(id: Scenes.room) } }
        .onChange(of: watched == nil) { if $1 { Task { await hall.close() } } }
        .sheet(item: Binding { app.collecting } set: { app.collecting = $0 }) { CollectSheet(card: $0) }
        .sheet(item: Binding { app.advising } set: { app.advising = $0 }) { AdviseSheet(card: $0) }
        .recalling()
        .recapping()
    }
    private var watched: PlayerModel? { app.playerVisible ? app.player : nil }
}

/// Разделы — сбоку от окна, как в приложениях Apple Vision Pro. Настройки, друзья и заявки — за портретом на главной.
private struct Tabs: View {
    enum Item: String, Hashable { case home, movies, series, anime, list, downloads, search }
    let watching: Bool
    @Environment(AppModel.self) private var app
    @State private var item = Item.home

    private var anime: Bool { app.me?.has(\.anime) ?? true }
    private var initial: Route? {
        #if DEBUG
        app.debugRoute
        #else
        nil
        #endif
    }

    var body: some View {
        TabView(selection: Binding { item == .anime && !anime ? .home : item } set: { item = $0 }) {
            Tab(L("Главная"), systemImage: "house", value: Item.home) { Section_(initial: initial, jumps: true) { HomeScreen() }.toolbar(bar, for: .tabBar) }
            Tab(L("Фильмы"), systemImage: "film", value: Item.movies) { Section_ { SectionScreen(scope: .movies) }.toolbar(bar, for: .tabBar) }
            Tab(L("Сериалы"), systemImage: "tv", value: Item.series) { Section_ { SectionScreen(scope: .series) }.toolbar(bar, for: .tabBar) }
            if anime { Tab(L("Аниме"), systemImage: "sparkles", value: Item.anime) { Section_ { SectionScreen(scope: .anime) }.toolbar(bar, for: .tabBar) } }
            Tab(L("Мой список"), systemImage: "bookmark", value: Item.list) { Section_ { MyListScreen() }.toolbar(bar, for: .tabBar) }
            // Пока ничего не скачано, лишней вкладки нет: на экран ведут и настройки
            if !app.downloads.items.isEmpty || item == .downloads {
                Tab(L("Загрузки"), systemImage: "arrow.down.to.line", value: Item.downloads) { Section_ { DownloadsScreen() }.toolbar(bar, for: .tabBar) }
            }
            Tab(L("Поиск"), systemImage: "magnifyingglass", value: Item.search, role: .search) { Section_ { SearchScreen() }.toolbar(bar, for: .tabBar) }
        }
        .onChange(of: item, initial: true) { Trail.screen(item.rawValue) }
        .onChange(of: app.jump) { if app.jump != nil { item = .home } }
        .onAppear {
            #if DEBUG
            if let t = app.debugTab.flatMap(Item.init) { item = t }
            #endif
        }
    }
    /// Во время просмотра рядом с кадром — ничего
    private var bar: Visibility { watching ? .hidden : .automatic }
}

struct TitleWindowScreen: View {
    let title: TitleWindow
    @Environment(AppModel.self) private var app
    @Environment(\.openWindow) private var openWindow
    var body: some View {
        Group {
            // Приложение могли закрыть вместе с главным окном: вход — только там
            if app.me != nil { Section_ { TitleScreen(id: title.id, card: nil) } } else { LoadingView() }
        }
        .toasts(app, bottom: 40).id(app.lang)
        .task { await app.launch() }
        // Кино идёт в главном окне: его могли закрыть или заслонить этим
        .onChange(of: app.playerVisible) { if $1 { openWindow(id: Scenes.main) } }
    }
}

/// Комната рядом с фильмом: люди, приглашение, чат и стикеры. Поверх кадра ничего нет — и в кинозале тоже.
struct RoomWindow: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismissWindow) private var dismissWindow
    var body: some View {
        if let p = app.player, let t = p.together {
            VStack(alignment: .leading, spacing: 12) {
                RoomNote(together: t)
                RoomPanel(model: p)
            }
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .overlay { StickerLayer(model: p, together: t).allowsHitTesting(false) }
            .overlay { Faces(together: t).padding(24) }
        } else { Color.clear.onAppear { dismissWindow(id: Scenes.room) } }
    }
}
/// Быстрые реакции: взлетают в углу окна комнаты.
private struct Faces: View {
    let together: Together
    var body: some View { ChatOver(together: together, facesOnly: true) }
}
