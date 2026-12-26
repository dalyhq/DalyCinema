import AppKit
@testable import DalyCinema
import SwiftUI
import Testing

/// Панели плеера в настоящем окне: щелчки идут через само окно, вместе с его шапкой. Без неё крестик казался рабочим.
@MainActor
@Suite(.serialized, .enabled(if: ProcessInfo.processInfo.environment["PLAYER"] != nil))
struct PlayerPanelTests {
    private var app: AppModel { AppDelegate.model! }
    private func window() throws -> NSWindow { try #require(NSApp.windows.first { $0.identifier?.rawValue.hasPrefix("main") == true }) }

    /// x — от правого края, y — от верхнего
    private func click(right x: CGFloat, top y: CGFloat) async throws {
        let w = try window(), size = w.frame.size
        let at = NSPoint(x: size.width - x, y: size.height - y)
        let hit = w.contentView?.superview?.hitTest(at)
        print("HIT \(x) \(y): \(hit.map { String(describing: type(of: $0)) } ?? "-") frame \(size) layout \(w.contentLayoutRect) toolbar \(String(describing: w.toolbar?.isVisible))")
        for t in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            w.sendEvent(try #require(NSEvent.mouseEvent(with: t, location: at, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)))
            try await Task.sleep(for: .milliseconds(80))
        }
        try await Task.sleep(for: .milliseconds(700))
    }
    private func shot(_ name: String) throws {
        let v = try #require(try window().contentView), rep = try #require(v.bitmapImageRepForCachingDisplay(in: v.bounds))
        app.player?.surface.isHidden = true
        v.cacheDisplay(in: v.bounds, to: rep)
        let url = FileManager.default.temporaryDirectory.appending(path: "\(name).png")
        try #require(rep.representation(using: .png, properties: [:])).write(to: url)
        print("SHOT \(url.path)")
    }

    @Test func panels() async throws {
        UserDefaults.standard.register(defaults: ["silent": true, "open": "play:saito"])
        await app.launch(with: APIClient(base: MockTransport.base, token: "mock", transport: MockTransport(scenario: "full")))
        try await Task.sleep(for: .seconds(5))
        #expect(app.player != nil)
        app.player?.pause()
        let w = try window()
        w.setContentSize(NSSize(width: 1280, height: 800))
        try await Task.sleep(for: .seconds(1)); try shot("panel-0")
        let bottom = w.frame.height
        try await click(right: 98, top: bottom - 40); try shot("panel-1-settings")
        // Первая строка — «Качество», до низа карточки 70, под ней ещё четыре по 44
        try await click(right: 200, top: bottom - 70 - 6 - 44 * 4.5); try shot("panel-2-quality")
        try await click(right: 900, top: 300); try shot("panel-3-closed")
        try await click(right: 230, top: bottom - 40); try shot("panel-4-tracks")
        try await click(right: 34, top: 36 + w.frame.height - w.contentLayoutRect.height); try shot("panel-5-crossed")
        await app.closePlayer()
    }
}
