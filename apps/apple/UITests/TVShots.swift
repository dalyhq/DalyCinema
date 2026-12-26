import XCTest

/// То же, что `HandShots`, для Apple TV: снимки для App Store с демо-сервера, запускает ops/app-store/shoot.mjs.
@MainActor
final class TVShots: XCTestCase {
    private let env = ProcessInfo.processInfo.environment
    private func press(_ b: XCUIRemote.Button, _ times: Int = 1) { for _ in 0..<times { XCUIRemote.shared.press(b); pause(0.5) } }
    private func open(_ args: String...) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-AppleLanguages", "(\(env["TONGUE"]!))", "-AppleLocale", env["TONGUE"]!, "-debugServer", env["SERVER"]!, "-debugToken", env["TOKEN"]!, "-silent", "YES"] + args
        app.launch()
        return app
    }

    /// Ждёт, пока видео откроется: на занятом компьютере на снимок попал бы кружок загрузки
    private func opened(_ app: XCUIApplication) {
        pause(5)
        for _ in 0..<25 where app.activityIndicators.firstMatch.exists { pause(1) }
        pause(2.5)
    }

    func testShots() throws {
        guard env["TOKEN"] != nil, env["TONGUE"] != nil else { throw XCTSkip("нет гостя") }
        let home = open(); _ = home.scrollViews.firstMatch.waitForExistence(timeout: 30); pause(7); press(.down); pause(1.5); shot("01-home")
        press(.down); press(.right); pause(1.5); shot("02-shelves")
        _ = open("-open", "title:\(env["TITLE"]!)"); pause(7); shot("03-title")
        opened(open("-open", "play:\(env["PLAY"]!)")); press(.playPause); pause(1.5); shot("04-player")
        opened(open("-open", "join:\(env["ROOM"]!)")); shot("05-together")
        _ = open("-tab", "movies"); pause(6); press(.down); pause(1.5); shot("06-catalog")
    }
}
