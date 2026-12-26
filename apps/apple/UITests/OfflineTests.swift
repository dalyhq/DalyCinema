import XCTest

/// Скачать, остаться без сервера, досмотреть. Файл — /offline.mp4 с http://127.0.0.1:4699 (scripts/mock-video.sh).
@MainActor
final class OfflineTests: XCTestCase {
    override func setUp() async throws { continueAfterFailure = false; XCUIDevice.shared.orientation = .portrait }
    private var phone: Bool { UIDevice.current.userInterfaceIdiom == .phone }
    private func labeled(_ app: XCUIApplication, _ text: String) -> XCUIElement { app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", text)).firstMatch }
    private func containing(_ app: XCUIApplication, _ text: String) -> XCUIElement { app.buttons.matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch }

    func testOffline() {
        var app = start("-open", "title:saito")
        // Сезон: качество и озвучка выбираются один раз
        let save = app.buttons["Скачать"].firstMatch
        XCTAssert(save.waitForExistence(timeout: 12)); pause(1.5); shot("offline-title")
        save.tap()
        XCTAssert(labeled(app, "720p").waitForExistence(timeout: 6)); shot("offline-sheet")
        labeled(app, "Весь сезон").tap(); labeled(app, "720p").tap(); app.swipeUp(); pause(0.6); shot("offline-sheet-season")
        labeled(app, "Скачать 11").tap()
        XCTAssert(app.buttons["Загрузки"].firstMatch.waitForExistence(timeout: 5))
        app.buttons["Загрузки"].firstMatch.tap(); pause(1.5); shot("offline-loading")
        // Дождались: у каждой серии — размер
        let ready = containing(app, "осталось")
        XCTAssert(ready.waitForExistence(timeout: 40))
        for _ in 0..<40 where app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'готовит' OR label CONTAINS 'очереди'")).count > 0 { pause(1) }
        pause(2); shot("offline-ready")

        // Сервера нет: приложение открывается на скачанном
        app.terminate()
        app = start("-keepDownloads", scenario: "offline")
        XCTAssert(app.staticTexts["Нет связи с\u{A0}сервером"].waitForExistence(timeout: 12)); pause(1); shot("offline-alone")
        let eighth = containing(app, "Станция, которой нет")
        for _ in 0..<4 where !(eighth.exists && eighth.isHittable) { app.swipeUp(velocity: .slow); pause(0.5) }
        eighth.tap()
        // Отметки сохранены рядом: опенинг пропускается и без сети
        let skip = labeled(app, "Пропустить опенинг")
        XCTAssert(skip.waitForExistence(timeout: 10)); shot("offline-player")
        skip.tap(); pause(4); shot("offline-player-after")
        if !app.buttons["Закрыть плеер"].isHittable { app.coordinate(withNormalizedOffset: .init(dx: 0.5, dy: 0.12)).tap() }
        app.buttons["Закрыть плеер"].tap()
        XCTAssert(containing(app, "осталось").waitForExistence(timeout: 6)); pause(1); shot("offline-place")

        // Связь вернулась: место ушло, скачанное на месте
        app.terminate()
        app = start("-keepDownloads", "-open", "screen:downloads")
        XCTAssert(containing(app, "осталось").waitForExistence(timeout: 12))
        let all = app.buttons["Удалить всё"]
        for _ in 0..<6 where !(all.exists && all.isHittable) { app.swipeUp(); pause(0.5) }
        shot("offline-bottom"); all.tap(); pause(0.6)
        app.buttons["Удалить"].firstMatch.tap()
        XCTAssert(app.staticTexts["Здесь будет скачанное"].waitForExistence(timeout: 6)); shot("offline-empty")
    }
}
