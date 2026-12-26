import XCTest

/// Фильтры каталога и свои полки на iPhone и iPad.
@MainActor
final class HandFilterTests: XCTestCase {
    override func setUp() async throws { continueAfterFailure = true; XCUIDevice.shared.orientation = .portrait }
    private var phone: Bool { UIDevice.current.userInterfaceIdiom == .phone }
    private func labeled(_ app: XCUIApplication, _ text: String) -> XCUIElement { app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", text)).firstMatch }
    private func movies(_ scenario: String = "full") -> XCUIApplication {
        let app = start("-tab", phone ? "library" : "movies", scenario: scenario)
        XCTAssert(app.staticTexts["Сейчас смотрят"].waitForExistence(timeout: 10)); pause(1.5)
        return app
    }

    /// От кнопки над полками до сохранённой полки: выбрать, снять метку, сохранить, найти в разделе и на главной, удалить.
    func testFilterToShelf() {
        let app = movies(); shot("filter-section")
        app.buttons["Подобрать по\u{A0}фильтрам"].tap()
        XCTAssert(app.buttons["Драма"].waitForExistence(timeout: 4)); pause(0.6)
        app.buttons["Драма"].tap(); app.buttons["Мистика"].tap(); pause(1); shot("filter-sheet")
        XCTAssert(app.buttons["Драма"].isSelected)
        XCTAssertFalse(app.staticTexts["Выход"].exists)
        app.swipeUp(); pause(0.5)
        app.buttons["7"].tap(); pause(1); shot("filter-sheet-more")
        labeled(app, "Показать").tap(); pause(1.5); shot("filter-chips")
        // Полки раздела уступили место найденному
        XCTAssertFalse(app.staticTexts["Сейчас смотрят"].exists)
        XCTAssert(app.buttons["Убрать: Драма"].isHittable)
        app.buttons["Убрать: Мистика"].tap(); pause(1)
        XCTAssertFalse(app.buttons["Убрать: Мистика"].exists)

        app.buttons["Сохранить как полку"].tap()
        let name = app.textFields["Название полки"]
        XCTAssert(name.waitForExistence(timeout: 4)); pause(0.6)
        XCTAssertEqual(name.value as? String, "Драма, оценка от\u{A0}7"); shot("shelf-save")
        app.switches.firstMatch.switches.firstMatch.tap()
        app.buttons["Сохранить"].tap(); pause(2)
        XCTAssertFalse(app.buttons["Сохранить как полку"].exists)
        app.buttons["Сбросить"].tap(); pause(1.5)
        for _ in 0..<5 where !app.staticTexts["Драма, оценка от\u{A0}7"].isHittable { app.swipeUp(velocity: .slow); pause(0.5) }
        shot("shelf-in-section")
        let more = app.buttons["Действия с\u{A0}полкой «Драма, оценка от\u{A0}7»"]
        XCTAssert(more.exists)
        more.tap(); pause(0.8); shot("shelf-menu")
        app.buttons["Изменить отбор"].tap(); pause(2); shot("shelf-open")
        XCTAssert(app.buttons["Убрать: Драма"].exists && !app.buttons["Сохранить"].exists)
        app.buttons["Убрать: Драма"].tap(); pause(1)
        app.buttons["Сохранить"].tap(); pause(0.6); shot("shelf-change")
        labeled(app, "Изменить полку").tap(); pause(1.5)
        XCTAssertFalse(app.buttons["Сохранить"].exists)
    }

    func testAllShelves() {
        let app = start("-open", "screen:shelves"); pause(3); shot("shelves")
        XCTAssert(app.staticTexts["Мистика на вечер"].exists)
        app.buttons["Действия с\u{A0}полкой «Мистика на вечер»"].tap(); pause(0.6)
        app.buttons["Удалить полку"].tap(); pause(0.8); shot("shelf-remove")
        app.buttons["Удалить"].tap()
        XCTAssert(app.staticTexts["Мистика на вечер"].waitForNonExistence(timeout: 4))
    }

    /// Медиатека: озвучка есть только здесь, а условие с сайта, которого в приложении нет, видно и не теряется.
    func testLibrary() {
        let app = movies()
        app.buttons["На\u{A0}сервере"].tap(); pause(2); shot("filter-server")
        app.buttons["Подобрать по\u{A0}фильтрам"].tap(); pause(1); app.swipeUp(); app.swipeUp(); pause(0.6); shot("filter-server-sheet")
        XCTAssert(app.buttons["Есть озвучка"].isHittable)
        app.buttons["Закрыть"].tap(); pause(1)
        app.buttons["Действия с\u{A0}полкой «Мистика на вечер»"].tap(); pause(0.6)
        app.buttons["Изменить отбор"].tap(); pause(2); shot("shelf-from-site")
        XCTAssert(app.buttons["Убрать: HDR"].exists)
    }

    /// Прежний сервер: один жанр, один год и ничего, что он бы не понял.
    func testOldServer() {
        let app = movies("old")
        XCTAssertFalse(app.buttons["Подобрать по\u{A0}фильтрам"].exists)
        for _ in 0..<8 where !app.buttons["Жанр"].isHittable { app.swipeUp(); pause(0.4) }
        XCTAssertFalse(labeled(app, "Фильтры").exists)
        app.buttons["Жанр"].tap(); pause(1); app.buttons["Мистика"].tap(); pause(1.5); shot("filter-old")
        XCTAssert(app.buttons["Убрать: Мистика"].exists && !app.buttons["Сохранить как полку"].exists)
    }
}
