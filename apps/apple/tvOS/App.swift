import SwiftUI
import TVServices

@main
struct DalyCinemaApp: App {
    @State private var app = AppModel()
    init() { Fonts.register() }
    var body: some Scene { WindowGroup { RootView().environment(app) } }
}

struct RootView: View {
    enum Item: String, Hashable { case search, home, movies, series, anime, list, settings }
    @Environment(AppModel.self) private var app
    @Environment(\.scenePhase) private var phase
    @State private var item = Item.home

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            Group { if app.me != nil { tabs } else { GateView() } }.id(app.lang)
        }
        .preferredColorScheme(.dark)
        .toasts(app, bottom: 40)
        .fullScreenCover(isPresented: Binding { app.playerVisible && app.player != nil } set: { if !$0 { Task { await app.closePlayer() } } }) {
            if let p = app.player { TVPlayerScreen(model: p).toasts(app, bottom: 40).environment(app) }
        }
        .recalling()
        .recapping()
        .task { await app.launch() }
        .task(id: [app.me?.id, phase == .background ? nil : ""]) { if phase != .background { await app.listen() } }
        .task(id: [app.me != nil, phase == .active]) {
            while app.me != nil, phase == .active, !Task.isCancelled {
                await app.inbox.refresh(app)
                try? await Task.sleep(for: .seconds(60))
            }
        }
        // Вошли, вышли, сменили язык, досмотрели — верхняя полка на главном экране должна это знать
        .task(id: [app.serverHost, app.me?.id, app.lang, String(app.revision), String(phase == .active)]) {
            app.shareDoor()
            TVTopShelfContentProvider.topShelfContentDidChange()
        }
        .onOpenURL { u in Task { await app.open(u) } }
    }

    private var initial: Route? {
        #if DEBUG
        app.debugRoute
        #else
        nil
        #endif
    }

    private var tabs: some View {
        TabView(selection: $item) {
            Tab(value: Item.search, role: .search) { Section_ { SearchScreen() } } label: { Image(systemName: "magnifyingglass").accessibilityLabel(L("Поиск")) }
            Tab(value: Item.home) { Section_(initial: initial, jumps: true) { HomeScreen() } } label: { Text(L("Главная")) }
            Tab(value: Item.movies) { Section_ { SectionScreen(scope: .movies) } } label: { Text(L("Фильмы")) }
            Tab(value: Item.series) { Section_ { SectionScreen(scope: .series) } } label: { Text(L("Сериалы")) }
            if app.me?.has(\.anime) != false { Tab(value: Item.anime) { Section_ { SectionScreen(scope: .anime) } } label: { Text(L("Аниме")) } }
            Tab(value: Item.list) { Section_ { MyListScreen() } } label: { Text(L("Мой список")) }
            Tab(value: Item.settings) { Section_ { SettingsScreen() } } label: { Image(systemName: "gearshape").accessibilityLabel(L("Настройки")) }
        }
        .onChange(of: item, initial: true) { Trail.screen("\(item)") }
        .onChange(of: app.jump) { if app.jump != nil { item = .home } }
        .onAppear {
            #if DEBUG
            if let t = app.debugTab.flatMap(Item.init), t != .anime || app.me?.has(\.anime) != false { item = t }
            #endif
        }
    }
}
