import XCTest

/// Вход без сайта, сервер без загрузок, удаление аккаунта, жалобы и блокировка.
@MainActor
final class HandStoreTests: XCTestCase {
    override func setUp() async throws { continueAfterFailure = true; XCUIDevice.shared.orientation = .portrait }
    private func labeled(_ app: XCUIApplication, _ text: String) -> XCUIElement { app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", text)).firstMatch }
    private func text(_ app: XCUIApplication, _ start: String) -> XCUIElement { app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", start)).firstMatch }

    /// С чистого приложения до фильма — одно нажатие.
    func testDemoFromFirstScreen() {
        let app = start("-gate", "YES", scenario: "demo")
        let demo = app.buttons["Попробовать демо"]
        XCTAssert(demo.waitForExistence(timeout: 10)); pause(1.5); shot("store-server")
        XCTAssert(app.buttons["Политика конфиденциальности"].exists)
        demo.tap()
        XCTAssert(labeled(app, "Подробнее").waitForExistence(timeout: 10)); pause(2); shot("store-demo-home")
    }

    /// Свой сервер: главный вход через сайт, рядом имя с паролем и демо.
    func testNameAndPassword() {
        let app = start("-gate", "YES", scenario: "demo")
        let address = app.textFields.firstMatch
        XCTAssert(address.waitForExistence(timeout: 10))
        address.tap(); address.typeText("cinema.example.com\n")
        XCTAssert(labeled(app, "Войти").waitForExistence(timeout: 10)); pause(1); shot("store-login")
        XCTAssert(app.buttons["Попробовать демо"].exists && app.buttons["Другой сервер"].exists)
        labeled(app, "По\u{A0}имени").tap()
        let name = app.textFields["Имя"], password = app.secureTextFields["Пароль"]
        XCTAssert(name.waitForExistence(timeout: 5)); pause(1)
        name.tap(); name.typeText("mira")
        password.tap(); password.typeText("nope\n")
        XCTAssert(app.staticTexts["Имя или пароль не подошли"].waitForExistence(timeout: 5)); shot("store-login-wrong")
        password.tap(); password.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 8) + "key\n")
        XCTAssert(labeled(app, "Подробнее").waitForExistence(timeout: 10))
    }

    /// Старому серверу лишнего не предлагаем.
    func testOldServerLogin() {
        let app = start(scenario: "login")
        XCTAssert(labeled(app, "Войти").waitForExistence(timeout: 10))
        XCTAssertFalse(app.buttons["Попробовать демо"].exists || labeled(app, "По\u{A0}имени").exists)
    }

    private static let banned = NSPredicate(format: "label MATCHES[c] %@", ".*(раздач|раздающ|заявк|попрос|участник|источник|трекер|торрент|слеж|следить|найти|недостающ|мои компьютеры|агент|скачается|хорошем качестве|ключа TMDB|добавить ключ).*")
    private func clean(_ app: XCUIApplication, _ place: String) {
        for kind in [app.staticTexts, app.buttons, app.switches] {
            for e in kind.matching(Self.banned).allElementsBoundByIndex { XCTFail("\(place): «\(e.label)»") }
        }
    }
    /// Сервер без загрузок и заявок: ни слова о них даже у администратора и при прежних следах в базе.
    func testServerWithoutDownloads() {
        for staff in ["NO", "YES"] {
            let places: [(name: String, args: [String], wait: String)] = [
                ("home", [], "Подробнее"), ("title", ["-open", "title:northern-light"], "Продолжить"), ("anime", ["-open", "title:saito"], "Продолжить"),
                ("missing", ["-open", "title:lamplighter"], "Оценить"), ("premiere", ["-open", "title:winter-garden"], "Оценить"), ("settings", ["-open", "screen:settings"], "Аккаунт"),
                ("devices", ["-open", "settings:devices"], "Отключить"), ("notices", ["-open", "screen:notices"], "Северный свет"),
            ]
            for p in places {
                let app = XCUIApplication()
                app.launchArguments = ["-AppleLanguages", "(ru)", "-AppleLocale", "ru_RU", "-mock", "demo", "-staff", staff] + p.args
                app.launch()
                XCTAssert(labeled(app, p.wait).waitForExistence(timeout: 12), p.name); pause(1)
                clean(app, p.name); if staff == "YES" { shot("store-off-\(p.name)") }
                for _ in 0..<3 { app.swipeUp(); pause(0.5); clean(app, p.name) }
                if ["title", "premiere"].contains(p.name) {
                    for _ in 0..<5 { app.swipeDown() }
                    app.buttons["Ещё"].firstMatch.tap(); pause(0.8); clean(app, p.name + ", ещё"); if staff == "YES" { shot("store-off-\(p.name)-more") }
                }
            }
        }
    }
    /// Раздела «Аниме» нет ни вкладкой, ни отбором; старый сервер его сохраняет.
    func testServerWithoutAnime() {
        for (scenario, has) in [("demo", false), ("old", true), ("full", true)] {
            let app = start("-tab", UIDevice.current.userInterfaceIdiom == .phone ? "library" : "movies", "-staff", "YES", scenario: scenario)
            XCTAssert(app.buttons["Сериалы"].firstMatch.waitForExistence(timeout: 12)); pause(2); shot("store-catalog-\(scenario)")
            XCTAssertEqual(app.buttons["Аниме"].firstMatch.exists, has, scenario)
        }
        let app = start("-tab", "anime", scenario: "demo")
        XCTAssert(app.buttons["Каталог"].firstMatch.waitForExistence(timeout: 10) || app.buttons["Главная"].firstMatch.exists); pause(1.5); shot("store-no-anime")
        _ = start("-open", "explore:trending", scenario: "demo"); pause(3); shot("store-kinds")
        app.buttons["Фильтры"].firstMatch.tap(); pause(1); shot("store-kinds-open")
        XCTAssertFalse(app.buttons["Аниме"].exists)
    }
    /// Карточка вне сервера: меню без поиска раздачи.
    func testMenuWithoutDownloads() {
        let app = start("-staff", "YES", scenario: "demo")
        let poster = labeled(app, "Тихий архипелаг, Сериал")
        XCTAssert(labeled(app, "Подробнее").waitForExistence(timeout: 10)); pause(1.5); shot("store-off-home-staff")
        for _ in 0..<6 where !poster.isHittable { app.swipeUp(velocity: .slow); pause(0.5) }
        poster.press(forDuration: 1.2); pause(1.5); shot("store-off-menu")
        XCTAssert(app.collectionViews.buttons["В список"].exists); clean(app, "меню карточки")
    }

    func testDeleteAccount() {
        var app = start("-open", "settings:account")
        let delete = app.buttons["Удалить аккаунт"]
        XCTAssert(delete.waitForExistence(timeout: 10)); pause(1); shot("store-account")
        XCTAssert(app.buttons["Политика конфиденциальности"].exists)
        delete.tap(); XCTAssert(text(app, "Сотрутся просмотры").waitForExistence(timeout: 5)); shot("store-delete")
        app.buttons["Удалить"].firstMatch.tap()
        XCTAssert(text(app, "Аккаунт удалён").waitForExistence(timeout: 8)); pause(0.5); shot("store-deleted")
        XCTAssert(labeled(app, "Войти").exists)
        // Единственному администратору сервер отказывает, и человек остаётся
        app = start("-open", "settings:account", scenario: "nosources")
        XCTAssert(delete.waitForExistence(timeout: 10)); delete.tap()
        app.buttons["Удалить"].firstMatch.tap()
        XCTAssert(text(app, "Вы единственный администратор").waitForExistence(timeout: 5)); shot("store-last-admin")
        XCTAssert(delete.exists)
        app = start("-open", "settings:account", scenario: "old")
        XCTAssert(app.buttons["Выйти"].waitForExistence(timeout: 10))
        XCTAssertFalse(delete.exists || app.buttons["Заблокированные"].exists)
    }

    func testComplainAndBlockInChat() {
        let app = start("-open", "join:019b0000-0000-7000-8000-000000000001", scenario: "room")
        XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 15)); pause(1)
        // Управление гаснет само: вызываем его столько раз, сколько понадобится
        let together = app.buttons["Вместе"].firstMatch, field = app.textFields["Сообщение"]
        for _ in 0..<6 where !field.waitForExistence(timeout: 1.5) {
            if !together.exists || !together.isHittable { app.coordinate(withNormalizedOffset: .init(dx: 0.3, dy: 0.15)).tap() }
            if together.exists, together.isHittable { together.tap() }
        }
        let line = text(app, "Тимур, ")
        XCTAssert(line.waitForExistence(timeout: 8)); pause(1); shot("store-chat")
        line.press(forDuration: 1.2); pause(0.8); shot("store-chat-menu")
        labeled(app, "Пожаловаться").tap()
        let abuse = app.buttons["Оскорбления или угрозы"]
        XCTAssert(abuse.waitForExistence(timeout: 5)); pause(0.5); shot("store-report")
        abuse.tap()
        pause(1.5); shot("store-reported")
        line.press(forDuration: 1.2); pause(0.8)
        labeled(app, "Заблокировать").tap()
        XCTAssert(text(app, "Вы\u{A0}не\u{A0}увидите").waitForExistence(timeout: 5)); shot("store-block")
        app.buttons["Заблокировать"].firstMatch.tap()
        XCTAssert(line.waitForNonExistence(timeout: 5)); shot("store-blocked-chat")
    }

    func testComplainAndBlockFriend() {
        let app = start("-open", "friend:l")
        let more = app.buttons["Ещё"].firstMatch
        XCTAssert(more.waitForExistence(timeout: 10)); pause(1); shot("store-friend")
        more.tap(); labeled(app, "Пожаловаться").tap()
        XCTAssert(app.buttons["Спам"].waitForExistence(timeout: 5)); app.buttons["Спам"].tap()
        XCTAssert(text(app, "Жалоба отправлена").waitForExistence(timeout: 5)); shot("store-friend-reported")
        more.tap(); labeled(app, "Заблокировать").tap()
        XCTAssert(text(app, "Вы\u{A0}не\u{A0}увидите").waitForExistence(timeout: 5))
        app.buttons["Заблокировать"].firstMatch.tap()
        XCTAssert(text(app, "Заблокировано: Лея").waitForExistence(timeout: 5))
        XCTAssert(more.waitForNonExistence(timeout: 5))
    }
    func testBlockedList() {
        let app = start("-open", "settings:account")
        XCTAssert(app.buttons["Заблокированные"].waitForExistence(timeout: 10)); app.buttons["Заблокированные"].tap()
        let back = app.buttons["Вернуть: Клим"]
        XCTAssert(back.waitForExistence(timeout: 5)); pause(0.5); shot("store-blocked")
        back.tap()
        XCTAssert(text(app, "Вы\u{A0}никого").waitForExistence(timeout: 5)); shot("store-blocked-none")
    }
}
