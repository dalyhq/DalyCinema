import XCTest

@MainActor
extension XCTestCase {
    /// Приложение на встроенных данных (`-mock`); ролик без звука, чтобы не зависеть от звуковой системы Mac.
    func start(_ args: String..., scenario: String = "full", language: Bool = false) -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-AppleLanguages", "(ru)", "-AppleLocale", "ru_RU", "-mock", scenario, "-mockUrl", "/v.m3u8"] + args
        // Приглашение к «Итогам года» сдвигает полки: его смотрит своя проверка
        if !args.contains("-recap") { app.launchArguments += ["-recap", "NO"] }
        // Язык, выбранный прежним прогоном, не в счёт. Ключ запуска важнее выбора на экране, поэтому `language` его убирает
        if !language { app.launchArguments += ["-language", ""] }
        // Порт 4699 занят другим прогоном: TEST_RUNNER_MOCK_BASE=http://127.0.0.1:<порт>
        if let base = ProcessInfo.processInfo.environment["MOCK_BASE"] { app.launchArguments += ["-mockBase", base] }
        app.launch()
        return app
    }
    /// Снимок кладётся в $SHOTS (TEST_RUNNER_SHOTS=… xcodebuild test), без неё — во вложения отчёта.
    /// Папка — вне «Документов»: туда система не пустит прогон без разрешения, и он повиснет.
    func shot(_ name: String) {
        let s = XCUIScreen.main.screenshot()
        if let dir = ProcessInfo.processInfo.environment["SHOTS"] {
            let prefix = ProcessInfo.processInfo.environment["PREFIX"] ?? ""
            try? s.pngRepresentation.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(prefix)\(name).png"))
        } else {
            let a = XCTAttachment(screenshot: s)
            a.name = name
            a.lifetime = .keepAlways
            add(a)
        }
    }
    func pause(_ s: Double) { RunLoop.current.run(until: .now + s) }
}
