import XCTest

@MainActor
final class HandheldTests: XCTestCase {
    override func setUp() async throws { continueAfterFailure = true; XCUIDevice.shared.orientation = .portrait }
    private var phone: Bool { UIDevice.current.userInterfaceIdiom == .phone }
    private func labeled(_ app: XCUIApplication, _ text: String) -> XCUIElement { app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", text)).firstMatch }

    func testHomeToTitle() {
        let app = start()
        XCTAssert(labeled(app, "Подробнее").waitForExistence(timeout: 10))
        pause(2); shot("home")
        app.swipeUp(); pause(1); shot("home-shelves")
        app.swipeDown(); app.swipeDown()
        labeled(app, "Подробнее").tap()
        XCTAssert(labeled(app, "В список").waitForExistence(timeout: 5))
        labeled(app, "В список").tap()
        XCTAssert(labeled(app, "В списке").waitForExistence(timeout: 5))
    }

    /// Витрина листается, полка и студия открываются целиком и догружаются через пустую страницу.
    func testExplore() {
        let app = start()
        XCTAssert(app.staticTexts["Тихий архипелаг"].firstMatch.waitForExistence(timeout: 10)); pause(1.5)
        if phone {
            app.staticTexts["Тихий архипелаг"].firstMatch.swipeLeft(); pause(1.2); shot("home-slide")
            XCTAssert(app.staticTexts["Северный свет"].firstMatch.isHittable)
        }
        for _ in 0..<4 where !app.buttons["Meridian"].isHittable { app.swipeUp(velocity: .slow); pause(0.6) }
        shot("home-brands")
        app.buttons["Meridian"].tap(); pause(2); shot("brand")
        XCTAssert(app.buttons["Любой год"].exists || app.buttons["Год"].exists)
        let far = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Лес Кодама'")).firstMatch
        for _ in 0..<8 where !far.exists { app.swipeUp() }
        XCTAssert(far.exists); shot("brand-more")
    }

    /// «Итоги года»: приглашение, вопрос, финал с картинкой и полкой сезона; посмотрел — приглашения больше нет.
    func testRecap() {
        if !phone { XCUIDevice.shared.orientation = .landscapeLeft }
        let app = start("-recap", "YES", "-hold", "YES")
        let invite = labeled(app, "Ваш 2026")
        XCTAssert(invite.waitForExistence(timeout: 10)); pause(2)
        for _ in 0..<3 where !invite.isHittable || invite.frame.maxY > app.frame.maxY - 90 { app.swipeUp(velocity: .slow); pause(0.6) }
        shot("recap-home")
        invite.tap()
        let tap = { (x: Double) in app.coordinate(withNormalizedOffset: .init(dx: x, dy: 0.3)).tap(); self.pause(1.6) }
        XCTAssert(app.staticTexts["Год в\u{A0}кино, который вы собрали сами"].waitForExistence(timeout: 5)); pause(1.5); shot("recap-1-cover")
        tap(0.8); XCTAssert(app.staticTexts["214\u{A0}ч"].exists); shot("recap-2-time")
        // Слева — назад, долгое касание не листает
        tap(0.1); XCTAssert(app.staticTexts["Год в\u{A0}кино, который вы собрали сами"].exists)
        app.coordinate(withNormalizedOffset: .init(dx: 0.8, dy: 0.3)).press(forDuration: 1.2); pause(0.5)
        XCTAssert(app.staticTexts["Год в\u{A0}кино, который вы собрали сами"].exists)
        tap(0.8); tap(0.8); shot("recap-3-question")
        XCTAssert(app.buttons["Станция Сайто"].exists && app.buttons["Станция Сайто"].frame.height >= 44)
        app.buttons["Северный свет"].tap(); pause(0.5); shot("recap-4-wrong")
        pause(3); XCTAssert(!app.buttons["Северный свет"].exists); shot("recap-5-answer")
        tap(0.8); shot("recap-6-list")
        tap(0.8); app.buttons["Мистика"].tap(); pause(0.5); shot("recap-7-right"); pause(3); shot("recap-8-bars")
        tap(0.8); shot("recap-9-hours")
        tap(0.8); shot("recap-10-day")
        for _ in 0..<4 { tap(0.8) }
        let share = app.buttons["Поделиться"]
        XCTAssert(share.waitForExistence(timeout: 3)); pause(1.5); shot("recap-11-finale")
        XCTAssert(share.isEnabled && app.frame.contains(share.frame))
        share.tap(); pause(6); shot("recap-12-share")
        // Окно системы закрывается касанием мимо него
        for _ in 0..<3 where !app.buttons["Новогоднее кино"].exists || !app.buttons["Новогоднее кино"].isHittable { app.coordinate(withNormalizedOffset: .init(dx: 0.05, dy: 0.12)).tap(); pause(1.5) }
        app.buttons["Новогоднее кино"].firstMatch.tap(); pause(2.5); shot("recap-13-season")
        XCTAssert(app.navigationBars["Новогоднее кино"].exists)
        app.navigationBars.buttons.firstMatch.tap(); pause(1.5)
        XCTAssert(!labeled(app, "Ваш 2026").exists)
    }

    /// Самый маленький экран и телефон на боку: всё целиком, не заезжает под полоски и крестик.
    func testRecapFits() {
        for (way, name) in [(UIDeviceOrientation.portrait, "up"), (.landscapeLeft, "side")] {
            XCUIDevice.shared.orientation = way
            // Верхняя и нижняя надписи карточки: между ними — всё остальное
            for (card, n, top, bottom) in [("cover", 0, "Итоги года", "Год в\u{A0}кино"), ("time", 1, "Время у\u{A0}экрана", "96"), ("question", 2, "Что вы", "Ночной город"),
                                           ("five", 3, "Больше всего времени", "Последний вагон"), ("bars", 5, "Когда вы", "Ночь"), ("finale", 10, "Итоги года", "Новогоднее кино")] {
                for scenario in ["full", "long"] {
                    let app = start("-open", "recap:2026", "-card", String(n), "-hold", "YES", scenario: scenario)
                    let cross = app.buttons["Закрыть"]
                    XCTAssert(cross.waitForExistence(timeout: 10)); pause(3); shot("fit-\(name)-\(card)-\(scenario)")
                    for (label, last) in [(top, false), (bottom, true)] {
                        // Под рассказом в дереве остаётся главная: такие же названия на ней — далеко под экраном
                        let frames = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", label)).allElementsBoundByIndex.map(\.frame)
                        XCTAssert(frames.contains { $0.minY >= cross.frame.maxY - (last ? 1 : 12) && app.frame.contains($0) }, "\(name) \(card) \(scenario): \(label) \(frames)")
                    }
                }
            }
        }
    }

    /// Приглашение закрывается крестиком, рассказ — свайпом вниз; в аккаунте он есть всегда.
    func testRecapHideAndSettings() {
        var app = start("-recap", "YES")
        let invite = labeled(app, "Ваш 2026")
        XCTAssert(invite.waitForExistence(timeout: 10)); pause(1.5)
        for _ in 0..<3 where !app.buttons["Скрыть"].isHittable { app.swipeUp(velocity: .slow); pause(0.6) }
        app.buttons["Скрыть"].tap(); pause(1)
        XCTAssert(!invite.exists); shot("recap-hidden")
        app = start("-open", "settings:account")
        let row = labeled(app, "Итоги года")
        XCTAssert(row.waitForExistence(timeout: 8)); shot("recap-settings")
        row.tap(); pause(1); shot("recap-years")
        app.buttons["2025"].tap(); pause(2.5)
        XCTAssert(app.staticTexts["С\u{A0}3\u{A0}октября по\u{A0}31\u{A0}декабря"].exists)
        // Дальше листается сам. Незнакомая карточка — крупным фактом
        XCTAssert(app.staticTexts["19\u{A0}дождей"].waitForExistence(timeout: 15)); pause(1); shot("recap-unknown")
        app.coordinate(withNormalizedOffset: .init(dx: 0.5, dy: 0.25)).press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: .init(dx: 0.5, dy: 0.8))); pause(1.2)
        XCTAssert(row.isHittable)
    }

    /// Полка сезона: вкладки листаются до края, «Все» открывает выбранную.
    func testSeasonShelf() {
        let app = start()
        XCTAssert(app.staticTexts["Сейчас смотрят"].waitForExistence(timeout: 10))
        let tab = app.buttons["Комедии"]
        for _ in 0..<12 where !tab.exists || tab.frame.maxY > app.frame.height * 0.62 { app.swipeUp(velocity: .slow); pause(0.4) }
        pause(1); shot("season")
        XCTAssert(app.staticTexts["Новогоднее кино"].exists && app.buttons["Всё"].isSelected)
        tab.tap(); pause(1.5); shot("season-comedy")
        XCTAssert(tab.isSelected)
        let far = app.buttons["Страшное"]
        for _ in 0..<3 where !app.frame.contains(far.frame) { tab.swipeLeft(); pause(0.6) }
        far.tap(); pause(1.5); shot("season-scary")
        XCTAssert(far.isSelected && app.frame.contains(far.frame))
        app.buttons["Новогоднее кино: показать все"].tap(); pause(2); shot("season-all")
    }

    func testCatalog() {
        let app = start("-tab", phone ? "library" : "movies")
        XCTAssert(app.staticTexts["Сейчас смотрят"].waitForExistence(timeout: 10)); pause(1.5); shot("catalog")
        for _ in 0..<8 where !app.buttons["Жанр"].isHittable { app.swipeUp(); pause(0.4) }
        app.buttons["Жанр"].tap(); pause(1); shot("catalog-genres")
        app.buttons["Фэнтези"].tap(); pause(1.5); shot("catalog-genre")
        XCTAssert(app.staticTexts["Ничего не нашлось"].exists)
        app.buttons["Сбросить"].tap()
        XCTAssert(app.staticTexts["Ничего не нашлось"].waitForNonExistence(timeout: 4))
        for _ in 0..<8 where !app.buttons["На\u{A0}сервере"].isHittable { app.swipeDown(); pause(0.4) }
        app.buttons["На\u{A0}сервере"].tap(); pause(2); shot("catalog-server")
        XCTAssert(labeled(app, "Красная помада").exists && !labeled(app, "Тихий маяк").exists)
    }

    /// «Мои сериалы»: включить, честно «на сервере нет», ждать; отложенное уходит с полки.
    func testMySeries() {
        let app = start("-tab", phone ? "library" : "series")
        if phone { XCTAssert(app.buttons["Сериалы"].waitForExistence(timeout: 10)); app.buttons["Сериалы"].firstMatch.tap() }
        XCTAssert(app.staticTexts["Мои сериалы"].waitForExistence(timeout: 10)); pause(1.5); shot("series")
        let first = labeled(app, "Смотреть, Северный свет")
        XCTAssert(first.exists)
        let absent = labeled(app, "Отель «Полночь», 2 сезон · 1 серия · на\u{A0}сервере нет")
        // Карточка за краем ещё не создана, и спросить, нажимается ли она, нельзя: смотрим на место. Тянем за саму полку
        let y = first.frame.midY / app.frame.height
        let at = { (x: Double) in app.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y)) }
        for _ in 0..<5 where !(absent.exists && app.frame.contains(absent.frame)) { at(0.85).press(forDuration: 0.05, thenDragTo: at(0.25)); pause(1) }
        XCTAssert(absent.exists); shot("series-absent")
        absent.press(forDuration: 1.2); pause(0.6); shot("series-menu")
        XCTAssertFalse(app.buttons["Смотреть"].exists)
        app.buttons["Отложить"].tap()
        XCTAssert(absent.waitForNonExistence(timeout: 5))
        for _ in 0..<6 where !app.staticTexts["Можно смотреть целиком"].isHittable { app.swipeUp(velocity: .slow); pause(0.4) }
        XCTAssert(app.staticTexts["Можно смотреть целиком"].exists); shot("series-whole")
    }

    /// Раздел «Фильмы»: колокольчик у того, что ещё в кино, выбор по длине и сага по порядку.
    func testFilms() {
        let app = start("-tab", phone ? "library" : "movies")
        XCTAssert(app.staticTexts["Саги"].waitForExistence(timeout: 10)); pause(1.5)
        func reach(_ e: XCUIElement) { for _ in 0..<8 where !e.isHittable { app.swipeUp(velocity: .slow); pause(0.5) } }
        let saga = labeled(app, "Северный ветер. Посмотрено 2 из")
        reach(saga); app.swipeUp(velocity: .slow); pause(1); shot("films-sagas")
        // Фильм стоит и на других полках
        let bells = app.buttons.matching(identifier: "Сообщить, когда выйдет «Бумажные лодки»")
        // Полка тянется за край экрана, а у карточки за краем спросить «нажимается ли» нельзя: сначала место
        func bell() -> XCUIElement? { bells.allElementsBoundByIndex.first { app.frame.contains($0.frame) && $0.isHittable } }
        for _ in 0..<8 where bell() == nil { app.swipeUp(velocity: .slow); pause(0.5) }
        bell()?.tap()
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Сообщим, когда выйдет'")).firstMatch.waitForExistence(timeout: 5)); shot("films-cinema")
        XCTAssert(bell()?.isSelected == true)
        let long = app.buttons["На весь вечер"]
        reach(long); long.tap(); pause(1.5); shot("films-time")
        XCTAssert(long.isSelected)
        for _ in 0..<8 where !saga.isHittable { app.swipeDown(velocity: .slow); pause(0.5) }
        saga.tap()
        XCTAssert(app.buttons["Продолжить часть 3"].waitForExistence(timeout: 5)); pause(1.5); shot("saga")
        XCTAssert(labeled(app, "Часть 1, Северный ветер").exists)
        app.swipeUp(); pause(1); shot("saga-parts")
        XCTAssert(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Часть 5' AND label CONTAINS 'Выйдет'")).firstMatch.exists)
    }

    /// Страница фильма, который ещё в кино.
    func testPremiere() {
        let app = start("-open", "title:paper-boats")
        let ask = app.buttons["Сообщить, когда выйдет"]
        XCTAssert(ask.waitForExistence(timeout: 10)); pause(1.5); shot("title-premiere")
        ask.tap()
        XCTAssert(app.buttons["Сообщим, когда выйдет"].waitForExistence(timeout: 5)); shot("title-premiere-on")
    }

    /// Недоступный тайтл виден сразу, а нажатое до ответа сервера не теряется.
    func testMissingTitle() {
        let app = start(scenario: "downloader")
        let find = labeled(app, "Найти раздачу")
        XCTAssert(find.waitForExistence(timeout: 10)); pause(1); shot("home-downloader")
        labeled(app, "Подробнее").tap()
        XCTAssert(labeled(app, "Оценить").waitForExistence(timeout: 2)); shot("title-opening")
        app.buttons.matching(NSPredicate(format: "label == 'Найти раздачу'")).allElementsBoundByIndex.last { $0.isHittable }?.tap()
        XCTAssert(app.buttons["Смотреть"].waitForExistence(timeout: 12)); pause(1); shot("title-opening-releases")
    }

    func testTitle() {
        let app = start("-open", "title:saito")
        XCTAssert(labeled(app, "Продолжить 2").waitForExistence(timeout: 10))
        pause(2); shot("title")
        labeled(app, "Озвучка").tap(); pause(1); shot("title-tracks")
        labeled(app, "AniLibria").tap(); pause(1)
        app.buttons["Закрыть"].tap(); pause(1)
        XCTAssert(app.buttons.matching(NSPredicate(format: "label CONTAINS 'AniLibria'")).firstMatch.exists)
        app.swipeUp(); pause(1); shot("title-episodes")
        app.swipeUp(); app.swipeUp(); pause(1); shot("title-more")
        app.swipeUp(); app.swipeUp(); pause(1); shot("title-end")
    }

    /// Долгое нажатие на карточку: предпросмотр и меню; короткое по-прежнему включает.
    func testGlance() {
        let app = start("-trailer", ProcessInfo.processInfo.environment["TRAILER"] ?? "")
        let card = labeled(app, "Продолжить: Северный свет")
        XCTAssert(card.waitForExistence(timeout: 10)); pause(1.5)
        for _ in 0..<4 where !card.isHittable { app.swipeUp(velocity: .slow); pause(0.5) }
        card.press(forDuration: 1.2); pause(3); shot("glance")
        XCTAssert(app.buttons["Продолжить"].exists && app.buttons["Подробнее"].firstMatch.exists)
        app.coordinate(withNormalizedOffset: .init(dx: 0.5, dy: 0.2)).tap(); pause(1)
        XCTAssert(card.isHittable)
        let poster = labeled(app, "Тихий архипелаг, Сериал")
        for _ in 0..<6 where !poster.isHittable { app.swipeUp(velocity: .slow); pause(0.5) }
        poster.press(forDuration: 1.2); pause(1.5); shot("glance-wide")
        app.collectionViews.buttons["В список"].tap()
        XCTAssert(app.staticTexts["Добавлено в «Мой список»"].waitForExistence(timeout: 8))
    }

    /// «Напомнить, что было»: с карточки и со страницы; окно продолжает просмотр, а о неначатой серии молчит.
    func testRecall() {
        var app = start()
        let card = labeled(app, "Продолжить: Северный свет")
        XCTAssert(card.waitForExistence(timeout: 10)); pause(1.5)
        for _ in 0..<4 where !card.isHittable { app.swipeUp(velocity: .slow); pause(0.5) }
        card.press(forDuration: 1.2); pause(1.5); shot("recall-menu")
        app.buttons["Напомнить, что было"].tap()
        let place = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Вы остановились на'")).firstMatch
        XCTAssert(place.waitForExistence(timeout: 5)); pause(1)
        app.buttons["Закрыть"].tap(); XCTAssert(place.waitForNonExistence(timeout: 4))

        app = start("-open", "title:saito"); pause(2); shot("recall-quiet")
        XCTAssert(app.buttons["Напомнить, что было"].exists && !app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Последний раз'")).firstMatch.exists)
        app = start("-open", "title:saito", "-away", "24")
        XCTAssert(app.buttons["Напомнить, что было"].waitForExistence(timeout: 10)); pause(2); shot("recall-long")
        XCTAssert(app.staticTexts["Последний раз — 24 дня назад"].exists)
        app.buttons["Напомнить, что было"].tap(); pause(2); shot("recall")
        XCTAssert(app.staticTexts["Вы остановились на\u{A0}2-й минуте: 2 сезон, 7 серия"].exists)
        XCTAssert(app.staticTexts["2 сезон, 6 серия"].exists && !app.staticTexts["2 сезон, 7 серия"].exists)
        app.swipeUp(); pause(1); shot("recall-more")
        XCTAssert(app.staticTexts["До этого"].exists && app.staticTexts["2 сезон, 3 серия"].exists)
        app.swipeDown(); pause(1)
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Продолжить 2'")).allElementsBoundByIndex.last { $0.isHittable }?.tap()
        pause(2); shot("recall-play")
        XCTAssert(labeled(app, "Пропустить опенинг").waitForExistence(timeout: 12))
    }

    /// «Без спойлеров»: неначатая серия — номером, пока её не откроют; начатая и просмотренные — как есть.
    func testSpoilers() {
        let app = start("-open", "title:saito", "-spoil", "YES")
        XCTAssert(labeled(app, "Продолжить 2").waitForExistence(timeout: 10)); pause(1)
        let eye = app.buttons["Показать серию 8"]
        for _ in 0..<6 where !eye.isHittable { app.swipeUp(velocity: .slow); pause(0.5) }
        pause(1); shot("spoilers")
        XCTAssert(labeled(app, "Серия 8").exists && !labeled(app, "8. Станция, которой нет").exists && labeled(app, "7. ").exists)
        eye.tap(); pause(1); shot("spoilers-one")
        XCTAssert(labeled(app, "8. Станция, которой нет").exists && !app.buttons["Закрыть плеер"].exists)
        XCTAssert(labeled(app, "Серия 9").exists || app.buttons["Показать серию 9"].exists)
    }

    /// Оценка в два касания: поставить, увидеть, поменять, убрать.
    func testScore() {
        let app = start("-open", "title:saito")
        let mine = labeled(app, "Ваша оценка"), rate = labeled(app, "Оценить")
        XCTAssert(rate.waitForExistence(timeout: 10)); pause(2); shot("score")
        XCTAssert(labeled(app, "Среди зрителей").exists)
        rate.tap(); pause(1); shot("score-open")
        labeled(app, "9, отлично").tap()
        XCTAssert(mine.waitForExistence(timeout: 5)); pause(0.5); shot("score-set")
        XCTAssertEqual(mine.label, "Ваша оценка: 9")
        mine.tap(); pause(1); shot("score-change")
        labeled(app, "Убрать оценку").tap()
        XCTAssert(rate.waitForExistence(timeout: 5) && !mine.exists)
    }

    func testPlayer() {
        let app = start("-open", "play:saito")
        let skip = labeled(app, "Пропустить опенинг")
        XCTAssert(skip.waitForExistence(timeout: 10))
        shot("player-skip")
        if phone {
            app.buttons["Серии"].tap(); pause(1); shot("player-episodes")
            XCUIDevice.shared.orientation = .landscapeLeft; pause(2)
            app.coordinate(withNormalizedOffset: .init(dx: 0.3, dy: 0.4)).tap()
        }
        pause(0.7); shot("player-wide")
        if skip.exists { skip.tap(); pause(1); shot("player-skipped") }
        if !app.buttons["Озвучка и субтитры"].isHittable { app.coordinate(withNormalizedOffset: .init(dx: 0.3, dy: 0.4)).tap() }
        app.buttons["Озвучка и субтитры"].tap(); pause(1); shot("player-tracks")
        app.buttons["Закрыть панель"].tap(); pause(0.6)
        app.buttons["Серии"].tap(); pause(1.2); shot("player-side-episodes")
        app.buttons["Настройки просмотра"].tap(); pause(1)
        shot("player-settings")
        // Версия и сжатие — в одном списке, выбрано одно
        app.buttons["Качество"].tap(); pause(0.5); shot("player-quality")
        XCTAssertEqual(app.buttons.matching(NSPredicate(format: "selected == true AND (label CONTAINS '1080p' OR label CONTAINS '720p' OR label CONTAINS '480p')")).count, 1)
        app.buttons["Назад к\u{A0}настройкам"].tap(); pause(0.4)
        app.buttons["Скорость"].tap(); pause(0.4); app.buttons["1,5×"].tap(); pause(0.3)
        XCTAssert(app.buttons["1,5×"].isSelected); shot("player-speed")
        app.buttons["Обычная"].tap(); app.buttons["Назад к\u{A0}настройкам"].tap(); pause(0.4)
        app.buttons["Таймер сна"].tap(); pause(0.4); app.buttons["30\u{A0}мин"].tap(); pause(0.3)
        XCTAssert(app.buttons["30\u{A0}мин"].isSelected)
        app.buttons["Назад к\u{A0}настройкам"].tap(); pause(0.4)
        XCTAssert((app.buttons["Таймер сна"].value as? String)?.hasPrefix("29:") == true)
        app.buttons["Таймер сна"].tap(); pause(0.4); app.buttons["Выключен"].tap()
        app.buttons["Назад к\u{A0}настройкам"].tap(); pause(0.4)
        // Кадр во весь экран: затемнение под кнопками обязано дойти до самых краёв
        let aside = { app.coordinate(withNormalizedOffset: .init(dx: 0.3, dy: 0.4)).tap() }
        app.switches["Заполнить экран"].switches.firstMatch.tap(); aside(); pause(0.8); shot("player-filled")
        XCTAssertFalse(app.switches["Заполнить экран"].exists)
        app.buttons["Настройки просмотра"].tap(); pause(0.8)
        // Пока панель открыта, управление не гаснет: на паузу ставим при ней
        app.buttons["Пауза"].tap(); aside()
        pause(1); shot("player-pause")
        app.buttons["Закрыть плеер"].tap()
        XCTAssert(labeled(app, "Подробнее").waitForExistence(timeout: 6))
        pause(1); shot("after-player")
    }

    func testNextEpisode() {
        let app = start("-open", "play:saito", "-at", "138500")
        XCTAssert(labeled(app, "Смотреть титры").waitForExistence(timeout: 12))
        XCUIDevice.shared.orientation = .landscapeLeft; pause(2); shot("player-next")
        // Отсчёт сам открывает восьмую серию
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Станция, которой нет'")).firstMatch.waitForExistence(timeout: 14))
    }

    /// Такие же подписи есть и на странице под листом: берём верхнюю видимую.
    private func season(_ app: XCUIApplication, _ from: String, _ to: String) {
        for name in [from, to] {
            app.buttons.matching(NSPredicate(format: "label == %@", name)).allElementsBoundByIndex.last { $0.isHittable }?.tap()
            pause(1)
        }
    }
    /// Поиск вне библиотеки → раздача → ожидание участников → отказ → повтор → видео.
    func testReleases() {
        let app = start("-tab", "search", "-q", "тихий", scenario: "downloader")
        let found = labeled(app, "Тихий архипелаг")
        XCTAssert(found.waitForExistence(timeout: 10))
        pause(2); shot("discover")
        found.tap()
        let find = app.buttons["Найти раздачу"]
        XCTAssert(find.waitForExistence(timeout: 8))
        pause(1.5); shot("title-missing")
        find.tap(); pause(1); shot("releases-search")
        let watch = app.buttons["Смотреть"]
        XCTAssert(watch.waitForExistence(timeout: 8))
        season(app, "1 сезон", "2 сезон")
        XCTAssert(app.staticTexts["Раздач не нашлось"].waitForExistence(timeout: 8)); shot("releases-empty")
        season(app, "2 сезон", "1 сезон")
        XCTAssert(watch.waitForExistence(timeout: 8))
        labeled(app, "720p").tap(); pause(0.5)
        labeled(app, "1080p").tap(); pause(0.5); shot("releases")
        // Осмотр уточняет строку на месте: под выбранной — все дорожки
        labeled(app, "Что внутри").tap()
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", "Русский: Многоголосая, Тихая студия")).firstMatch.waitForExistence(timeout: 8)); shot("releases-inside")
        watch.tap(); pause(1); shot("releases-opening")
        XCTAssert(app.staticTexts["Ищем участников…"].waitForExistence(timeout: 15)); shot("player-peers")
        XCTAssert(app.staticTexts["Раздача не отвечает: сейчас нет участников"].waitForExistence(timeout: 10)); shot("player-refused")
        app.buttons["Повторить"].tap()
        XCTAssert(app.buttons["Отмена"].waitForExistence(timeout: 5))
        app.buttons["Отмена"].tap()
        XCTAssert(labeled(app, "Продолжить").waitForExistence(timeout: 8)); pause(1); shot("title-from-release")
        labeled(app, "Продолжить").tap()
        XCTAssert(labeled(app, "Пропустить").waitForExistence(timeout: 20)); pause(3); shot("player-from-release")
    }

    /// Источник ждёт аккаунт самого человека: из строки под раздачами — сразу к плагинам.
    func testReleasesNeedAccount() {
        let app = start("-open", "title:archipelago", scenario: "downloader")
        let find = app.buttons["Найти раздачу"]
        XCTAssert(find.waitForExistence(timeout: 10)); find.tap()
        XCTAssert(app.buttons["Смотреть"].waitForExistence(timeout: 8))
        let connect = app.buttons["Подключить"]
        for _ in 0..<8 where !connect.isHittable { app.swipeUp(velocity: .slow); pause(0.4) }
        XCTAssert(app.staticTexts["Нужен ваш аккаунт: Чердак"].exists); shot("releases-account")
        connect.tap()
        XCTAssert(labeled(app, "Фильмотека").waitForExistence(timeout: 6)); pause(0.6); shot("releases-to-plugins")
    }

    func testReleasesWithoutAccess() {
        let viewer = start("-open", "title:archipelago")
        XCTAssert(viewer.buttons["Попросить"].waitForExistence(timeout: 10))
        XCTAssertFalse(viewer.buttons["Найти раздачу"].exists)
        let admin = start("-open", "title:lighthouse", scenario: "nosources")
        XCTAssert(admin.buttons["Найти раздачу"].waitForExistence(timeout: 10))
        admin.buttons["Найти раздачу"].tap()
        XCTAssert(admin.buttons["Открыть источники"].waitForExistence(timeout: 8)); shot("releases-nosources")
    }

    func testSections() {
        for (tab, name) in phone ? [("list", "list"), ("search", "search")] : [("anime", "anime"), ("list", "list"), ("search", "search"), ("settings", "settings")] {
            _ = start("-tab", tab); pause(3); shot(name)
        }
        _ = start("-tab", "search", "-q", "са"); pause(3); shot("search-results")
        _ = start("-open", "person:Хана Като"); pause(3); shot("person")
        if phone {
            let app = start()
            app.buttons["Настройки и аккаунт"].tap(); pause(1.5); shot("settings")
        }
    }

    /// Любимая озвучка: предложение, отметки на карточках, страница тайтла и список студий.
    func testDubs() {
        var app = start("-tab", phone ? "library" : "anime", "-dub", "ask")
        if phone { XCTAssert(labeled(app, "Аниме").waitForExistence(timeout: 10)); labeled(app, "Аниме").tap() }
        XCTAssert(app.buttons["Отмечать"].waitForExistence(timeout: 10)); pause(1.5); shot("dubs-ask")
        app.buttons["Отмечать"].tap()
        XCTAssert(app.buttons["Отмечать"].waitForNonExistence(timeout: 4))
        for _ in 0..<6 where !app.staticTexts["Что взять в\u{20}этом сезоне"].isHittable { app.swipeUp(velocity: .slow); pause(0.5) }
        app.swipeUp(velocity: .slow); pause(1); shot("dubs-season")
        app = start("-open", "settings:sound", "-dub", "ask")
        XCTAssert(labeled(app, "Любимая озвучка").waitForExistence(timeout: 10)); labeled(app, "Любимая озвучка").tap()
        XCTAssert(app.buttons["AniLibria"].waitForExistence(timeout: 5)); pause(0.5)
        XCTAssert(app.buttons["AniLibria"].isSelected)
        app.buttons["Тихая гавань"].tap(); pause(1); shot("dubs-studios")
        let title = start("-open", "title:saito")
        XCTAssert(title.staticTexts.matching(NSPredicate(format: "label CONTAINS 'озвучено до 8-й серии'")).firstMatch.waitForExistence(timeout: 10)); pause(1); shot("dubs-title")
    }

    // MARK: Заявки, подборки, уведомления

    /// Зритель просит сериал, видит ответ и отменяет; фильм просят без вопросов.
    func testAsk() {
        let app = start("-open", "title:lamplighter")
        let ask = app.buttons["Попросить"]
        XCTAssert(ask.waitForExistence(timeout: 10)); pause(1); shot("ask-title")
        ask.tap()
        XCTAssert(app.buttons["Все сезоны"].waitForExistence(timeout: 4))
        app.buttons["3 сезон"].tap(); pause(0.4); shot("ask-seasons")
        app.buttons.matching(NSPredicate(format: "label == 'Попросить'")).allElementsBoundByIndex.last { $0.isHittable }?.tap()
        let status = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'ждём ответа · Сезоны: 1–2'")).firstMatch
        XCTAssert(status.waitForExistence(timeout: 6)); pause(0.5); shot("ask-sent")
        app.buttons["Отменить заявку"].tap()
        XCTAssert(ask.waitForExistence(timeout: 6))

        let film = start("-open", "title:glass-pilot")
        XCTAssert(film.buttons["Попросить"].waitForExistence(timeout: 10))
        film.buttons["Попросить"].tap()
        XCTAssert(film.staticTexts["Вы попросили, ждём ответа"].waitForExistence(timeout: 6))
        let mine = start("-open", "screen:requests")
        XCTAssert(mine.staticTexts["Ждут ответа"].waitForExistence(timeout: 8)); pause(1); shot("requests-mine")
        XCTAssert(mine.buttons["Отменить заявку"].exists && !mine.buttons["Одобрить"].exists)
    }

    /// Загрузчик одобряет, отклоняет с причиной и включает слежение.
    func testDecide() {
        let app = start("-open", "screen:requests", scenario: "downloader")
        XCTAssert(app.buttons["Одобрить"].firstMatch.waitForExistence(timeout: 10)); pause(1); shot("requests")
        app.buttons["Одобрить"].firstMatch.tap()
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Одобрена, ищем'")).firstMatch.waitForExistence(timeout: 6))
        pause(4)
        app.buttons["Ещё: Зимний сад"].tap(); pause(0.8); shot("requests-menu")
        app.buttons["Отклонить с\u{A0}причиной…"].tap()
        let why = app.alerts.textFields.firstMatch
        XCTAssert(why.waitForExistence(timeout: 4)); why.typeText("Net"); shot("requests-why")
        app.alerts.buttons["Отклонить"].tap()
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Отклонена · Net'")).firstMatch.waitForExistence(timeout: 6))

        let title = start("-open", "title:northern-light", scenario: "downloader")
        XCTAssert(title.buttons["Искать сейчас"].waitForExistence(timeout: 10)); pause(1); shot("follow-status")
        title.buttons["Искать сейчас"].tap()
        XCTAssert(title.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Всё на'")).firstMatch.waitForExistence(timeout: 6))
        title.buttons["Изменить слежение"].tap(); pause(1); shot("follow")
        labeled(title, "Один сезон").tap(); pause(0.4)
        title.buttons["Сохранить"].tap()
        XCTAssert(title.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Сезоны: '")).firstMatch.waitForExistence(timeout: 6))
    }

    func testCollections() {
        let app = start("-tab", "list")
        XCTAssert(app.buttons["Подборки"].waitForExistence(timeout: 10))
        app.buttons["Подборки"].tap()
        XCTAssert(labeled(app, "На вечер").waitForExistence(timeout: 6)); pause(1.5); shot("collections")
        app.buttons["Новая подборка"].tap()
        let name = app.textFields["Название"]
        XCTAssert(name.waitForExistence(timeout: 4)); name.tap(); name.typeText("Zima"); shot("collection-new")
        app.buttons["Создать"].tap()
        XCTAssert(app.staticTexts["Здесь пока пусто"].waitForExistence(timeout: 6)); pause(0.5)

        let one = start("-open", "collection:evening")
        XCTAssert(labeled(one, "Станция Сайто").waitForExistence(timeout: 10)); pause(1.5); shot("collection")
        one.buttons["Действия с\u{A0}подборкой"].tap(); pause(0.6)
        one.buttons["Порядок"].tap(); pause(1)
        let rows = one.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Изменить порядок' OR label BEGINSWITH 'Reorder'"))
        shot("collection-order")
        XCTAssert(rows.count >= 5)
        rows.element(boundBy: 0).press(forDuration: 0.6, thenDragTo: rows.element(boundBy: 3)); pause(0.5); shot("collection-order-moved")
        one.buttons["Готово"].tap()
        XCTAssert(one.buttons["Готово"].waitForNonExistence(timeout: 5)); pause(1); shot("collection-reordered")
        let first = one.scrollViews.buttons.matching(NSPredicate(format: "label CONTAINS 'сезон' OR label CONTAINS 'мин' OR label CONTAINS ' ч'")).firstMatch
        XCTAssertFalse(first.label.hasPrefix("Станция Сайто"))
    }

    func testCollect() {
        let app = start("-open", "title:saito")
        XCTAssert(app.buttons["Ещё"].waitForExistence(timeout: 10)); pause(1)
        app.buttons["Ещё"].tap(); pause(0.8); shot("title-menu")
        app.buttons["В\u{A0}подборку…"].tap()
        let evening = labeled(app, "На вечер")
        XCTAssert(evening.waitForExistence(timeout: 6)); pause(0.5); shot("collect")
        XCTAssert(evening.isSelected)
        evening.tap(); pause(0.8)
        XCTAssertFalse(evening.isSelected)
        XCTAssertFalse(labeled(app, "Всей семьёй").exists)
    }

    func testNotices() {
        let app = start()
        let bell = app.buttons["Уведомления"]
        XCTAssert(bell.waitForExistence(timeout: 10)); pause(2.5); shot("bell")
        XCTAssertEqual(bell.value as? String, "2 новых")
        bell.tap()
        XCTAssert(labeled(app, "Северный свет").waitForExistence(timeout: 6)); pause(1); shot("notices")
        app.buttons["Прочитать все"].tap()
        XCTAssert(app.buttons["Прочитать все"].waitForNonExistence(timeout: 4))
        labeled(app, "Соляная дорога").tap()
        XCTAssert(app.buttons["Попросить ещё раз"].waitForExistence(timeout: 8)); pause(1); shot("ask-declined")
    }

    /// Без ключа Apple раздела нет; с ключом, но без права в подписи — понятное объяснение, а не вечное ожидание.
    func testPush() {
        var app = phone ? start() : start("-tab", "settings")
        if phone { XCTAssert(app.buttons["Настройки и аккаунт"].waitForExistence(timeout: 10)); app.buttons["Настройки и аккаунт"].tap() }
        XCTAssert(app.buttons["Друзья"].firstMatch.waitForExistence(timeout: 10)); pause(1)
        XCTAssertFalse(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Уведомления, В'")).firstMatch.exists)
        app = start("-open", "screen:push", scenario: "push")
        let on = app.switches["Уведомления на\u{A0}это устройство"].firstMatch
        XCTAssert(on.waitForExistence(timeout: 10)); pause(1); shot("push-off")
        on.switches.firstMatch.tap()
        let allow = XCUIApplication(bundleIdentifier: "com.apple.springboard").alerts.buttons.element(boundBy: 1)
        if allow.waitForExistence(timeout: 5) { shot("push-ask"); allow.tap() }
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'без права'")).firstMatch.waitForExistence(timeout: 25)); shot("push-unsigned")
        app = start("-open", "screen:push", scenario: "pushed")
        XCTAssert(app.buttons["Проверить"].waitForExistence(timeout: 10)); pause(1)
        app.switches["Мои заявки"].firstMatch.switches.firstMatch.tap(); pause(0.6)
        app.switches["Тихие часы"].firstMatch.switches.firstMatch.tap()
        XCTAssert(app.datePickers.firstMatch.waitForExistence(timeout: 4)); pause(0.6); shot("push-on")
        app.swipeUp(); pause(0.6); shot("push-devices")
        let other = app.buttons["Убрать: Chrome, Mac"]
        other.tap()
        XCTAssert(other.waitForNonExistence(timeout: 4))
    }

    // MARK: Вместе

    /// Вход в чужую комнату с главной, участники, пауза для всех, выход.
    func testJoinRoom() {
        let app = start(scenario: "room")
        let join = labeled(app, "Присоединиться: Станция Сайто")
        XCTAssert(join.waitForExistence(timeout: 10))
        for _ in 0..<4 where !join.isHittable { app.swipeUp(velocity: .slow); pause(0.6) }
        pause(1); shot("rooms-shelf")
        join.tap()
        XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 10)); pause(3)
        // Чужое место, а не своё: у Тимура шла вторая минута
        if phone { app.buttons["Вместе"].firstMatch.tap(); pause(1); shot("room-portrait") }
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Расписание' OR label CONTAINS '3 серия' OR label CONTAINS 'Перрон'")).firstMatch.exists)
        if phone { XCUIDevice.shared.orientation = .landscapeLeft; pause(2) }
        let together = app.buttons["Вместе"]
        if !together.isHittable { app.coordinate(withNormalizedOffset: .init(dx: 0.3, dy: 0.4)).tap(); pause(0.5) }
        // Скорость в комнате общая, а таймера сна там нет: он остановил бы всех
        app.buttons["Настройки просмотра"].tap(); pause(1); shot("room-settings")
        XCTAssertFalse(app.buttons["Таймер сна"].exists)
        app.buttons["Скорость"].tap(); pause(0.4)
        XCTAssert(app.staticTexts["В\u{A0}комнате скорость общая"].exists)
        together.tap(); pause(1); shot("room-panel")
        XCTAssert(app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS 'это вы'")).firstMatch.exists)
        app.buttons["Комната"].tap(); pause(0.6)
        XCTAssertFalse(app.buttons["Закрыть для всех"].exists)
        app.buttons["Смотреть отдельно"].tap(); pause(0.5)
        XCTAssert(app.buttons["Смотреть вместе"].waitForExistence(timeout: 4))
    }

    /// Разговор и стикеры: написали, выбрали очки, ткнули в кадр.
    func testChatAndStickers() {
        let app = start("-open", "join:019b0000-0000-7000-8000-000000000001", scenario: "room")
        XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 10)); pause(3)
        if !app.buttons["Вместе"].firstMatch.isHittable { app.coordinate(withNormalizedOffset: .init(dx: 0.3, dy: 0.15)).tap(); pause(0.5) }
        app.buttons["Вместе"].firstMatch.tap(); pause(1)
        let field = app.textFields["Сообщение"]
        XCTAssert(field.waitForExistence(timeout: 4))
        field.tap(); pause(0.8); field.typeText("Кто это?"); shot("chat-typing")
        field.typeText("\n")
        XCTAssert(app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", "Ага, тоже это вижу")).firstMatch.waitForExistence(timeout: 5)); shot("chat")
        app.buttons["Стикеры"].tap(); pause(1.2); shot("stickers-tray")
        app.buttons["Крутые очки"].tap(); pause(0.5)
        let place = app.buttons["Приклеить посередине: Крутые очки"]
        XCTAssert(place.waitForExistence(timeout: 3))
        place.coordinate(withNormalizedOffset: .init(dx: 0.4, dy: 0.4)).tap(); pause(1.6); shot("stickers-stuck")
        app.buttons["Вернуться к чату"].tap(); pause(0.6)
        XCTAssertFalse(place.exists)
        XCTAssert(field.exists)
    }

    /// Мем со звуком: первое нажатие — себе, поворот, второе — всем; у звука меняется значок.
    func testMemes() {
        let app = start("-open", "join:019b0000-0000-7000-8000-000000000001", scenario: "room")
        XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 10)); pause(3)
        if !app.buttons["Вместе"].firstMatch.isHittable { app.coordinate(withNormalizedOffset: .init(dx: 0.3, dy: 0.15)).tap(); pause(0.5) }
        app.buttons["Вместе"].firstMatch.tap(); pause(1)
        app.buttons["Стикеры"].tap(); pause(1.2); shot("memes")
        app.buttons["Ква"].tap(); pause(0.6)
        app.sliders["Поворот"].adjust(toNormalizedSliderPosition: 0.75); pause(0.4); shot("memes-turned")
        app.buttons["Ква"].tap(); pause(1.2); shot("memes-thrown")
        app.buttons["Мем: Ква"].tap(); pause(0.6)
        app.buttons["Значок"].tap(); pause(0.8)
        app.buttons["🎸"].tap(); app.buttons["Розовый"].tap(); pause(0.3); shot("memes-form")
        app.buttons["Сохранить"].tap(); pause(0.8); shot("memes-changed")
        XCTAssert(app.buttons["Свой мем"].exists)
    }

    /// Клипы: нужна та же подставная служба, что и гифкам.
    func testClips() throws {
        guard let gifs = ProcessInfo.processInfo.environment["GIFS"] else { throw XCTSkip("нет подставной службы гифок") }
        let app = start("-gifs", gifs, "-open", "join:019b0000-0000-7000-8000-000000000001", scenario: "room")
        XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 10)); pause(3)
        if !app.buttons["Вместе"].firstMatch.isHittable { app.coordinate(withNormalizedOffset: .init(dx: 0.3, dy: 0.15)).tap(); pause(0.5) }
        app.buttons["Вместе"].firstMatch.tap(); pause(1)
        app.buttons["Стикеры"].tap(); pause(1)
        app.buttons["Клипы"].tap(); pause(1.5)
        let first = app.buttons["Клип 0"]
        XCTAssert(first.waitForExistence(timeout: 4)); first.tap(); pause(0.6); shot("clips-tray")
        first.tap(); pause(1.6); shot("clips-thrown")
    }

    /// Гифки: нужна подставная служба, её адрес — в TEST_RUNNER_GIFS.
    func testGifs() throws {
        guard let gifs = ProcessInfo.processInfo.environment["GIFS"] else { throw XCTSkip("нет подставной службы гифок") }
        let app = start("-gifs", gifs, "-open", "join:019b0000-0000-7000-8000-000000000001", scenario: "room")
        XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 10)); pause(3)
        if !app.buttons["Вместе"].firstMatch.isHittable { app.coordinate(withNormalizedOffset: .init(dx: 0.3, dy: 0.15)).tap(); pause(0.5) }
        app.buttons["Вместе"].firstMatch.tap(); pause(1)
        app.buttons["Стикеры"].tap(); pause(1)
        app.buttons["Гифки"].tap(); pause(1.5); shot("gifs-tray")
        let field = app.textFields["Search KLIPY"]
        field.tap(); field.typeText("котик\n"); pause(1.5)
        let first = app.buttons["котик 0"]
        XCTAssert(first.waitForExistence(timeout: 4)); first.tap(); pause(0.4)
        let place = app.buttons["Приклеить посередине: котик 0"]
        XCTAssert(place.waitForExistence(timeout: 3))
        place.coordinate(withNormalizedOffset: .init(dx: 0.5, dy: 0.5)).tap(); pause(1.5); shot("gifs-stuck")
    }

    /// Приглашение по ссылке открывает ту же комнату, чужая ссылка — нет.
    func testInvite() {
        let app = start(scenario: "room")
        XCTAssert(labeled(app, "Подробнее").waitForExistence(timeout: 10)); pause(1)
        app.open(URL(string: "dalycinema://watch/saito?room=019b0000-0000-7000-8000-0000000000ff")!)
        XCTAssert(app.staticTexts["Комната закрыта"].waitForExistence(timeout: 6))
        app.open(URL(string: "dalycinema://watch/saito?room=019b0000-0000-7000-8000-000000000001")!)
        XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 10)); pause(3)
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Перрон'")).firstMatch.exists)
    }

    /// Ссылка на тайтл, на место в нём и на то, чего на этом сервере нет.
    func testLinks() {
        let app = start()
        XCTAssert(labeled(app, "Подробнее").waitForExistence(timeout: 10)); pause(1)
        app.open(URL(string: "dalycinema://title/saito")!)
        XCTAssert(labeled(app, "В список").waitForExistence(timeout: 8)); pause(1); shot("link-title")
        app.open(URL(string: "dalycinema://title/nothing?server=https%3A%2F%2Fother.example")!)
        XCTAssert(app.staticTexts["Эта ссылка на\u{A0}другой сервер"].waitForExistence(timeout: 6)); shot("link-elsewhere")
        // Сервер тот же под другим именем: тайтл нашёлся — играем
        app.open(URL(string: "dalycinema://play/saito?t=95&server=https%3A%2F%2Fother.example")!)
        XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 10)); pause(3); shot("link-play")
        let place = app.descendants(matching: .any)["Позиция"]
        if !place.exists { app.coordinate(withNormalizedOffset: .init(dx: 0.5, dy: 0.12)).tap() }
        XCTAssert(place.waitForExistence(timeout: 3))
        let at = (place.value as? String ?? "").prefix { $0 != " " }.split(separator: ":").compactMap { Int($0) }
        XCTAssert(at.count == 2 && (95..<125).contains(at[0] * 60 + at[1]), "\(place.value ?? "")")
    }

    /// Своя комната со страницы тайтла: ссылка, ожидание гостя, закрытие.
    func testOpenRoom() {
        let app = start("-open", "title:saito")
        XCTAssert(app.buttons["Ещё"].waitForExistence(timeout: 10)); pause(1)
        app.buttons["Ещё"].tap(); pause(0.8)
        app.buttons["Смотреть вместе"].tap()
        XCTAssert(app.buttons["Отправить ссылку"].waitForExistence(timeout: 12)); pause(1); shot("room-created")
        // Тимур пришёл, но видео у него ещё грузится
        XCTAssert(app.staticTexts["Ждём: Тимур"].waitForExistence(timeout: 12)); shot("room-waits")
        XCTAssert(app.staticTexts["Ждём: Тимур"].waitForNonExistence(timeout: 10))
        app.buttons["Комната"].tap(); pause(0.6)
        app.buttons["Закрыть для всех"].tap(); pause(0.8)
        app.buttons.matching(NSPredicate(format: "label == 'Закрыть для всех'")).allElementsBoundByIndex.last { $0.isHittable }?.tap()
        XCTAssert(app.staticTexts["Комната закрыта"].waitForExistence(timeout: 5)); shot("room-closed")
    }

    func testSubtitleOffset() {
        let app = start("-open", "play:saito", "-at", "70000")
        XCTAssert(app.buttons["Закрыть плеер"].waitForExistence(timeout: 10)); pause(3)
        if !phone {
            if !app.buttons["Озвучка и субтитры"].isHittable { app.coordinate(withNormalizedOffset: .init(dx: 0.3, dy: 0.4)).tap() }
            app.buttons["Озвучка и субтитры"].tap(); pause(1)
            // Ряд кнопок под кадром не выталкивает панель за край
            XCTAssertLessThanOrEqual(app.buttons["Закрыть панель"].frame.maxX, app.frame.maxX)
        }
        let later = app.buttons["Субтитры позже на 50 мс"]
        for _ in 0..<5 where !later.isHittable { app.swipeUp(velocity: .slow); pause(0.5) }
        later.tap(); later.tap(); pause(0.3)
        XCTAssertEqual(app.staticTexts["Сдвиг субтитров"].value as? String, "+100\u{A0}мс"); shot("subtitle-offset")
        app.buttons["Сбросить"].tap(); pause(0.3)
        XCTAssertEqual(app.staticTexts["Сдвиг субтитров"].value as? String, "0")
    }

    /// Лежащий экран: главное действие каждой новой панели достижимо.
    func testLandscape() {
        XCUIDevice.shared.orientation = .landscapeLeft
        defer { XCUIDevice.shared.orientation = .portrait }
        var app = start("-open", "title:lamplighter"); pause(2.5)
        labeled(app, "Попросить").tap(); pause(1.2); shot("land-ask")
        XCTAssert(app.buttons.matching(NSPredicate(format: "label == 'Попросить'")).allElementsBoundByIndex.contains { $0.isHittable })
        app = start("-open", "collection:evening"); pause(2.5); shot("land-collection")
        app = start("-open", "screen:requests", scenario: "downloader"); pause(2.5); shot("land-requests")
        XCTAssert(app.buttons["Одобрить"].firstMatch.isHittable)
        app = start("-open", "join:019b0000-0000-7000-8000-000000000001", scenario: "room"); pause(4)
        if !app.buttons["Вместе"].isHittable { app.coordinate(withNormalizedOffset: .init(dx: 0.3, dy: 0.3)).tap(); pause(0.5) }
        app.buttons["Вместе"].tap(); pause(1); shot("land-room")
        XCTAssertLessThanOrEqual(app.buttons["Закрыть панель"].frame.maxX, app.frame.maxX)
    }

    /// Название в сотню знаков: видно целиком, не заезжает под шапку, а главная кнопка — на первом экране.
    func testLongTitles() {
        defer { XCUIDevice.shared.orientation = .portrait }
        for (side, turn) in [("", UIDeviceOrientation.portrait), ("-land", .landscapeLeft)] {
            XCUIDevice.shared.orientation = turn
            var app = start(scenario: "long"); pause(4); shot("long-home" + side)
            roomy(app, "Подробнее", under: app.buttons["Настройки и аккаунт"])
            for id in ["saito", "lamplighter"] {
                app = start("-open", "title:" + id, scenario: "long"); pause(3); shot("long-\(id)" + side)
                roomy(app, id == "saito" ? "Продолжить" : "Попросить", under: app.navigationBars.buttons.firstMatch)
            }
            let more = app.buttons["Читать дальше"].firstMatch
            for _ in 0..<4 where !more.isHittable { app.swipeUp(velocity: .slow); pause(0.5) }
            more.tap(); pause(0.6); shot("long-more" + side)
            XCTAssert(app.buttons["Свернуть"].exists)
        }
    }
    private func roomy(_ app: XCUIApplication, _ action: String, under bar: XCUIElement, line: UInt = #line) {
        let screen = app.frame
        let button = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", action)).allElementsBoundByIndex.first { screen.contains($0.frame) }
        XCTAssertNotNil(button, "«\(action)» не на первом экране", line: line)
        // Панель вкладок внизу бывает только у телефона
        let tabs = app.tabBars.firstMatch
        if phone, tabs.exists, let button { XCTAssertLessThanOrEqual(button.frame.maxY, tabs.frame.maxY - 49, "«\(action)» под вкладками", line: line) }
        let heading = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'проводник, который' OR label CONTAINS 'проспал последнюю'")).allElementsBoundByIndex.first { $0.frame.midX > 0 && $0.frame.midX < screen.maxX }
        XCTAssertGreaterThanOrEqual(heading?.frame.minY ?? -1, bar.frame.maxY - 6, "название под шапкой", line: line)
    }

    func testStates() {
        _ = start(scenario: "empty"); pause(2.5); shot("state-empty")
        _ = start("-tab", phone ? "library" : "movies", scenario: "nokey"); pause(2.5); shot("state-nokey")
        _ = start(scenario: "error"); pause(2.5); shot("state-error")
        _ = start(scenario: "waiting"); pause(2.5); shot("state-waiting")
        let app = start(scenario: "login"); pause(2.5); shot("state-login")
        app.buttons["Другой сервер"].tap(); pause(2); shot("state-server")
    }

    // MARK: Плагины

    /// Пункты «Ещё»: с вопросом, со ссылкой и у серии; раздел плагина на странице и переход из него.
    func testPluginMenu() {
        let app = start("-open", "title:saito")
        XCTAssert(app.buttons["Ещё"].waitForExistence(timeout: 10)); pause(1.5)
        app.buttons["Ещё"].tap(); pause(0.8); shot("plugin-menu")
        app.buttons["Стереть записи"].tap(); pause(0.8); shot("plugin-ask")
        XCTAssert(app.staticTexts["Стереть все записи об этом тайтле?"].exists)
        app.buttons["Стереть записи"].firstMatch.tap()
        XCTAssert(app.staticTexts["Записей больше нет"].waitForExistence(timeout: 4)); pause(3)
        app.buttons["Ещё"].tap(); pause(0.8)
        app.buttons["Открыть рецензию"].tap()
        XCTAssert(app.alerts["Рецензия нашлась"].waitForExistence(timeout: 4)); app.alerts.buttons["Закрыть"].tap()
        let episode = labeled(app, "3. ")
        for _ in 0..<8 where !episode.isHittable { app.swipeUp(velocity: .slow); pause(0.4) }
        episode.press(forDuration: 1.2); pause(0.5)
        app.buttons["Плагины…"].tap()
        XCTAssert(app.buttons["Записать серию в дневник"].waitForExistence(timeout: 4)); pause(0.5); shot("plugin-episode")
        app.buttons["Записать серию в дневник"].tap()
        XCTAssert(app.staticTexts["Записали в дневник"].waitForExistence(timeout: 4))
        let more = labeled(app, "Все копии")
        for _ in 0..<14 where !more.isHittable { app.swipeUp(); pause(0.4) }
        app.swipeDown(velocity: .slow); pause(0.6); shot("plugin-section"); more.tap()
        XCTAssert(app.staticTexts["Плёнка и цифра"].waitForExistence(timeout: 4))
    }

    /// Страница плагина: вкладки, поиск, листание, кнопки в строках и форма; незнакомый блок не мешает.
    func testPluginPage() {
        var app = start("-open", "screen:settings")
        XCTAssert(labeled(app, "Плагины").waitForExistence(timeout: 10)); pause(1); shot("plugin-door")
        labeled(app, "Плагины").tap()
        XCTAssert(labeled(app, "Дневник кинозала").waitForExistence(timeout: 5))

        app = start("-open", "plugin:pl2")
        XCTAssert(app.staticTexts["Цель недели"].waitForExistence(timeout: 10)); pause(1.5); shot("plugin-page")
        app.buttons["Чего не хватает"].firstMatch.tap()
        XCTAssert(app.staticTexts["2 из 10"].waitForExistence(timeout: 4)); shot("plugin-table")
        app.buttons["Неделя"].tap()
        let drop = app.buttons["Убрать: Итоги прошлой недели"]
        for _ in 0..<8 where !drop.isHittable { app.swipeUp(velocity: .slow); pause(0.4) }
        shot("plugin-page-2")
        drop.tap(); app.buttons["Убрать"].firstMatch.tap()
        XCTAssert(app.staticTexts["Запись убрана"].waitForExistence(timeout: 4)); XCTAssertFalse(drop.exists)
        let hours = app.textFields["Сколько часов кино в неделю"], save = app.buttons["Запомнить"]
        for _ in 0..<8 where !save.isHittable { app.swipeUp(velocity: .slow); pause(0.4) }
        XCTAssertFalse(save.isEnabled)
        hours.tap(); hours.typeText("500"); XCTAssert(app.staticTexts["Не больше 100"].waitForExistence(timeout: 2)); shot("plugin-form")
        hours.typeText(XCUIKeyboardKey.delete.rawValue); XCTAssert(save.isEnabled)
        let find = app.textFields["Найти в дневнике"]
        for _ in 0..<5 where !find.isHittable { app.swipeDown(velocity: .slow); pause(0.4) }
        find.tap(); find.typeText("маяк\n")
        XCTAssert(app.staticTexts["Нашли по слову «маяк», страница 1"].waitForExistence(timeout: 5))
        app.buttons["Дальше"].tap()
        XCTAssert(app.staticTexts["Нашли по слову «маяк», страница 2"].waitForExistence(timeout: 5)); shot("plugin-find")
    }

    /// «Мои аккаунты»: пароль с одноразовым кодом, cookie из буфера, согласие на рассказ о просмотре, «Отключить».
    func testPluginAccounts() {
        let app = start("-open", "screen:plugins")
        XCTAssert(labeled(app, "Фильмотека").waitForExistence(timeout: 10)); pause(1); shot("accounts")
        app.switches.matching(NSPredicate(format: "label BEGINSWITH 'Дневник просмотров'")).firstMatch.switches.firstMatch.tap()
        XCTAssert(app.alerts.buttons["Разрешить"].waitForExistence(timeout: 4)); pause(0.5); shot("accounts-consent")
        app.alerts.buttons["Разрешить"].tap(); pause(1)
        labeled(app, "Фильмотека").tap()
        let name = app.textFields["Имя на\u{A0}сайте"]
        XCTAssert(name.waitForExistence(timeout: 5)); shot("account")
        name.tap(); name.typeText("code")
        app.secureTextFields["Пароль"].tap(); app.secureTextFields["Пароль"].typeText("secret")
        app.buttons["Подключить"].tap()
        let code = app.textFields["Одноразовый код"]
        XCTAssert(code.waitForExistence(timeout: 5)); shot("account-code")
        code.tap(); code.typeText("123456"); app.buttons["Подтвердить"].tap()
        XCTAssert(app.buttons["Сменить"].waitForExistence(timeout: 5)); pause(0.5); shot("account-on")
        app.buttons["Отключить"].tap(); pause(0.6); app.buttons["Отключить"].firstMatch.tap()
        XCTAssert(name.waitForExistence(timeout: 5))
        app.buttons["Cookie"].tap(); pause(0.6); shot("account-cookie")
        app.buttons["Через сайт"].tap(); app.buttons["Войти через Фильмотека"].tap()
        XCTAssert(app.staticTexts["КИНО-42"].waitForExistence(timeout: 5)); shot("account-device")
        XCTAssert(app.buttons["Сменить"].waitForExistence(timeout: 12))
    }

    /// Свой плагин: из настроек в каталог, вопрос о правах, установка, свои данные, выключатель, удаление.
    func testOwnPlugins() {
        let app = start("-open", "screen:settings")
        XCTAssert(labeled(app, "Плагины").waitForExistence(timeout: 10)); labeled(app, "Плагины").tap()
        let add = labeled(app, "Добавить из")
        XCTAssert(add.waitForExistence(timeout: 5)); XCTAssert(labeled(app, "Ночная полка").exists); pause(1); shot("own-plugins")
        add.tap()
        XCTAssert(labeled(app, "Чердак").waitForExistence(timeout: 5)); pause(0.8); shot("own-catalog")
        XCTAssert(labeled(app, "Архив «Плёнка»").label.contains("Стоит для"))
        labeled(app, "Чердак").tap()
        XCTAssert(app.alerts.buttons["Поставить"].waitForExistence(timeout: 5)); pause(0.6); shot("own-rights")
        app.alerts.buttons["Поставить"].tap()
        let name = app.textFields["Имя на сайте"], pass = app.secureTextFields["Пароль"]
        XCTAssert(name.waitForExistence(timeout: 6)); pause(0.8); shot("own-new")
        name.tap(); name.typeText("kino")
        app.switches.matching(NSPredicate(format: "label BEGINSWITH 'Через компьютер сервера'")).firstMatch.switches.firstMatch.tap(); pause(1)
        XCTAssertEqual(name.value as? String, "kino")
        pass.tap(); pass.typeText("wrong")
        app.buttons["Подключить"].tap()
        XCTAssert(app.staticTexts["Сайт не пустил: имя или пароль не подошли"].waitForExistence(timeout: 5)); shot("own-refused")
        pass.tap(); pass.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 8) + "secret")
        app.buttons["Подключить"].tap()
        XCTAssert(app.staticTexts["Подключён"].waitForExistence(timeout: 5)); pause(0.8); shot("own-on")
        app.switches["Включён"].switches.firstMatch.tap(); pause(1)
        XCTAssertFalse(app.staticTexts["Подключён"].exists)
        let drop = app.buttons["Удалить плагин"]
        for _ in 0..<5 where !drop.isHittable { app.swipeUp(velocity: .slow); pause(0.4) }
        drop.tap(); pause(0.6); shot("own-remove")
        app.buttons["Удалить"].firstMatch.tap()
        XCTAssert(labeled(app, "Чердак").waitForExistence(timeout: 5)); pause(0.8)
        XCTAssert(labeled(app, "Чердак").label.contains("Поставить"))
        // Стоит старая версия: обновление просит новый сайт
        labeled(app, "Ночная полка").tap()
        XCTAssert(app.alerts.buttons["Обновить"].waitForExistence(timeout: 5)); pause(0.5); shot("own-update")
        app.alerts.buttons["Обновить"].tap()
        XCTAssert(app.switches["Включён"].waitForExistence(timeout: 5)); pause(0.6)
        XCTAssertFalse(labeled(app, "Обновить до").exists); shot("own-updated")
    }

    /// Из «Аккаунта» — к импорту: по имени на AniList, согласие, итог; потом свой список в файл.
    func testLists() {
        let app = start("-open", "settings:account")
        XCTAssert(labeled(app, "Импорт и").waitForExistence(timeout: 10)); pause(0.6); shot("lists-account"); labeled(app, "Импорт и").tap()
        XCTAssert(labeled(app, "Выбрать файл").waitForExistence(timeout: 5)); pause(0.6); shot("lists-choose")
        XCTAssertFalse(labeled(app, "IMDb").isEnabled)
        let name = app.textFields.firstMatch
        name.tap(); name.typeText("mira"); app.buttons["Найти"].tap()
        XCTAssert(app.buttons["Перенести"].waitForExistence(timeout: 15)); pause(0.6); shot("lists-ready")
        app.buttons["Перенести"].tap()
        XCTAssert(app.buttons["Остановить"].waitForExistence(timeout: 5)); shot("lists-going")
        XCTAssert(app.staticTexts["Перенесли тайтлов: 201"].waitForExistence(timeout: 15)); pause(0.6); shot("lists-done")
        app.buttons["Другой список"].tap()
        XCTAssert(labeled(app, "DalyCinema").waitForExistence(timeout: 5)); labeled(app, "DalyCinema").tap()
        let cancel = app.buttons.matching(NSPredicate(format: "label IN {'Отменить', 'Отмена', 'Cancel'}")).firstMatch
        XCTAssert(cancel.waitForExistence(timeout: 10)); pause(1); shot("lists-save")
    }

    /// Выбор языка меняет приложение сразу, «Автоматически» возвращает прежний.
    func testLanguage() {
        let app = start("-open", "settings:account", language: true)
        let name = ["ru": "Язык приложения", "en": "App language", "uk": "Мова застосунку"]
        func choose(_ next: String, now: String) {
            let row = app.descendants(matching: .button).matching(NSPredicate(format: "label CONTAINS %@ OR label CONTAINS %@ OR label CONTAINS %@", name["ru"]!, name["en"]!, name["uk"]!)).firstMatch
            guard row.waitForExistence(timeout: 10) else { return XCTFail("нет строки с языком") }
            row.tap()
            guard app.buttons[next].waitForExistence(timeout: 5) else { return XCTFail(next) }
            app.buttons[next].tap()
            XCTAssert(labeled(app, name[now]!).waitForExistence(timeout: 5), now); pause(0.8); shot("language-\(now)")
        }
        choose("English", now: "en")
        XCTAssert(labeled(app, "Import and export").exists)
        choose("Українська", now: "uk")
        choose("Автоматично", now: "ru")
    }

    /// Источник сервера без кнопки входа: вход — его же поля, состояние меняется с общего на своё.
    func testServerPluginOwnData() {
        let app = start("-open", "account:pl5")
        XCTAssert(app.staticTexts["Работает общий аккаунт"].waitForExistence(timeout: 10)); pause(0.8); shot("server-data")
        let name = app.textFields["Имя на сайте"], pass = app.secureTextFields["Пароль"]
        name.tap(); name.typeText("kino"); pass.tap(); pass.typeText("secret")
        app.buttons["Подключить"].tap()
        XCTAssert(app.staticTexts["Подключён"].waitForExistence(timeout: 5)); pause(0.6); shot("server-data-on")
        app.buttons["Отключить"].tap(); pause(0.6); app.buttons["Отключить"].firstMatch.tap()
        XCTAssert(app.staticTexts["Работает общий аккаунт"].waitForExistence(timeout: 5))
    }
}
