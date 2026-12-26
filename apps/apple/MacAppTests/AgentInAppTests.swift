import AppKit
@testable import DalyCinema
import SwiftUI
import Testing

private let env = ProcessInfo.processInfo.environment

/// Домашний агент в настоящем приложении: окно, строка меню, песочница. Тест живёт внутри DalyCinema.app,
/// поэтому управляет им сам и не просит у системы доступа к чужим окнам.
/// TEST_RUNNER_AGENT=1 — на встроенных данных; TEST_RUNNER_SERVER и TEST_RUNNER_TOKEN (администратор) — с настоящим
/// помощником; TEST_RUNNER_SOURCE — id источника с `viaAgent` на этом же компьютере; TEST_RUNNER_STAGE=on оставляет агента
/// включённым, off — выключает.
@MainActor
@Suite(.serialized)
struct AgentInAppTests {
    private var app: AppModel { AppDelegate.model! }
    private var window: NSWindow? { NSApp.windows.first { $0.identifier?.rawValue.hasPrefix("main") == true } }
    private var status: NSStatusItem? {
        NSApp.windows.lazy.filter { $0.className == "NSStatusBarWindow" }.compactMap { $0.value(forKey: "statusItem") as? NSStatusItem }.first(where: \.isVisible)
    }

    private func wait(_ what: String, _ seconds: Double = 20, _ ok: () async -> Bool) async throws {
        let end = Date.now + seconds
        while await !ok() {
            if Date.now > end { Issue.record("не дождались: \(what), агент — \(app.agent.status)"); throw CancellationError() }
            try await Task.sleep(for: .milliseconds(100))
        }
    }
    private func press(_ title: String) throws {
        let menu = try #require(status?.menu)
        menu.delegate?.menuNeedsUpdate?(menu)
        menu.performActionForItem(at: try #require(menu.items.firstIndex { $0.title == title }, "\(menu.items.map(\.title))"))
    }
    /// Снимок своего же окна: песочница пускает писать только к себе
    private func shot(_ view: NSView?, _ name: String) throws {
        let v = try #require(view), rep = try #require(v.bitmapImageRepForCachingDisplay(in: v.bounds))
        v.cacheDisplay(in: v.bounds, to: rep)
        // Матовые подложки окна в файл не попадают: кладём под них тёмный фон
        let back = NSImage(size: v.bounds.size, flipped: false) { r in NSColor(white: 0.12, alpha: 1).setFill(); r.fill(); return rep.draw(in: r) }
        let url = FileManager.default.temporaryDirectory.appending(path: "\(name).png")
        try #require(back.tiffRepresentation.flatMap(NSBitmapImageRep.init(data:))?.representation(using: .png, properties: [:])).write(to: url)
        print("SHOT \(url.path)")
    }
    private func texts(_ v: NSView?) -> [String] {
        guard let v else { return [] }
        let own = (v as? NSButton)?.title ?? (v as? NSTextField)?.stringValue
        return [own].compactMap(\.self).filter { !$0.isEmpty } + v.subviews.flatMap(texts)
    }
    /// Меню рисует себя, только пока открыто
    private func shotMenu(_ name: String) throws {
        let menu = try #require(status?.menu)
        @MainActor final class Box { var menu: NSMenu?; var image: Data?; var titles: [String] = [] }
        let box = Box()
        box.menu = menu
        let t = Timer(timeInterval: 0.6, repeats: false) { _ in
            MainActor.assumeIsolated {
                box.titles = box.menu!.items.map { $0.isSeparatorItem ? "—" : $0.title }
                if let v = NSApp.windows.first(where: { $0.isVisible && $0.className.contains("Menu") && !$0.className.contains("StatusBar") })?.contentView,
                   let rep = v.bitmapImageRepForCachingDisplay(in: v.bounds) {
                    v.cacheDisplay(in: v.bounds, to: rep)
                    box.image = rep.representation(using: .png, properties: [:])
                }
                print("WINDOWS \(NSApp.windows.filter(\.isVisible).map(\.className))")
                box.menu!.cancelTrackingWithoutAnimation()
            }
        }
        RunLoop.main.add(t, forMode: .eventTracking)
        menu.popUp(positioning: nil, at: NSPoint(x: 200, y: 600), in: nil)
        print("MENU \(name): \(box.titles)")
        if let d = box.image {
            let url = FileManager.default.temporaryDirectory.appending(path: "\(name).png")
            try d.write(to: url)
            print("SHOT \(url.path)")
        }
    }

    @Test(.enabled(if: env["AGENT"] != nil)) func windowAndMenu() async throws {
        UserDefaults.standard.register(defaults: ["agentState": "other", "silent": true, "open": "screen:agent"])
        await app.launch(with: APIClient(base: MockTransport.base, token: "mock", transport: MockTransport(scenario: "agent")))
        // Агент уже есть на другом компьютере: сначала вопрос
        try await wait("экран") { window != nil && app.agent.info != nil }
        try await Task.sleep(for: .seconds(1))
        #expect(status == nil)
        await app.agent.turnOn()
        try await wait("вопрос") { window?.attachedSheet != nil }
        try await Task.sleep(for: .milliseconds(600))
        // Системный вопрос в файл не рисуется, поэтому читаем его слова
        let words = texts(window?.attachedSheet?.contentView)
        print("ASK \(words)")
        for w in [AgentText.other("Mac mini в гостиной"), AgentText.otherNote, AgentText.connect, AgentText.cancel] { #expect(words.contains(w)) }
        try shot(window?.contentView, "agent-window")
        #expect(app.agent.asking?.host == "Mac mini в гостиной" && !app.agent.enabled)
        UserDefaults.standard.register(defaults: ["agentState": "online"])
        await app.agent.turnOn(replacing: true)
        app.agent.asking = nil
        try await wait("на связи") { app.agent.status == .online }
        try await wait("значок") { status != nil }
        try shotMenu("menu-online")

        let w = try #require(window)
        w.performClose(nil)
        try await wait("окно закрыто") { window?.isVisible != true }
        #expect(NSApp.activationPolicy() == .accessory && status != nil && app.agent.status == .online)
        try press("Приостановить")
        try await wait("пауза") { app.agent.status == .paused }
        try await Task.sleep(for: .milliseconds(300))
        try shotMenu("menu-paused")
        try press("Продолжить")
        try await wait("снова на связи") { app.agent.status == .online }
        try press("Открыть DalyCinema")
        try await wait("окно открыто") { window?.isVisible == true }
        #expect(NSApp.activationPolicy() == .regular)

        for s in ["connecting", "bad_token", "replaced"] {
            UserDefaults.standard.register(defaults: ["agentState": s])
            app.agent.pause(false)
            try await Task.sleep(for: .seconds(1))
            try shotMenu("menu-\(s)")
        }
        await app.agent.turnOff()
        try await Task.sleep(for: .seconds(1))
        #expect(status == nil)
    }

    // MARK: С настоящим помощником

    private var helper: pid_t? { (app.agent.runner as? AgentHost)?.pid }
    private func alive(_ pid: pid_t) -> Bool { kill(pid, 0) == 0 }
    private func enter() async throws {
        UserDefaults.standard.register(defaults: ["silent": true, "open": "screen:agent"])
        await app.launch(with: APIClient(base: try #require(URL(string: env["SERVER"]!)), token: env["TOKEN"]))
        try #require(app.me?.roles.contains(.admin) == true)
    }
    private struct Probe: Decodable, Sendable { var ok: Bool; var error: String? }
    private func probe() async throws -> Probe { try await app.api!.send("POST", "/api/admin/indexers/\(env["SOURCE"]!)/test") }
    private func online() async throws { try await wait("на связи") { app.agent.status == .online } }

    @Test(.enabled(if: env["STAGE"] == "on")) func realAgent() async throws {
        try await enter()
        // Прошлый прогон мог оборваться и оставить токен в связке ключей
        if app.agent.enabled { await app.agent.turnOff() }
        #expect(app.agent.available && !app.agent.enabled)
        await app.agent.turnOn()
        try await online()
        try await wait("источники") { app.agent.sources != nil && app.agent.info?.online == true }
        #expect(app.agent.sources?.map(\.name) == ["Через Mac"])
        #expect(app.agent.info?.host?.isEmpty == false)
        // Источник стоит на этом компьютере: пока не разрешили, агент к нему не ходит
        let shut = try await probe()
        print("LIVE без разрешения: \(shut)")
        #expect(!shut.ok)
        app.agent.allow(thisComputer: true)
        app.agent.allow(homeNetwork: true)
        try await online()
        try await wait("источник") { (try? await probe().ok) == true }
        try await wait("видно, что ходил") { app.agent.sources?.first?.seen == .init(host: "127.0.0.1", ok: true) }
        try await Task.sleep(for: .seconds(1))
        try shot(window?.contentView, "live-window")

        try #require(window).performClose(nil)
        try await wait("окно закрыто") { window?.isVisible != true }
        #expect(try await probe().ok && NSApp.activationPolicy() == .accessory)
        print("LIVE окно закрыто, источник отвечает")

        let old = try #require(helper)
        #expect(kill(old, SIGKILL) == 0)
        try await wait("подъём") { helper != nil && helper != old && app.agent.status == .online }
        try await wait("источник после падения") { (try? await probe().ok) == true }
        print("LIVE помощник упал и поднялся, источник отвечает")

        let last = try #require(helper)
        app.agent.pause(true)
        try await wait("отключился") { !alive(last) }
        let paused = try await probe()
        print("LIVE приостановлен: \(paused)")
        #expect(!paused.ok)
        app.agent.pause(false)
        try await online()
    }
    @Test(.enabled(if: env["STAGE"] == "off")) func turnOffReal() async throws {
        try await enter()
        #expect(app.agent.enabled && app.agent.thisComputer)
        try await online()
        let last = try #require(helper)
        await app.agent.turnOff()
        try await wait("вышел") { !alive(last) }
        #expect(Keychain.read(app.api!.base.absoluteString, service: Keychain.agent) == nil && !app.agent.thisComputer)
    }
}
