import AppKit
@testable import DalyCinema
import SwiftUI
import Testing

private let env = ProcessInfo.processInfo.environment

/// Снимки Mac для App Store: приложение встаёт на нужный экран и ждёт, а снимает окно снаружи ops/app-store/shoot.mjs —
/// изнутри песочницы картинка видео в снимок не попадает. TEST_RUNNER_SCENE — ключ `-open`, TEST_RUNNER_PRESS — сколько
/// точек от правого края до кнопки плеера, которую нажать.
@MainActor
@Suite(.enabled(if: env["SCENE"] != nil))
struct StoreShots {
    @Test func stand() async throws {
        let app = AppDelegate.model!
        UserDefaults.standard.register(defaults: ["silent": true, "open": env["SCENE"]!, "tab": env["TAB"] ?? ""])
        await app.launch(with: APIClient(base: try #require(URL(string: env["SERVER"]!)), token: env["TOKEN"]))
        let w = try #require(NSApp.windows.first { $0.identifier?.rawValue.hasPrefix("main") == true })
        // Окно встаёт сбоку от курсора: под ним открылась бы подсказка
        let mouse = NSEvent.mouseLocation.x, wide = NSScreen.main?.frame.width ?? 1512
        w.setFrame(NSRect(x: mouse > wide / 2 ? mouse - 1300 : mouse + 20, y: 60, width: 1280, height: 800), display: true)
        Self.alwaysActive()
        w.orderFrontRegardless()
        NotificationCenter.default.post(name: NSWindow.didBecomeMainNotification, object: w)
        NotificationCenter.default.post(name: NSWindow.didBecomeKeyNotification, object: w)
        try await Task.sleep(for: .seconds(8))
        // На паузе кнопки не прячутся
        if let p = app.player { p.pause(); try await Task.sleep(for: .seconds(1.5)) }
        if let x = env["PRESS"].flatMap(Double.init) {
            for t in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
                w.sendEvent(try #require(NSEvent.mouseEvent(with: t, location: NSPoint(x: w.frame.width - x, y: 40), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)))
                try await Task.sleep(for: .milliseconds(80))
            }
            try await Task.sleep(for: .seconds(1.5))
        }
        app.player?.play()
        try await Task.sleep(for: .milliseconds(700))
        print("ОКНО \(w.windowNumber) \(w.frame.size)")
        try await Task.sleep(for: .seconds(4))
        await app.closePlayer()
    }

    /// Окно рисует себя активным, не отбирая клавиатуру у того, кто работает за компьютером
    private static func alwaysActive() {
        let yes: @convention(block) (AnyObject) -> Bool = { _ in true }
        for name in ["isKeyWindow", "isMainWindow", "_hasActiveAppearance", "_hasKeyAppearance", "_hasMainAppearance"] {
            if let m = class_getInstanceMethod(NSWindow.self, NSSelectorFromString(name)) { method_setImplementation(m, imp_implementationWithBlock(yes)) }
        }
    }
}
