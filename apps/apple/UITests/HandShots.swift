import XCTest

/// Снимки для App Store с демо-сервера. Запускает ops/app-store/shoot.mjs: он заводит гостя, ставит места просмотра и держит
/// второго человека в комнате. Без его переменных тест пропускается.
@MainActor
final class HandShots: XCTestCase {
    private let env = ProcessInfo.processInfo.environment

    private func open(_ args: String...) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-AppleLanguages", "(\(env["TONGUE"]!))", "-AppleLocale", env["TONGUE"]!, "-debugServer", env["SERVER"]!, "-debugToken", env["TOKEN"]!, "-silent", "YES"] + args
        app.launch()
        return app
    }
    private func turn(_ o: UIDeviceOrientation) { XCUIDevice.shared.orientation = o; pause(1.5) }
    /// Кнопки плеера сами прячутся: касание сбоку возвращает их перед снимком
    private func controls(_ app: XCUIApplication, _ button: String) -> XCUIElement {
        // Неразрывные пробелы в подписи стоят не так, как в словаре
        let b = app.buttons.matching(NSPredicate(format: "label MATCHES %@", button.replacingOccurrences(of: " ", with: "\\s"))).firstMatch
        for _ in 0..<3 where !b.exists { app.coordinate(withNormalizedOffset: .init(dx: 0.2, dy: 0.3)).tap(); pause(0.6) }
        return b
    }

    /// Ждёт, пока время в плеере пойдёт: на занятом компьютере видео открывается дольше, и на снимок попал бы кружок загрузки
    private func playing(_ app: XCUIApplication) {
        let clock = app.staticTexts.matching(NSPredicate(format: "label MATCHES %@", "\\d+:\\d\\d")).firstMatch
        for _ in 0..<20 {
            _ = controls(app, env["TRACKS"]!)
            let was = clock.exists ? clock.label : ""; pause(1.2)
            if !was.isEmpty, clock.exists, clock.label != was { return }
        }
        XCTFail("видео не пошло")
    }
    /// Касание могло попасть в уже спрятанную кнопку и лишь вернуть её на экран
    private func panel(_ app: XCUIApplication, _ button: String) {
        for _ in 0..<4 where !app.buttons[env["CLOSE"]!].exists { controls(app, button).tap(); pause(1.5) }
    }

    func testShots() throws {
        guard env["TOKEN"] != nil, env["TONGUE"] != nil else { throw XCTSkip("нет гостя") }
        let pad = UIDevice.current.userInterfaceIdiom == .pad, stand: UIDeviceOrientation = pad ? .landscapeLeft : .portrait
        let tracks = env["TRACKS"]!, together = env["TOGETHER"]!
        turn(stand)
        var app = open(); _ = app.scrollViews.firstMatch.waitForExistence(timeout: 30); pause(7); shot("01-home")

        app = open("-open", "play:\(env["PLAY"]!)"); turn(.landscapeLeft); pause(4); playing(app)
        _ = controls(app, tracks); shot("02-player")
        app = open("-open", "join:\(env["ROOM"]!)"); pause(4); playing(app)
        panel(app, together); pause(1); shot("03-together")
        app = open("-open", "play:\(env["TITLE"]!)"); pause(4); playing(app)
        panel(app, tracks); shot("04-tracks")

        turn(stand)
        app = open("-open", "title:\(env["TITLE"]!)"); pause(6); shot("05-title")
        app = open("-tab", pad ? "movies" : "library"); pause(6); shot("06-catalog")
        app.terminate()
        turn(.portrait)
    }
}
