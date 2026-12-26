import XCTest

/// Верхняя полка на главном экране Apple TV: полку рисует система, поэтому нужны вошедшее приложение и живой сервер
/// (`TEST_RUNNER_SHELF_SERVER`, `TEST_RUNNER_SHELF_TOKEN`). Без них проверка пропускается.
@MainActor
final class TVShelfTests: XCTestCase {
    private let remote = XCUIRemote.shared
    override func setUp() async throws { continueAfterFailure = true }

    func testShelf() throws {
        let env = ProcessInfo.processInfo.environment
        guard let server = env["SHELF_SERVER"], let token = env["SHELF_TOKEN"] else { throw XCTSkip("нужен живой сервер") }
        let app = XCUIApplication()
        app.launchArguments = ["-debugServer", server, "-debugToken", token, "-silent", "YES", "-AppleLanguages", "(ru)", "-AppleLocale", "ru"]
        app.launch(); pause(8)
        remote.press(.home); pause(8)
        // Вверх — во весь экран, затем кнопки. Из полного экрана главный экран открывается сразу им же
        remote.press(.up); for i in 1...4 { pause(0.6); shot("shelf-\(i)") }
        remote.press(.right); for i in 5...7 { pause(0.6); shot("shelf-\(i)") }
        remote.press(.select); pause(1.5); shot("shelf-actions")
        remote.press(.select)
        XCTAssert(app.wait(for: .runningForeground, timeout: 10)); pause(8); shot("shelf-played")
        remote.press(.home); pause(4); shot("shelf-again")
    }
}
