import XCTest

/// Складной iPhone Duo. Шарнир и поворот из проверки не меняются, поэтому её запускают на каждом положении: закрытом, полураскрытом и раскрытом.
@MainActor
final class DuoTests: XCTestCase {
    override func setUp() async throws {
        continueAfterFailure = true
        let s = XCUIScreen.main.screenshot().image.size
        // Обычный телефон вдвое выше своей ширины
        try XCTSkipIf(UIDevice.current.userInterfaceIdiom != .phone || max(s.width, s.height) / min(s.width, s.height) > 1.8, "нужен iPhone Duo")
    }
    /// Снимок и «видно ли» здесь считаются по внешнему экрану, даже погашенному. Поэтому снимает запустивший: файл-просьба ждёт, пока её не уберут
    private func ask(_ name: String) {
        guard let dir = ProcessInfo.processInfo.environment["SHOTS"] else { return }
        let ask = URL(fileURLWithPath: dir).appendingPathComponent("\(name).ask")
        try? Data().write(to: ask)
        for _ in 0..<30 where FileManager.default.fileExists(atPath: ask.path) { pause(0.2) }
    }
    /// Управление гаснет само: показать, если уже ушло
    private func controls(_ app: XCUIApplication, _ name: String) -> XCUIElement {
        let b = app.buttons[name]
        if !b.exists { app.coordinate(withNormalizedOffset: .init(dx: 0.25, dy: 0.3)).tap(); pause(0.7) }
        return b
    }

    func testPlayer() {
        let app = start("-open", "play:saito", "-hold", "YES")
        XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 12))
        let stop = app.buttons["Пауза"]
        XCTAssert(stop.waitForExistence(timeout: 8)); stop.tap()
        pause(1); ask("player")
        XCTAssert(app.buttons["Закрыть плеер"].exists && app.buttons["Смотреть"].exists)
        if app.buttons["Озвучка и субтитры"].exists {
            for (button, file) in [("Серии", "episodes"), ("Озвучка и субтитры", "tracks"), ("Вместе", "together"), ("Настройки просмотра", "settings")] where app.buttons[button].exists {
                controls(app, button).tap(); pause(1); ask("player-\(file)")
                if app.buttons["Закрыть панель"].exists { app.buttons["Закрыть панель"].tap(); pause(0.6) } else { app.coordinate(withNormalizedOffset: .init(dx: 0.25, dy: 0.3)).tap(); pause(0.6) }
            }
        } else {
            for tab in ["Вместе", "Настройки"] where app.buttons[tab].exists { app.buttons[tab].tap(); pause(1); ask("player-\(tab == "Вместе" ? "together" : "settings")") }
        }
        controls(app, "Закрыть плеер").tap(); pause(2); ask("player-after")
    }
}
