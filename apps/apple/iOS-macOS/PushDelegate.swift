#if !os(macOS)
import SwiftUI

/// Адрес для уведомлений Apple отдаёт только делегату.
@MainActor final class PushDelegate: NSObject, UIApplicationDelegate {
    static var model: AppModel?
    func application(_ a: UIApplication, didFinishLaunchingWithOptions o: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        if let m = Self.model { m.push.listen(m) }
        return true
    }
    /// Скачалось, пока приложение спало: окна может и не быть
    func application(_ a: UIApplication, handleEventsForBackgroundURLSession id: String, completionHandler done: @escaping () -> Void) {
        guard let m = Self.model else { return done() }
        m.downloads.woke(id, done)
        Task { await m.launch() }
    }
    func application(_ a: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken t: Data) { Self.model?.push.registered(.success(t)) }
    func application(_ a: UIApplication, didFailToRegisterForRemoteNotificationsWithError e: any Error) { Self.model?.push.registered(.failure(e)) }
}

@MainActor enum Theme {
    /// Заголовки навигации — тем же шрифтом
    static func apply() {
        let bar = UINavigationBar.appearance()
        if let f = UIFont(name: "Onest-SemiBold", size: 17) { bar.titleTextAttributes = [.font: f] }
        if let f = UIFont(name: "Onest-Bold", size: 32) { bar.largeTitleTextAttributes = [.font: f] }
    }
}
#endif
