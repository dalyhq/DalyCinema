import XCTest

/// Проверка на настоящем сервере: TEST_RUNNER_SERVER, TEST_RUNNER_TOKEN, TEST_RUNNER_SERIES (id сериала с опенингом),
/// TEST_RUNNER_HDR (id фильма с версией HDR). Без них тесты пропускаются.
@MainActor
final class HandLiveTests: XCTestCase {
    private let env = ProcessInfo.processInfo.environment
    override func setUp() async throws { continueAfterFailure = true; XCUIDevice.shared.orientation = .portrait }
    private func labeled(_ app: XCUIApplication, _ text: String) -> XCUIElement { app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", text)).firstMatch }
    private func live(_ args: String...) throws -> XCUIApplication {
        guard let s = env["SERVER"], let t = env["TOKEN"] else { throw XCTSkip("нет адреса сервера") }
        let app = XCUIApplication()
        app.launchArguments = ["-AppleLanguages", "(ru)", "-AppleLocale", "ru_RU", "-debugServer", s, "-debugToken", t, "-silent", "YES"] + args
        app.launch()
        return app
    }
    private var clock: (XCUIApplication) -> Int {
        { app in
            let v = app.otherElements["Позиция"].value as? String ?? app.descendants(matching: .any)["Позиция"].value as? String ?? ""
            let p = v.split(separator: " ").first?.split(separator: ":").compactMap { Int($0) } ?? []
            return p.reduce(0) { $0 * 60 + $1 }
        }
    }
    private func controls(_ app: XCUIApplication) {
        if !app.buttons["Закрыть плеер"].exists { app.coordinate(withNormalizedOffset: .init(dx: 0.25, dy: 0.2)).tap(); pause(0.5) }
    }

    /// Адрес → «Войти» → код. Код печатается: подтвердить его должен тот, кто запустил проверку.
    func testLogin() throws {
        guard let s = env["SERVER"] else { throw XCTSkip("нет адреса сервера") }
        let app = XCUIApplication()
        app.launch()
        if app.buttons["Другой сервер"].waitForExistence(timeout: 3) { app.buttons["Другой сервер"].tap() }
        let field = app.textFields.firstMatch
        XCTAssert(field.waitForExistence(timeout: 5))
        field.tap(); field.typeText(s.replacingOccurrences(of: "http://", with: "") + "\n")
        XCTAssert(labeled(app, "Войти").waitForExistence(timeout: 8)); shot("live-login")
        labeled(app, "Войти").tap()
        let code = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Код '")).firstMatch
        XCTAssert(code.waitForExistence(timeout: 8))
        print("КОД:", code.label.dropFirst(4).replacingOccurrences(of: " ", with: ""))
        pause(2); shot("live-login-code")
        XCTAssert(labeled(app, "Подробнее").waitForExistence(timeout: 40))
        pause(2); shot("live-login-done")
    }

    func testSeries() throws {
        guard let id = env["SERIES"] else { throw XCTSkip("нет сериала") }
        let app = try live("-open", "play:\(id)")
        XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 12))
        pause(6); controls(app)
        // Перемотка к опенингу: он на 1:00–2:00 из пяти минут
        let bar = app.descendants(matching: .any)["Позиция"]
        bar.coordinate(withNormalizedOffset: .init(dx: 0.21, dy: 0.5)).tap(); pause(3); controls(app)
        let at = clock(app); print("ПЕРЕМОТКА:", at); shot("live-seek")
        XCTAssert((55...80).contains(at))
        controls(app)
        let skip = labeled(app, "Пропустить опенинг")
        XCTAssert(skip.waitForExistence(timeout: 5)); shot("live-skip"); skip.tap(); pause(2); controls(app)
        print("ПОСЛЕ ПРОПУСКА:", clock(app)); XCTAssert(clock(app) >= 119)
        labeled(app, "Jaskier").tap(); pause(4); shot("live-audio")
        XCTAssert(labeled(app, "Jaskier").isSelected)
        controls(app); let before = clock(app); pause(3); controls(app)
        XCTAssert(clock(app) > before, "после смены озвучки видео должно идти дальше")
        labeled(app, "Выключены").tap(); pause(1); XCTAssert(labeled(app, "Выключены").isSelected); shot("live-subs-off")
        XCUIDevice.shared.orientation = .landscapeLeft; pause(2); controls(app)
        app.buttons["Озвучка и субтитры"].tap(); pause(1.5)
        let full = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Русский, Полные'")).firstMatch
        if full.exists { full.tap() }
        pause(3); shot("live-tracks")
        app.buttons["Закрыть панель"].tap(); pause(0.6); controls(app)
        let title = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'сезон,'")).firstMatch.label
        app.buttons["Следующая серия"].tap(); pause(5); controls(app); shot("live-next")
        XCTAssertNotEqual(title, app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'сезон,'")).firstMatch.label)
        app.buttons["Закрыть плеер"].tap()
        XCTAssert(labeled(app, "Подробнее").waitForExistence(timeout: 8))
    }

    func testHDR() throws {
        guard let id = env["HDR"] else { throw XCTSkip("нет фильма") }
        let app = try live("-open", "play:\(id)")
        XCTAssert(labeled(app, "4K").waitForExistence(timeout: 12)); pause(3)
        labeled(app, "4K").tap(); pause(8); shot("live-hdr")
        XCTAssert(labeled(app, "4K").isSelected)
        controls(app); let before = clock(app); pause(3); controls(app)
        XCTAssert(clock(app) > before)
    }

    /// Без сети, по шагам: TEST_RUNNER_OFFLINE — id сериала, TEST_RUNNER_STEP — slow (через медленную связь),
    /// save (сервер работает), watch (сервер остановлен), back (снова работает). Между шагами приложение закрыто, а скачанное остаётся.
    func testOffline() throws {
        guard let id = env["OFFLINE"], let step = env["STEP"] else { throw XCTSkip("нет сериала или шага") }
        let app = try live("-open", ["save", "slow"].contains(step) ? "title:\(id)" : "screen:downloads")
        let done = app.buttons.matching(NSPredicate(format: "label CONTAINS '720p' OR label CONTAINS 'осталось'"))
        switch step {
        case "save":
            XCTAssert(app.buttons["Скачать"].firstMatch.waitForExistence(timeout: 12)); pause(1)
            app.buttons["Скачать"].firstMatch.tap()
            XCTAssert(labeled(app, "720p").waitForExistence(timeout: 10)); labeled(app, "720p").tap()
            labeled(app, "Весь сезон").tap(); pause(0.5); shot("live-offline-sheet")
            labeled(app, "Скачать 2").tap()
            app.buttons["Загрузки"].firstMatch.tap(); pause(1); shot("live-offline-loading")
            for _ in 0..<90 where done.count < 2 { pause(1) }
            XCTAssertEqual(done.count, 2); pause(3); shot("live-offline-saved")
        case "watch":
            XCTAssert(app.staticTexts["Нет связи с\u{A0}сервером"].waitForExistence(timeout: 15)); shot("live-offline-alone")
            done.firstMatch.tap()
            XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 12)); pause(8); shot("live-offline-playing")
            controls(app); let at = clock(app); print("БЕЗ СЕТИ:", at); XCTAssert(at >= 5)
            // К самому концу: следующая серия тоже скачана и открывается сама
            app.descendants(matching: .any)["Позиция"].coordinate(withNormalizedOffset: .init(dx: 0.93, dy: 0.5)).tap()
            pause(12); controls(app); shot("live-offline-next")
            XCTAssert(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'S1'  AND label CONTAINS '2'")).firstMatch.exists || app.staticTexts["Серия 2"].exists)
            controls(app); app.buttons["Закрыть плеер"].tap()
            XCTAssert(app.staticTexts.matching(NSPredicate(format: "label CONTAINS[c] 'просмотрено'")).firstMatch.waitForExistence(timeout: 5) || app.buttons.matching(NSPredicate(format: "label CONTAINS[c] 'просмотрено'")).firstMatch.exists)
            pause(1); shot("live-offline-place")
        case "slow":
            // Связь медленная: пауза, продолжение и закрытое на полпути приложение
            XCTAssert(app.buttons["Скачать"].firstMatch.waitForExistence(timeout: 12)); pause(1)
            app.buttons["Скачать"].firstMatch.tap()
            XCTAssert(labeled(app, "720p").waitForExistence(timeout: 10)); labeled(app, "720p").tap()
            labeled(app, "Скачать ·").tap()
            app.buttons["Загрузки"].firstMatch.tap()
            // Кружок и есть меню: подпись у него — ход загрузки
            let ring = app.buttons.matching(NSPredicate(format: "label CONTAINS ' из'"))
            XCTAssert(ring.firstMatch.waitForExistence(timeout: 60)); pause(6); shot("live-offline-slow")
            ring.element(boundBy: ring.count - 1).tap(); pause(0.6); shot("live-offline-menu"); app.buttons["Пауза"].tap(); pause(2)
            let paused = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Пауза ·'")).firstMatch
            XCTAssert(paused.waitForExistence(timeout: 5)); print("НА ПАУЗЕ:", paused.label); shot("live-offline-paused")
            paused.tap(); pause(0.6); app.buttons["Продолжить"].tap(); pause(4)
            app.terminate(); pause(6)
            app.launchArguments = app.launchArguments.dropLast() + ["screen:downloads"]
            app.launch(); pause(3); shot("live-offline-relaunched")
            for _ in 0..<90 where ring.count > 0 { pause(1) }
            XCTAssert(done.firstMatch.exists && ring.count == 0); pause(2); shot("live-offline-finished")
        default:
            XCTAssert(done.firstMatch.waitForExistence(timeout: 15)); pause(4); shot("live-offline-back")
        }
    }
}
