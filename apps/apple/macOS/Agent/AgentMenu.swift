import AppKit
import SwiftUI

/// Значок в строке меню: пока агент включён, даже если окно закрыто.
struct AgentMenu: View {
    let agents: [AgentModel]
    let home: HomeAgent
    let open: () -> Void
    /// Отказали — приостанавливать нечего, что делать, сказано в настройках
    private var alive: [AgentModel] { agents.filter { $0.enabled && !$0.status.isTrouble } }
    var body: some View {
        ForEach(agents.filter(\.enabled), id: \.kind) { Text("\(AgentText.title($0.kind)): \(AgentText.status($0.status).lowercased())") }
        if home.holds { Text("\(HomeText.title): \(AgentText.status(home.status).lowercased())") }
        Divider()
        Button(AgentText.open, action: open)
        if alive.contains(where: { $0.status != .paused }) || (homeAlive && home.status != .paused) {
            Button(AgentText.pause) { pause(true) }
        } else if !alive.isEmpty || homeAlive { Button(AgentText.resume) { pause(false) } }
        Divider()
        Button(AgentText.quit) { NSApp.terminate(nil) }
    }

    private var homeAlive: Bool { home.holds && !home.status.isTrouble }
    private func pause(_ on: Bool) {
        alive.forEach { $0.pause(on) }
        if homeAlive { home.pause(on) }
    }

    /// Значок один на всех: беда любого видна, иначе хватает того, кто на связи
    static func overall(_ agents: [AgentModel], _ home: HomeAgent) -> AgentModel.Status {
        let on = agents.filter(\.enabled).map(\.status) + (home.holds ? [home.status] : [])
        return on.first(where: \.isTrouble) ?? on.first { $0 == .online } ?? on.first ?? .off
    }

    /// Знак «Проектор». Не на связи — бледный, отказали — с восклицанием: цветом строку меню не будоражим.
    static func icon(_ status: AgentModel.Status) -> NSImage {
        let refused = status.isTrouble
        let image = NSImage(size: NSSize(width: refused ? 23 : 18, height: 18), flipped: true) { _ in
            guard let c = NSGraphicsContext.current?.cgContext else { return false }
            c.setFillColor(CGColor(gray: 0, alpha: status == .online || refused ? 1 : 0.45))
            c.addPath(Glyph().path(in: CGRect(x: -2, y: -2, width: 22, height: 22)).cgPath)
            if refused {
                c.addPath(CGPath(roundedRect: CGRect(x: 20, y: 4, width: 2, height: 6.5), cornerWidth: 1, cornerHeight: 1, transform: nil))
                c.addEllipse(in: CGRect(x: 19.9, y: 12, width: 2.2, height: 2.2))
            }
            c.fillPath()
            return true
        }
        image.isTemplate = true
        image.accessibilityDescription = "DalyCinema: \(AgentText.status(status).lowercased())"
        return image
    }
}

/// Окно и приложение живут отдельно, пока включён агент: закрыли окно — остаётся значок, без места в Dock.
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    static var model: AppModel?
    private var agentOn: Bool { Self.model?.agents.contains(where: \.enabled) == true || Self.model?.homeAgent.holds == true }

    func application(_ a: NSApplication, didRegisterForRemoteNotificationsWithDeviceToken t: Data) { Self.model?.push.registered(.success(t)) }
    func application(_ a: NSApplication, didFailToRegisterForRemoteNotificationsWithError e: any Error) { Self.model?.push.registered(.failure(e)) }
    func applicationDidFinishLaunching(_ n: Notification) {
        if let m = Self.model { m.push.listen(m) }
        // Запустила система при входе: окна никто не просил
        let quiet = NSAppleEventManager.shared().currentAppleEvent?.paramDescriptor(forKeyword: keyAEPropData)?.enumCodeValue == keyAELaunchedAsLogInItem
        NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: nil, queue: .main) { [weak self] n in
            let window = n.object as? NSWindow
            MainActor.assumeIsolated {
                guard let self, Self.isMain(window), self.agentOn else { return }
                NSApp.setActivationPolicy(.accessory)
                // Кино без окна не продолжается
                if let m = Self.model, m.playerVisible { Task { await m.closePlayer() } }
            }
        }
        // Окна может и не быть, а помощника поднять нужно
        Task { await Self.model?.launch() }
        // Вторая очередь: к этому времени уже известно, включён ли агент
        Task {
            guard quiet, let m = Self.model else { return }
            await m.homeAgent.known()
            if agentOn || m.homeAgent.enabled { NSApp.windows.first(where: Self.isMain)?.close() }
        }
    }
    func applicationShouldTerminateAfterLastWindowClosed(_ app: NSApplication) -> Bool { !agentOn }
    func applicationWillTerminate(_ n: Notification) {
        Self.model?.agents.forEach { $0.quit() }
        Self.model?.homeAgent.quit()
    }

    private static func isMain(_ w: NSWindow?) -> Bool { w?.identifier?.rawValue.hasPrefix("main") == true }
}
