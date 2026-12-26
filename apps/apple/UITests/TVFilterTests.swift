import XCTest

/// Фильтры и свои полки на телевизоре: полки видны, основные поля — под пультом.
@MainActor
final class TVFilterTests: XCTestCase {
    private let remote = XCUIRemote.shared
    override func setUp() async throws { continueAfterFailure = true }
    private func press(_ b: XCUIRemote.Button, _ times: Int = 1) { for _ in 0..<times { remote.press(b); pause(0.45) } }

    func testOwnShelf() {
        let app = start("-tab", "movies"); pause(4)
        let shelf = app.staticTexts["Мистика на вечер"]
        XCTAssert(shelf.exists)
        for _ in 0..<8 where !shelf.isHittable || shelf.frame.minY > 700 { press(.down) }
        pause(1); shot("shelf")
        // Последняя карточка ряда открывает полку целиком
        press(.down); press(.right, 6); pause(0.5)
        let all = app.buttons["Мистика на вечер: показать все"]
        if !all.hasFocus { press(.up); press(.right, 6) }
        XCTAssert(all.hasFocus)
        press(.select); pause(3); shot("shelf-open")
        XCTAssert(app.buttons["Оценка"].exists && app.buttons["Длина"].exists)
    }

    func testRating() {
        let app = start("-open", "explore:all"); pause(4)
        let item = app.descendants(matching: .any)["Оценка от\u{A0}8"].firstMatch
        // Фокус приходит под вкладку, поэтому считаем от левого края
        press(.down); press(.left, 5); press(.right, 3); shot("filters")
        press(.select); XCTAssert(item.waitForExistence(timeout: 3)); pause(0.5); press(.down, 3); shot("filter-rating")
        press(.select); XCTAssert(app.buttons["Сбросить"].waitForExistence(timeout: 4)); pause(1); shot("filter-picked")
        // Сетка сменилась, а фокус остался на поле: меню открывается снова
        press(.select); XCTAssert(item.waitForExistence(timeout: 3))
    }
}
