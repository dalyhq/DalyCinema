import AppKit
import SwiftUI
import Testing

private let env = ProcessInfo.processInfo.environment

/// Экраны Mac без показа окна: рисуются в файл, поэтому работают и на заблокированном компьютере.
/// TEST_RUNNER_SHOTS — папка для снимков, TEST_RUNNER_ONLY — только экраны с этим словом в имени, TEST_RUNNER_SERVER и TEST_RUNNER_TOKEN — сервер; без них — встроенные данные.
@MainActor
@Suite(.serialized, .enabled(if: env["SHOTS"] != nil))
struct SnapshotTests {
    private final class Here {}
    init() {
        let urls = ["Regular", "Medium", "SemiBold", "Bold"].compactMap { Bundle(for: Here.self).url(forResource: "Onest-\($0)", withExtension: "ttf") }
        CTFontManagerRegisterFontURLs(urls as CFArray, .process, true, nil)
    }

    /// Реплики держатся кадра, когда вокруг него пусто: iPad в портрете.
    @Test func subtitlesInTallStage() async throws {
        let cues = VTT.parse("WEBVTT\n\n00:00.000 --> 00:09.000 line:5%\nYoru no eki de, kimi wo matteru\n\n00:00.000 --> 00:09.000\nПоезд уже ушёл, а мы всё ещё здесь.\n")
        #expect(cues.contains(where: \.top) && cues.contains { !$0.top })
        let view = ZStack { Color.black; Color.gray.aspectRatio(16 / 9, contentMode: .fit); SubtitleView(cues: cues, lift: 128) }.frame(width: 820, height: 1180)
        let image = try #require(ImageRenderer(content: view.environment(\.colorScheme, .dark)).nsImage)
        let rep = try #require(image.tiffRepresentation.flatMap(NSBitmapImageRep.init(data:)))
        try #require(rep.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: env["SHOTS"]!).appendingPathComponent("subtitles-tall.png"))
    }

    /// Лист фильтров медиатеки: в нём полей больше всего.
    @Test func filterSheet() async throws {
        var fields = CatalogFields(Facets(genres: ["Боевик", "Детектив", "Документальный", "Драма", "Комедия", "Мистика", "Приключения", "Фантастика"].map { .init(value: $0, name: $0) },
                                          countries: ["JP", "NO", "SU"].map { .init(value: $0, name: $0) }, audioLangs: ["ru", "ja"].map { .init(value: $0, name: $0) }), .anime)
        fields.status = true
        let filter = CatalogFilter(.server, "minRating=7&yearFrom=2010&minutesTo=30&dubbed=true&audioLang=ru,ja&countries=JP")
        let size = CGSize(width: 560, height: 720)
        let window = NSWindow(contentRect: CGRect(origin: .init(x: -4000, y: 0), size: size), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: .darkAqua)
        let host = NSHostingView(rootView: FilterSheet(filter: .constant(filter), fields: fields, found: Found(n: 24, exact: true)))
        window.contentView = host
        window.orderBack(nil)
        try await Task.sleep(for: .seconds(1))
        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: rep)
        try #require(rep.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: env["SHOTS"]!).appendingPathComponent("mac-filters.png"))
        window.close()
    }

    /// Значок строки меню на тёмной и светлой полосе, вчетверо крупнее.
    @Test func menuIcons() throws {
        let all: [AgentModel.Status] = [.online, .connecting, .offline(.unreachable), .paused, .refused(.replaced)]
        let row = { (dark: Bool) in
            HStack(spacing: 18) { ForEach(0..<all.count, id: \.self) { Image(nsImage: AgentMenu.icon(all[$0])).renderingMode(.template).foregroundStyle(dark ? .white : .black) } }
                .padding(10).background(dark ? Color(white: 0.15) : Color(white: 0.9))
        }
        let r = ImageRenderer(content: VStack(spacing: 0) { row(true); row(false) })
        r.scale = 4
        let rep = try #require(r.nsImage?.tiffRepresentation.flatMap(NSBitmapImageRep.init(data:)))
        try #require(rep.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: env["SHOTS"]!).appendingPathComponent("mac-agent-icons.png"))
    }

    /// Картинка, которой делятся: постеры на месте, ничего не обрезано.
    @Test(arguments: ["full", "long"]) func recapPicture(_ scenario: String) async throws {
        let api = APIClient(base: MockTransport.base, token: "mock", transport: MockTransport(scenario: scenario))
        for year in [2026, 2025] {
            let r: Recap = try await api.get("/api/recap/\(year)")
            let finale = try #require(r.finale), made = await RecapPicture.make(finale, api)
            let p = try #require(made)
            #expect(p.frame.width == 1080 && p.frame.height == 1920)
            try p.png.write(to: URL(fileURLWithPath: env["SHOTS"]!).appendingPathComponent("recap-share-\(year)-\(scenario).png"))
        }
    }

    /// Рассказ в окне Mac: стрелки и пробел листают, Esc закрывает.
    @Test func recapKeys() async throws {
        UserDefaults.standard.register(defaults: ["mock": "full", "open": "recap:2026", "tab": "", "silent": true, "card": 0, "hold": true])
        let app = AppModel(), size = CGSize(width: 1280, height: 800)
        let window = AsideWindow(contentRect: CGRect(origin: .init(x: -4000, y: 0), size: size), styleMask: [.titled, .fullSizeContentView], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: .darkAqua)
        let host = NSHostingView(rootView: RootView().environment(app).frame(width: size.width, height: size.height))
        window.contentView = host
        window.orderBack(nil)
        try await Task.sleep(for: .seconds(4))
        func press(_ code: UInt16, _ s: String) async throws {
            let e = try #require(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber, context: nil, characters: s, charactersIgnoringModifiers: s, isARepeat: false, keyCode: code))
            #expect(window.performKeyEquivalent(with: e))
            try await Task.sleep(for: .seconds(1.6))
        }
        func save(_ name: String) throws {
            let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
            host.cacheDisplay(in: host.bounds, to: rep)
            try #require(rep.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: env["SHOTS"]!).appendingPathComponent("\(name).png"))
        }
        try await press(124, "\u{F703}"); try save("mac-recap-key-right")
        try await press(49, " "); try save("mac-recap-key-space")
        try await press(123, "\u{F702}"); try save("mac-recap-key-left")
        #expect(app.recapping != nil)
        try await press(53, "\u{1B}")
        #expect(app.recapping == nil)
        window.close()
    }

    /// Быстрый просмотр: терпение, край окна и уход курсора.
    @Test func glance() async throws {
        UserDefaults.standard.register(defaults: ["mock": "full", "open": "", "tab": "", "silent": true])
        let app = AppModel(), center = GlanceCenter()
        await app.launch()
        let home: Home = try await #require(app.api).get("/api/home")
        guard case .resume(let items) = home.shelves.first?.items else { Issue.record("нет полки «Продолжить»"); return }
        let size = CGSize(width: 1280, height: 800)
        let window = AsideWindow(contentRect: CGRect(origin: .init(x: -4000, y: 0), size: size), styleMask: [.titled, .fullSizeContentView], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: .darkAqua)
        let host = NSHostingView(rootView: ZStack { NavigationStack { HomeScreen() }; GlanceLayer() }.environment(app).environment(center).preferredColorScheme(.dark).frame(width: size.width, height: size.height))
        window.contentView = host
        window.orderBack(nil)
        try await Task.sleep(for: .seconds(4))
        for (n, x) in [40.0, 900, 1180].enumerated() {
            let id = UUID(), item = GlanceItem(card: items[n].title, target: items[n].target)
            let make = { GlanceCenter.Shown(id: id, item: item, menu: AnyView(EmptyView()), open: OpenRoute(), frame: CGRect(x: x, y: 620, width: 300, height: 210)) }
            center.enter(id, make)
            try await Task.sleep(for: .milliseconds(300))
            center.enter(id, make)
            #expect(center.shown == nil)
            try await Task.sleep(for: .milliseconds(1500))
            #expect(center.shown?.id == id)
            let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
            host.cacheDisplay(in: host.bounds, to: rep)
            try #require(rep.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: env["SHOTS"]!).appendingPathComponent("mac-glance-\(n).png"))
            // С карточки на развёрнутую: не закрывается
            center.leave(id); center.stay()
            try await Task.sleep(for: .milliseconds(300))
            #expect(center.shown?.id == id)
            center.leave()
            try await Task.sleep(for: .milliseconds(300))
            #expect(center.shown == nil)
        }
        // Свернули клавишей: ждём, пока с карточки уйдут. Свернулась сама — открывается снова
        let id = UUID(), make = { GlanceCenter.Shown(id: id, item: GlanceItem(card: items[0].title), menu: AnyView(EmptyView()), open: OpenRoute(), frame: .zero) }
        for (stop, opens) in [(center.dismiss, false), (center.close, true)] as [(() -> Void, Bool)] {
            center.enter(id, make)
            try await Task.sleep(for: .milliseconds(800))
            stop()
            center.enter(id, make)
            try await Task.sleep(for: .milliseconds(800))
            #expect((center.shown != nil) == opens)
            center.leave(id)
            try await Task.sleep(for: .milliseconds(300))
            #expect(center.shown == nil)
        }
        // Быстрый проход по полке не открывает ничего
        for _ in 0..<6 {
            let id = UUID()
            center.enter(id) { .init(id: id, item: GlanceItem(card: items[0].title), menu: AnyView(EmptyView()), open: OpenRoute(), frame: .zero) }
            try await Task.sleep(for: .milliseconds(150))
            center.leave(id)
        }
        try await Task.sleep(for: .milliseconds(800))
        #expect(center.shown == nil)
        window.close()
    }

    /// Вход, аккаунт, жалобы и сервер без загрузок
    @Test(arguments: [
        ("mac-server", ["mock": "demo", "gate": "YES", "out": "YES"]), ("mac-login", ["mock": "login", "out": "YES"]), ("mac-account", ["open": "settings:account"]), ("mac-blocked", ["open": "settings:blocked"]),
        ("mac-friend-menu", ["open": "friend:l"]), ("mac-off-home", ["mock": "demo", "staff": "YES"]), ("mac-off-title", ["mock": "demo", "staff": "YES", "open": "title:northern-light"]),
        ("mac-off-devices", ["mock": "demo", "staff": "YES", "open": "settings:devices"]),
    ] as [(String, [String: String])])
    func store(_ name: String, _ args: [String: String]) async throws { try await screen(name, args) }

    @Test(arguments: [
        ("mac-home", [:]), ("mac-title", ["open": "title:"]), ("mac-spoilers", ["open": "title:", "spoil": "YES"]), ("mac-movies", ["tab": "movies"]), ("mac-saga", ["open": "saga:s0"]), ("mac-premiere", ["open": "title:paper-boats"]), ("mac-shelf", ["open": "explore:trending"]), ("mac-search", ["tab": "search", "q": "стан"]),
        ("mac-recap-cover", ["open": "recap:2026"]), ("mac-recap-question", ["open": "recap:2026", "card": "2"]), ("mac-recap-list", ["open": "recap:2026", "card": "3"]), ("mac-recap-bars", ["open": "recap:2026", "card": "5"]), ("mac-recap-finale", ["open": "recap:2026", "card": "10"]),
        ("mac-recap-long", ["open": "recap:2026", "card": "3", "mock": "long"]), ("mac-recap-long-finale", ["open": "recap:2026", "card": "10", "mock": "long"]),
        ("mac-settings", ["tab": "settings"]), ("mac-player", ["open": "play:"]),
        ("mac-collections", ["tab": "list", "part": "collections"]), ("mac-collection", ["open": "collection:evening"]), ("mac-notices", ["open": "screen:notices"]), ("mac-shelves", ["open": "screen:shelves"]),
        ("mac-requests", ["open": "screen:requests", "mock": "downloader"]), ("mac-follow", ["open": "title:northern-light", "mock": "downloader"]),
        ("mac-room", ["open": "join:019b0000-0000-7000-8000-000000000001", "mock": "room"]), ("mac-friends", ["open": "screen:friends"]), ("mac-friend", ["open": "friend:t"]), ("mac-push", ["open": "screen:push", "mock": "pushed"]),
        ("mac-plugins", ["open": "screen:plugins"]), ("mac-plugin-catalog", ["open": "screen:plugin-catalog"]), ("mac-plugin-own", ["open": "account:pl6"]), ("mac-plugin-server", ["open": "account:pl5"]),
        ("mac-lists", ["open": "screen:lists"]), ("mac-lists-ready", ["open": "screen:lists", "lists": "ready"]), ("mac-lists-going", ["open": "screen:lists", "lists": "reading"]), ("mac-lists-failed", ["open": "screen:lists", "lists": "failed"]),
        ("mac-long-home", ["mock": "long"]), ("mac-long-title", ["open": "title:saito", "mock": "long"]), ("mac-long-player", ["open": "play:saito", "mock": "long"]),
        ("mac-downloads", ["open": "screen:downloads", "save": "saito"]),
        ("mac-agent-off", ["agentState": "off"]), ("mac-agent-connecting", ["agentState": "connecting"]), ("mac-agent-online", ["agentState": "online"]),
        ("mac-agent-offline", ["agentState": "offline"]), ("mac-agent-refused", ["agentState": "bad_token"]), ("mac-agent-replaced", ["agentState": "replaced"]),
        ("mac-agent-missing", ["agentState": "missing"]), ("mac-agent-http", ["agentState": "off", "agentHttp": "YES"]),
        ("mac-agent-settings", ["agentState": "online", "ownState": "online", "tab": "settings"]),
        ("mac-own-off", ["agentState": "off", "open": "screen:computers", "noComputers": "YES"]), ("mac-own-online", ["agentState": "online", "ownState": "online", "open": "screen:computers"]),
        ("mac-home-agent-off", ["agentState": "off", "hub": "YES", "homeState": "off", "open": "screen:computers"]), ("mac-home-agent-online", ["agentState": "off", "hub": "YES", "homeState": "online", "open": "screen:computers"]),
        ("mac-home-agent-wave", ["agentState": "off", "hub": "YES", "homeState": "wave", "open": "screen:computers"]), ("mac-home-agent-standby", ["agentState": "off", "hub": "YES", "homeState": "standby", "open": "screen:computers"]),
        ("mac-home-agent-unlinked", ["agentState": "off", "hub": "YES", "homeState": "unlinked", "open": "screen:computers"]), ("mac-home-agent-settings", ["agentState": "off", "hub": "YES", "homeState": "online", "tab": "settings"]),
        ("mac-own-refused", ["agentState": "off", "ownState": "bad_token", "open": "screen:computers"]),
    ] as [(String, [String: String])])
    func screen(_ name: String, _ args: [String: String]) async throws {
        if let only = env["ONLY"], !name.contains(only) { return }
        var d: [String: Any] = ["silent": true, "open": "", "tab": "", "q": "", "part": "", "lists": "", "spoil": false, "gate": false, "staff": false, "card": 0, "hold": true]
        if let server = env["SERVER"], let token = env["TOKEN"] { d["debugServer"] = server; d["debugToken"] = token } else { d["mock"] = "full" }
        if args["agentState"] != nil { d["mock"] = "agent"; d["open"] = args["tab"] == nil ? "screen:agent" : "" }
        d["agentHttp"] = false
        d["ownState"] = "off"
        (d["hub"], d["homeState"]) = (false, "off")
        d["noComputers"] = false
        for (k, v) in args { d[k] = v.hasSuffix(":") ? v + (env["SERIES"] ?? "saito") : v }
        UserDefaults.standard.register(defaults: d)
        let app = AppModel()
        let size = CGSize(width: 1280, height: 800)
        let window = NSWindow(contentRect: CGRect(origin: .init(x: -4000, y: 0), size: size), styleMask: [.titled, .fullSizeContentView, .resizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: .darkAqua)
        let host = NSHostingView(rootView: RootView().environment(app).frame(width: size.width, height: size.height))
        window.contentView = host
        window.orderBack(nil)
        try await Task.sleep(for: .seconds(6))
        #expect((app.me != nil) == (args["out"] == nil))
        if let id = args["save"], let api = app.api {
            let d: TitleDetail = try await api.get("/api/titles/\(id)")
            app.downloads.add(d.card, try await api.get("/api/titles/\(id)/episodes", ["season": "2"]) as [Episode], quality: .p720, audio: nil)
            try await Task.sleep(for: .seconds(4))
        }
        if let p = app.player {
            // На паузе управление остаётся на экране
            p.pause()
            try await Task.sleep(for: .seconds(1))
        }
        host.layoutSubtreeIfNeeded()
        let rep = try #require(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        // Слой видео в файл не рисуется и закрыл бы управление чёрным
        app.player?.surface.isHidden = true
        host.cacheDisplay(in: host.bounds, to: rep)
        try #require(rep.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: env["SHOTS"]!).appendingPathComponent("\(name).png"))
        await app.closePlayer()
        if args["save"] != nil { app.downloads.wipe() }
        window.close()
    }
}

/// Система возвращает окно на экран, и настоящий курсор над ним сам открывает и держит карточки. Это остаётся в стороне.
private final class AsideWindow: NSWindow {
    override func constrainFrameRect(_ frame: NSRect, to screen: NSScreen?) -> NSRect { frame }
}
