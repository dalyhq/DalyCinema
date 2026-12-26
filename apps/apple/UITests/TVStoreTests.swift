import XCTest

/// То же, что `HandStoreTests`, но с пульта: вход, сервер без загрузок, аккаунт, жалобы.
@MainActor
final class TVStoreTests: XCTestCase {
    private let remote = XCUIRemote.shared
    override func setUp() async throws { continueAfterFailure = true }
    private func press(_ b: XCUIRemote.Button, _ times: Int = 1) { for _ in 0..<times { remote.press(b); pause(0.45) } }
    /// В списках настроек фокус держит вся строка, а не кнопка внутри
    private func focused(_ app: XCUIApplication, _ label: String) -> Bool {
        let any = app.descendants(matching: .any), text = NSPredicate(format: "label BEGINSWITH %@", label), now = NSPredicate(format: "hasFocus == true")
        return any.matching(now).matching(text).firstMatch.exists || any.matching(now).containing(text).firstMatch.exists
    }
    private func reach(_ app: XCUIApplication, _ label: String, _ b: XCUIRemote.Button, _ most: Int = 10) {
        for _ in 0..<most where !focused(app, label) { press(b) }
        XCTAssert(focused(app, label), "фокус не дошёл: \(label)")
    }
    private func text(_ app: XCUIApplication, _ start: String) -> XCUIElement { app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", start)).firstMatch }

    func testDemo() {
        let app = start("-gate", "YES", scenario: "demo")
        let demo = app.buttons["Попробовать демо"]
        XCTAssert(demo.waitForExistence(timeout: 10)); pause(2); shot("tv-server")
        reach(app, "Политика", .down)
        press(.select); pause(1.5); shot("tv-policy")
        XCTAssert(text(app, "cinema.daly.rest/privacy").exists)
        press(.menu); pause(1); reach(app, "Попробовать демо", .up, 2); press(.select)
        XCTAssert(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Подробнее'")).firstMatch.waitForExistence(timeout: 10)); pause(2); shot("tv-demo-home")
    }
    func testLoginWays() {
        let app = start("-guest", "YES", scenario: "demo")
        let byName = app.buttons["По\u{A0}имени и\u{A0}паролю"]
        XCTAssert(byName.waitForExistence(timeout: 10)); pause(2); shot("tv-login")
        reach(app, "По\u{A0}имени", .left); press(.select); pause(1.5); shot("tv-name")
        XCTAssert(app.textFields["Имя"].exists && app.secureTextFields["Пароль"].exists)
        press(.menu); pause(1); reach(app, "Попробовать демо", .right); press(.select)
        XCTAssert(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Подробнее'")).firstMatch.waitForExistence(timeout: 10))
    }
    func testAccount() {
        let app = start("-open", "settings:account")
        let delete = app.buttons["Удалить аккаунт"]
        XCTAssert(delete.waitForExistence(timeout: 10)); pause(2)
        reach(app, "Заблокированные", .down); press(.select); pause(1.5); shot("tv-blocked")
        reach(app, "Вернуть", .down, 3); press(.select)
        XCTAssert(text(app, "Вы\u{A0}никого").waitForExistence(timeout: 5)); press(.menu); pause(1)
        reach(app, "Удалить аккаунт", .down); shot("tv-account")
        press(.select); pause(1); shot("tv-delete")
        pause(0.5); if !app.buttons["Удалить"].firstMatch.hasFocus { press(.right) }; press(.select)
        XCTAssert(text(app, "Аккаунт удалён").waitForExistence(timeout: 8)); pause(2); shot("tv-deleted")
    }
    func testBlockFriend() {
        let app = start("-open", "friend:l")
        let more = app.buttons["Ещё"].firstMatch
        XCTAssert(more.waitForExistence(timeout: 10)); pause(2)
        // Кнопка с меню о своём фокусе тестам не сообщает
        press(.down); shot("tv-friend"); press(.select); pause(1); shot("tv-friend-menu")
        press(.select); XCTAssert(app.buttons["Спам"].waitForExistence(timeout: 5)); pause(0.5); shot("tv-report"); press(.select)
        XCTAssert(text(app, "Жалоба отправлена").waitForExistence(timeout: 5))
    }
    func testServerWithoutDownloads() {
        let banned = NSPredicate(format: "label MATCHES[c] %@", ".*(раздач|раздающ|заявк|попрос|участник|источник|трекер|торрент|слеж|следить|найти|недостающ|мои компьютеры|агент|скачается|хорошем качестве|ключа TMDB|добавить ключ).*")
        for (name, open) in [("home", ""), ("title", "title:northern-light"), ("missing", "title:lamplighter"), ("premiere", "title:winter-garden"), ("settings", "screen:settings"), ("devices", "settings:devices"), ("notices", "screen:notices")] {
            let app = start("-staff", "YES", "-open", open, scenario: "demo"); pause(5)
            for kind in [app.staticTexts, app.buttons] { for e in kind.matching(banned).allElementsBoundByIndex { XCTFail("\(name): «\(e.label)»") } }
            XCTAssert(app.buttons.count > 0, name); XCTAssertFalse(app.buttons["Аниме"].exists, name); shot("tv-off-\(name)")
        }
    }
    /// Ленты сообщений на телевизоре нет: пожаловаться можно на человека в сведениях плеера.
    func testBlockInRoom() {
        let app = start("-open", "join:019b0000-0000-7000-8000-000000000001", scenario: "room"); pause(8)
        press(.down); pause(1.5); press(.right, 2); pause(1.5); shot("tv-room")
        press(.down); pause(0.5); shot("tv-room-focus"); press(.select); pause(1); shot("tv-room-menu")
        press(.select); let spam = app.buttons["Спам"].firstMatch
        XCTAssert(spam.waitForExistence(timeout: 5)); press(.select); pause(1); shot("tv-room-reported")
        XCTAssert(text(app, "Жалоба отправлена").waitForExistence(timeout: 5))
    }
}
