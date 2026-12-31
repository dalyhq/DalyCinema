import SwiftUI

struct RootView: View {
    @Environment(AppModel.self) private var app
    @Environment(\.scenePhase) private var phase
    #if os(macOS)
    @State private var glance = GlanceCenter()
    #endif
    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            Group { if app.me != nil { Tabs().transition(.opacity) } else { GateView() } }.id(app.lang)
            #if os(macOS)
            if !app.playerVisible, app.recapping == nil { GlanceLayer().zIndex(1) }
            if let p = app.player, app.playerVisible { PlayerScreen(model: p).ignoresSafeArea().transition(.opacity).zIndex(2) }
            #endif
        }
        .animation(.easeOut(duration: 0.24), value: app.me != nil)
        .animation(.easeOut(duration: 0.24), value: app.playerVisible)
        .toasts(app, bottom: 88)
        .preferredColorScheme(.dark)
        .tint(.amber)
        #if os(iOS)
        .fullScreenCover(isPresented: Binding { app.playerVisible && app.player != nil } set: { if !$0, app.playerVisible { Task { await app.closePlayer() } } }) {
            if let p = app.player { PlayerScreen(model: p).toasts(app, bottom: 88).environment(app) }
        }
        #else
        .environment(glance)
        .toolbar(app.playerVisible || app.recapping != nil ? .hidden : .automatic, for: .windowToolbar)
        #endif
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
        #if SELF_UPDATE
        .task(id: app.me?.id) { if app.me != nil { await app.updates.watch(app.api) } }
        #endif
        .onOpenURL { u in Task { await app.open(u) } }
        .sheet(item: Binding { app.collecting } set: { app.collecting = $0 }) { CollectSheet(card: $0) }
        .sheet(item: Binding { app.advising } set: { app.advising = $0 }) { AdviseSheet(card: $0) }
        .recalling()
        .recapping()
    }
}

/// iPhone — четыре вкладки, iPad и Mac — боковая панель с разделами.
private struct Tabs: View {
    enum Item: String, Hashable { case home, movies, series, anime, library, list, downloads, search, settings, requests, friends }
    @Environment(AppModel.self) private var app
    @State private var item = Item.home
    #if os(iOS)
    @Environment(\.horizontalSizeClass) private var hSize
    private var compact: Bool { hSize == .compact }
    #else
    private let compact = false
    #endif

    private var anime: Bool { app.me?.has(\.anime) ?? true }

    /// Окно iPad могут сузить до телефонной ширины. Выбор скрытой вкладки роняет UIKit, поэтому берём её замену.
    private var shown: Item {
        switch item {
        case .anime where !anime: compact ? .library : .home
        case .movies, .series, .anime: compact ? .library : item
        case .settings, .requests, .friends: compact ? .home : item
        case .library: compact ? item : .movies
        default: item
        }
    }

    /// Точка у настроек: вышла новая версия
    private var news: Text? {
        #if SELF_UPDATE
        app.updates.offer.map { Text(verbatim: "●").font(.system(size: 7)).accessibilityLabel(L("Вышла версия \($0.version)")) }
        #else
        nil
        #endif
    }

    private var initial: Route? {
        #if DEBUG
        app.debugRoute
        #else
        nil
        #endif
    }

    var body: some View {
        TabView(selection: Binding { shown } set: { item = $0 }) {
            Tab(L("Главная"), systemImage: "house", value: Item.home) { Section_(initial: initial, jumps: true) { HomeScreen() } }
            Tab(L("Каталог"), systemImage: "square.grid.2x2", value: Item.library) { Section_ { LibraryScreen() } }.hidden(!compact)
            Tab(L("Фильмы"), systemImage: "film", value: Item.movies) { Section_ { SectionScreen(scope: .movies) } }.hidden(compact)
            Tab(L("Сериалы"), systemImage: "tv", value: Item.series) { Section_ { SectionScreen(scope: .series) } }.hidden(compact)
            Tab(L("Аниме"), systemImage: "sparkles", value: Item.anime) { Section_ { SectionScreen(scope: .anime) } }.hidden(compact || !anime)
            // Больше десяти вкладок подряд строитель не принимает
            Group {
                Tab(L("Мой список"), systemImage: "bookmark", value: Item.list) { Section_ { MyListScreen() } }
                // Пока ничего не скачано, лишней вкладки нет: на экран ведут и настройки
                Tab(L("Загрузки"), systemImage: "arrow.down.to.line", value: Item.downloads) { Section_ { DownloadsScreen() } }.hidden(app.downloads.items.isEmpty && item != .downloads)
            }
            // В верхней строке вкладок iPad тесно: друзья и заявки — в боковой панели и в настройках
            Tab(L("Друзья"), systemImage: "person.2", value: Item.friends) { Section_ { FriendsScreen() } }.defaultVisibility(.hidden, for: .tabBar).hidden(compact)
            Tab(L("Заявки"), systemImage: "hand.raised", value: Item.requests) { Section_ { RequestsScreen() } }
                .badge(app.inbox.pending).defaultVisibility(.hidden, for: .tabBar).hidden(compact || !(app.me?.usesRequests ?? true))
            Tab(L("Настройки"), systemImage: "gearshape", value: Item.settings) { Section_ { SettingsScreen() } }.badge(news).hidden(compact)
            Tab(L("Поиск"), systemImage: "magnifyingglass", value: Item.search, role: .search) { Section_ { SearchScreen() } }
        }
        .onChange(of: shown, initial: true) { Trail.screen(shown.rawValue) }
        .tabViewStyle(.sidebarAdaptable)
        #if os(macOS)
        .background(SidebarWidth(least: 190))
        #endif
        .onChange(of: app.jump) { if app.jump != nil { item = .home } }
        .onAppear {
            #if DEBUG
            if let t = app.debugTab.flatMap(Item.init) { item = t }
            #endif
        }
    }
}

/// Вкладка «Каталог» на iPhone: фильмы, сериалы и аниме в одном месте.
private struct LibraryScreen: View {
    enum Part: String, CaseIterable { case movies = "Фильмы", series = "Сериалы", anime = "Аниме"
        var scope: Scope { switch self { case .movies: .movies; case .series: .series; case .anime: .anime } }
    }
    @Environment(AppModel.self) private var app
    @State private var part = Part.movies
    var body: some View {
        ScrollViewReader { p in ScrollView {
            VStack(alignment: .leading, spacing: 4) {
                TextTabs(all: Part.allCases.filter { $0 != .anime || app.me?.has(\.anime) != false }, name: { $0.rawValue.local }, now: $part)
                .padding(.horizontal, Metrics.pad)
                SectionScreen(scope: part.scope) { p.scrollTo("top", anchor: .top) }.id(part)
            }
            .padding(.vertical, 8).id("top")
        } }
        .background(.black).navigationTitle(L("Каталог"))
        #if os(iOS)
        .toolbar(.hidden, for: .navigationBar)
        #endif
    }
}

/// Меню и клавиши: Mac и iPad с клавиатурой.
struct PlayerCommands: Commands {
    let app: AppModel
    var body: some Commands {
        // Меню перечитывает слова, когда сменился язык
        let _ = app.lang
        CommandMenu(L("Просмотр")) {
            let p = app.playerVisible ? app.player : nil
            // Пока пишут в чат, пробел и буквы — это текст
            let keys = p?.together?.typing != true
            Group {
                Button(p?.isPlaying == true ? L("Пауза") : L("Смотреть")) { p?.toggle() }.keyboardShortcut(keys ? KeyboardShortcut(.space, modifiers: []) : nil)
                Button(L("Назад на 10 секунд")) { p?.jump(-10) }.keyboardShortcut(keys ? KeyboardShortcut(.leftArrow, modifiers: []) : nil)
                Button(L("Вперёд на 10 секунд")) { p?.jump(10) }.keyboardShortcut(keys ? KeyboardShortcut(.rightArrow, modifiers: []) : nil)
                Divider()
                Button(L("Пропустить")) { p?.skip() }.keyboardShortcut(keys ? KeyboardShortcut("s", modifiers: []) : nil)
                Button(L("Следующая серия")) { Task { await p?.playNext() } }.keyboardShortcut(keys ? KeyboardShortcut("n", modifiers: []) : nil)
                Divider()
                Button(L("Картинка в картинке")) { p?.surface.startPiP() }.keyboardShortcut(keys ? KeyboardShortcut("p", modifiers: []) : nil)
                #if os(macOS)
                Button(L("Громче")) { if let p { p.volume = min(1, p.volume + 0.1) } }.keyboardShortcut(keys ? KeyboardShortcut(.upArrow, modifiers: []) : nil)
                Button(L("Тише")) { if let p { p.volume = max(0, p.volume - 0.1) } }.keyboardShortcut(keys ? KeyboardShortcut(.downArrow, modifiers: []) : nil)
                Button(L("Во весь экран")) { NSApp.keyWindow?.toggleFullScreen(nil) }.keyboardShortcut(keys ? KeyboardShortcut("f", modifiers: []) : nil)
                #endif
                Button(L("Закрыть плеер")) { Task { await app.closePlayer() } }.keyboardShortcut(keys ? KeyboardShortcut(.escape, modifiers: []) : nil)
            }
            .disabled(p == nil)
        }
    }
}
