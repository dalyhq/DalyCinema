import XCTest

@MainActor
final class TVTests: XCTestCase {
    private let remote = XCUIRemote.shared
    override func setUp() async throws { continueAfterFailure = true }
    private func press(_ b: XCUIRemote.Button, _ times: Int = 1) { for _ in 0..<times { remote.press(b); pause(0.45) } }

    private func labeled(_ app: XCUIApplication, _ text: String) -> XCUIElement { app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", text)).firstMatch }

    /// Фокус в списке держит ячейка, а у меню — обёртка: сама кнопка о нём не знает, поэтому сверяем место
    private func focused(_ app: XCUIApplication, _ e: XCUIElement) -> Bool {
        let f = app.descendants(matching: .any).matching(NSPredicate(format: "hasFocus == true")).firstMatch
        return e.exists && f.exists && f.frame.contains(CGPoint(x: e.frame.midX, y: e.frame.midY))
    }

    func testHome() {
        let app = start(); pause(4)
        press(.down); pause(0.5); shot("home")
        XCTAssert(app.buttons["Подробнее"].hasFocus)
        // Шаг за крайнюю кнопку листает витрину, фокус возвращается на главное действие
        press(.right, 2); pause(1); shot("home-slide")
        XCTAssert(app.staticTexts["Северный свет"].exists && app.buttons["Смотреть"].hasFocus)
        press(.left); pause(1)
        XCTAssert(app.staticTexts["Тихий архипелаг"].exists && app.buttons["Подробнее"].hasFocus)
        press(.down); press(.right, 2); pause(1.2); shot("home-continue")
        press(.down); press(.right); pause(1.2); shot("home-shelf")
        XCTAssert(labeled(app, "Станция Сайто, Аниме").hasFocus)
        press(.select); pause(3); shot("title-from-shelf")
        XCTAssert(labeled(app, "Продолжить").hasFocus)
        press(.menu); pause(1.5); shot("home-back")
        XCTAssert(labeled(app, "Станция Сайто, Аниме").hasFocus)
        press(.down); press(.right); pause(1); shot("home-brands")
        press(.select); pause(2.5); shot("brand")
    }

    /// «Итоги года»: приглашение под витриной, листание пультом, вопрос, финал и полка сезона.
    func testRecap() {
        var app = start("-recap", "YES", "-hold", "YES"); pause(4)
        let invite = labeled(app, "Ваш 2026")
        press(.down, 2); pause(1.5); shot("recap-home")
        XCTAssert(invite.hasFocus)
        press(.select); pause(3); shot("recap-1-cover")
        press(.right); pause(1.6); shot("recap-2-time")
        XCTAssert(app.staticTexts["214\u{A0}ч"].exists)
        press(.left); pause(1); XCTAssert(app.staticTexts["Год в\u{A0}кино, который вы собрали сами"].exists)
        press(.right, 2); pause(1.6); shot("recap-3-question")
        XCTAssert(app.buttons["Северный свет"].hasFocus)
        press(.down); XCTAssert(app.buttons["Станция Сайто"].hasFocus)
        press(.select); pause(0.6); shot("recap-4-right"); pause(3); shot("recap-5-answer")
        press(.right); pause(1.6); shot("recap-6-list")
        press(.right); pause(1); press(.right); pause(1.8); shot("recap-8-bars")
        press(.right, 6); pause(2); shot("recap-11-finale")
        let shelf = app.buttons["Новогоднее кино"].firstMatch
        XCTAssert(shelf.hasFocus)
        press(.select); pause(3); shot("recap-13-season")
        XCTAssert(app.staticTexts["Новогоднее кино"].exists && !invite.exists)
        // Menu закрывает рассказ; в меню карточки — «Скрыть»
        app = start("-recap", "YES"); pause(4); press(.down, 2); press(.select); pause(2); press(.menu); pause(1.5)
        XCTAssert(labeled(app, "Ваш 2026").hasFocus)
        remote.press(.select, forDuration: 1.2); pause(1); shot("recap-menu")
        press(.down); press(.select); pause(1.2)
        XCTAssert(!labeled(app, "Ваш 2026").exists); shot("recap-hidden")
    }

    /// Полка сезона: под названием — вкладки, пультом в них попадаешь с полки выше.
    func testSeasonShelf() {
        let app = start(); pause(4)
        let tabs = ["Всё", "Семейное", "Комедии", "Романтика", "Мультфильмы", "Страшное"].map { app.buttons[$0].firstMatch }
        for _ in 0..<12 where !tabs.contains(where: { $0.exists && $0.hasFocus }) { press(.down) }
        press(.left, 5); XCTAssert(tabs[0].hasFocus); pause(0.5); shot("season")
        press(.right, 5); XCTAssert(tabs[5].hasFocus && app.frame.contains(tabs[5].frame))
        press(.select); pause(1.6); shot("season-scary")
        XCTAssert(tabs[5].isSelected)
    }

    func testMySeries() {
        let app = start("-tab", "series"); pause(4.5)
        XCTAssert(app.staticTexts["Мои сериалы"].exists)
        press(.down, 2); press(.left); pause(1); shot("series")
        XCTAssert(labeled(app, "Смотреть, Северный свет").hasFocus)
        press(.right, 2); pause(1); shot("series-absent")
        XCTAssert(labeled(app, "Отель «Полночь»").hasFocus)
        press(.down, 2); pause(1); shot("series-shelves")
    }

    /// Витрина пришла позже своего: полки встали вокруг, а фокус остался на карточке.
    /// Название в сотню знаков видно целиком, главная кнопка — на первом экране и под фокусом, описание открывается отдельно.
    func testLongTitles() {
        var app = start(scenario: "long"); pause(4); press(.down); pause(1.5); shot("long-home")
        app = start("-open", "title:saito", scenario: "long"); pause(4); press(.down); pause(1); shot("long-title")
        let play = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Продолжить'")).firstMatch
        XCTAssert(app.frame.contains(play.frame) && play.hasFocus)
        let heading = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'проводник, который'")).firstMatch
        XCTAssert(app.frame.contains(heading.frame))
        press(.up); pause(0.8); shot("long-more-focus"); press(.select); pause(1.5); shot("long-more")
        press(.menu); pause(1); XCTAssert(play.exists)
    }

    func testScore() {
        let app = start("-open", "title:saito"); pause(4)
        press(.down); if !labeled(app, "Продолжить").hasFocus { press(.up) }
        XCTAssert(labeled(app, "Продолжить").hasFocus); shot("score")
        press(.right, 2); XCTAssert(labeled(app, "Оценить").hasFocus); shot("score-focus")
        press(.select); pause(1.5); shot("score-open")
        XCTAssert(labeled(app, "7, хорошо").hasFocus)
        press(.right, 2); press(.select); pause(1.5); shot("score-set")
        XCTAssert(labeled(app, "Ваша оценка: 9").exists)
    }

    func testLateExplore() {
        let app = start(scenario: "slow"); pause(4.5)
        press(.down, 2); press(.right); shot("late-before")
        let card = labeled(app, "Продолжить: Северный свет")
        XCTAssert(card.hasFocus && !app.staticTexts["Студии"].exists)
        XCTAssert(app.staticTexts["Студии"].waitForExistence(timeout: 12)); pause(1); shot("late-after")
        XCTAssert(card.hasFocus)
    }

    /// Недоступный тайтл: кнопка под пультом с первой секунды и не теряет фокус, когда сервер ответил.
    func testMissingTitle() {
        let app = start(scenario: "downloader"); pause(4)
        press(.down); press(.right); press(.select); pause(1.5); shot("title-opening")
        XCTAssert(app.buttons["Найти раздачу"].hasFocus)
        pause(4); shot("title-opened")
        XCTAssert(app.buttons["Найти раздачу"].hasFocus)
        press(.right); XCTAssert(app.buttons["В список"].hasFocus)
    }

    /// Каталог догружается под пультом: фокус идёт вниз и не прыгает.
    func testCatalog() {
        let app = start("-open", "explore:all"); pause(4)
        let item = app.descendants(matching: .any)["Боевик"].firstMatch
        press(.down); press(.select); XCTAssert(item.waitForExistence(timeout: 3)); pause(0.5); shot("catalog-filters")
        press(.down, 4); press(.select); XCTAssert(item.waitForNonExistence(timeout: 3)); pause(1.5); shot("catalog-genre")
        // Сетка сменилась, а фокус остался на жанре: меню открывается снова. Возвращаем всё: дальше нужна длинная сетка
        press(.select); XCTAssert(item.waitForExistence(timeout: 3)); pause(0.5)
        press(.up, 4); press(.select); pause(1.5)
        press(.down, 6); pause(1); shot("catalog-deep")
        let focused = app.buttons.matching(NSPredicate(format: "hasFocus == true"))
        XCTAssertEqual(focused.count, 1)
        let label = focused.firstMatch.label
        pause(2)
        XCTAssertEqual(focused.firstMatch.label, label)
    }

    /// Раздел «Фильмы» с пульта: сага, полка по времени, а «Сообщить, когда выйдет» — на странице фильма.
    func testFilms() {
        var app = start("-tab", "movies"); pause(4)
        let saga = labeled(app, "Северный ветер. Посмотрено 2 из")
        // Фокус спускается по той колонке, где стоял, поэтому сначала ряд, потом начало ряда
        let row = app.buttons.matching(NSPredicate(format: "hasFocus == true AND (label CONTAINS '. дальше «' OR label CONTAINS '. начать «')"))
        for _ in 0..<8 where row.count == 0 { press(.down) }
        for _ in 0..<4 where !saga.hasFocus { press(.left) }
        pause(1); shot("films-sagas"); XCTAssert(saga.hasFocus)
        press(.select); pause(3); shot("saga")
        XCTAssert(app.buttons["Продолжить часть 3"].hasFocus)
        press(.down); pause(1.2); shot("saga-parts")
        press(.menu); pause(1.5); XCTAssert(saga.hasFocus)
        let short = app.buttons["До полутора часов"], long = app.buttons["На весь вечер"]
        for _ in 0..<8 where !short.hasFocus && !long.hasFocus { press(.down) }
        if short.hasFocus { press(.right) }
        press(.select); pause(2); shot("films-time")
        XCTAssert(long.isSelected && long.hasFocus)

        app = start("-open", "title:paper-boats"); pause(4)
        let ask = app.buttons["Сообщить, когда выйдет"]
        for _ in 0..<3 where !ask.hasFocus { press(.down) }
        shot("title-premiere"); XCTAssert(ask.hasFocus)
        press(.select); XCTAssert(app.buttons["Сообщим, когда выйдет"].waitForExistence(timeout: 5)); shot("title-premiere-on")
    }

    func testTitle() {
        let app = start("-open", "title:saito"); pause(4); shot("title")
        // Страница открыта в обход главной: первое нажатие только ставит фокус
        press(.down, 2); XCTAssert(labeled(app, "Jaskier").hasFocus)
        press(.select); pause(1.5); shot("title-tracks")
        press(.menu); pause(1); press(.down); pause(1.2); shot("title-seasons")
        press(.down); pause(1.2); shot("title-episodes")
        press(.down); pause(1.2); shot("title-franchise")
    }

    /// «Без спойлеров»: серия открывается из системного меню долгого нажатия.
    func testSpoilers() {
        let app = start("-open", "title:saito", "-spoil", "YES"); pause(4)
        press(.down, 4)
        for _ in 0..<4 where !labeled(app, "Серия 8").hasFocus { press(.right) }
        pause(1.2); shot("spoilers")
        XCTAssert(labeled(app, "Серия 8").hasFocus && !labeled(app, "8. ").exists)
        remote.press(.select, forDuration: 1.5); pause(1); shot("spoilers-menu")
        XCTAssert(app.descendants(matching: .any)["Показать серию"].firstMatch.waitForExistence(timeout: 3))
        press(.select); pause(1.5); shot("spoilers-one")
        XCTAssert(labeled(app, "8. Станция, которой нет").exists)
    }

    /// «Напомнить, что было»: кнопка справа от озвучки, всё на одном экране, «Продолжить» включает серию.
    func testRecall() {
        let app = start("-open", "title:saito", "-away", "24")
        let remind = app.buttons["Напомнить, что было"]
        XCTAssert(remind.waitForExistence(timeout: 15)); pause(2)
        press(.down, 2)
        for _ in 0..<3 where !remind.hasFocus { press(.right) }
        pause(1); shot("recall-long"); XCTAssert(remind.hasFocus)
        press(.select); pause(2.5); shot("recall")
        XCTAssert(app.staticTexts["До этого"].exists && app.staticTexts["2 сезон, 6 серия"].exists && !app.staticTexts["2 сезон, 7 серия"].exists)
        let go = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Продолжить 2' AND hasFocus == true")).firstMatch
        XCTAssert(go.exists)
        press(.menu); pause(1.5); XCTAssert(remind.hasFocus)
        press(.select); pause(2.5); shot("recall-again"); press(.select)
        pause(5); shot("recall-play")
        press(.down); pause(1.5)
        for _ in 0..<5 where !app.staticTexts["ТАЙМЕР СНА"].exists { press(.right); pause(0.8) }
        XCTAssert(app.staticTexts["ТАЙМЕР СНА"].exists, "открылся плеер")
    }

    /// Долгое нажатие на карточке: системное меню.
    func testGlance() {
        let app = start(); pause(4)
        press(.down, 2); press(.right); pause(1)
        XCTAssert(labeled(app, "Продолжить: ").exists && !labeled(app, "Подробнее").hasFocus)
        remote.press(.select, forDuration: 1.5); pause(1); shot("glance")
        XCTAssert(app.descendants(matching: .any)["Отметить просмотренным"].firstMatch.exists)
    }

    /// Реплика внизу кадра не ложится на список под вкладкой, а вкладка открывается и второй раз.
    func testSettingsOverSubtitles() {
        let app = start("-open", "play:saito", "-at", "68000"); pause(5)
        for n in 1...2 {
            press(.down); pause(1.5)
            if n == 1 { press(.right, 2); pause(1); shot("player-over-shift") }
            for _ in 0..<5 where !app.staticTexts["ТАЙМЕР СНА"].exists { press(.right); pause(0.6) }
            XCTAssert(app.staticTexts["ТАЙМЕР СНА"].exists); shot("player-over-\(n)")
            press(.menu, 1); pause(1.5)
        }
        shot("player-over-closed")
    }

    func testPlayer() {
        let app = start("-open", "play:saito"); pause(5); shot("player-skip")
        press(.select); pause(2); shot("player-skipped")
        press(.down); pause(1.5); shot("player-info")
        for _ in 0..<5 where !app.staticTexts["ТАЙМЕР СНА"].exists { press(.right); pause(0.8) }
        XCTAssert(app.staticTexts["ТАЙМЕР СНА"].exists); shot("player-settings")
        press(.down); press(.right, 2); press(.down, 2); press(.select); pause(1); shot("player-sleep")
        let chosen = app.buttons.matching(NSPredicate(format: "label BEGINSWITH '30' AND selected == true")).firstMatch
        XCTAssert(chosen.exists)
        XCTAssertFalse(app.buttons["Пропустить опенинг"].exists, "кнопка поверх списка")
        press(.up, 4)
        press(.menu, 1); pause(2); shot("player-closed")
        press(.playPause); pause(1.5); shot("player-pause")
        press(.menu, 2); pause(2)
        XCTAssert(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Подробнее'")).firstMatch.waitForExistence(timeout: 6))
    }

    func testNextEpisode() {
        _ = start("-open", "play:saito", "-at", "138500"); pause(6); shot("player-next")
        press(.select); pause(5); shot("player-next-opened")
    }

    func testReleases() {
        let app = start("-open", "title:archipelago", scenario: "downloader")
        XCTAssert(app.buttons["Найти раздачу"].waitForExistence(timeout: 10)); pause(2); shot("title-missing")
        // Первое нажатие только ставит фокус
        press(.select); XCTAssert(app.buttons["Найти раздачу"].hasFocus)
        press(.select); pause(1); shot("releases-search")
        XCTAssert(app.buttons["Смотреть"].waitForExistence(timeout: 8)); pause(1); shot("releases")
        XCTAssert(app.buttons["Смотреть"].hasFocus)
        press(.down); press(.select); pause(0.5)
        XCTAssert(app.buttons["Смотреть"].hasFocus); shot("releases-chosen")
        press(.up); press(.down)
        XCTAssert(app.buttons["Смотреть"].hasFocus)
        press(.select)
        XCTAssert(app.staticTexts["Ищем участников…"].waitForExistence(timeout: 15)); shot("player-peers")
        XCTAssert(app.staticTexts["Раздача не отвечает: сейчас нет участников"].waitForExistence(timeout: 10)); shot("player-refused")
        press(.select); pause(3); shot("player-peers-again")
        press(.select)
        XCTAssert(app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Продолжить'")).firstMatch.waitForExistence(timeout: 8)); pause(1); shot("title-from-release")
    }

    /// Чужая комната: полка на главной, вход, участники в сведениях плеера, пауза для всех.
    func testRoom() {
        let app = start(scenario: "room"); pause(4)
        press(.down, 2); pause(1); shot("rooms-shelf")
        XCTAssert(labeled(app, "Присоединиться: Станция Сайто").hasFocus)
        press(.select); pause(6); shot("room")
        press(.down); pause(1.5); shot("room-info")
        press(.right, 2); pause(1.5); shot("room-people")
        press(.right); pause(1.5); shot("room-offset")
        press(.menu); pause(1); press(.playPause); pause(1.5); shot("room-paused")
        press(.menu, 2); pause(2)
        XCTAssert(labeled(app, "Присоединиться: Станция Сайто").waitForExistence(timeout: 8))
    }

    func testAsk() {
        let app = start("-open", "title:lamplighter")
        XCTAssert(app.buttons["Попросить"].waitForExistence(timeout: 10)); pause(2)
        press(.select); XCTAssert(app.buttons["Попросить"].hasFocus); shot("ask-title")
        press(.select); XCTAssert(app.buttons["Все сезоны"].waitForExistence(timeout: 5)); pause(1); shot("ask-seasons")
        press(.down, 2); press(.select)
        let status = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Вы попросили'")).firstMatch
        XCTAssert(status.waitForExistence(timeout: 6)); pause(1); shot("ask-sent")
    }

    func testDecide() {
        let app = start("-open", "screen:requests", scenario: "downloader")
        XCTAssert(app.buttons["Одобрить"].firstMatch.waitForExistence(timeout: 10)); pause(2)
        press(.down); press(.right); pause(0.5); shot("requests")
        XCTAssert(app.buttons["Одобрить"].firstMatch.hasFocus)
        press(.select)
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Одобрена, ищем'")).firstMatch.waitForExistence(timeout: 6)
            || app.buttons.matching(NSPredicate(format: "label CONTAINS 'Одобрена, ищем'")).firstMatch.exists)
        _ = start("-open", "title:northern-light", scenario: "downloader"); pause(4); shot("follow-status")
        let title = start("-open", "title:saito", scenario: "downloader"); pause(4)
        press(.select); press(.right, 4); XCTAssert(title.buttons["Следить"].hasFocus)
        press(.select); pause(1.5); shot("follow")
        press(.down); press(.select); pause(0.5)
        for _ in 0..<8 where !title.buttons.matching(NSPredicate(format: "label == 'Следить' AND hasFocus == true")).firstMatch.exists { press(.down) }
        press(.select)
        XCTAssert(title.buttons["Изменить слежение"].waitForExistence(timeout: 6)); pause(1); shot("follow-on")
    }

    func testCollectionsAndNotices() {
        let app = start("-tab", "list"); pause(3)
        press(.down); press(.right); pause(0.5); press(.select); pause(1.5); shot("collections")
        press(.down); pause(0.5); press(.left); XCTAssert(labeled(app, "На вечер").hasFocus)
        press(.select); pause(2); shot("collection")
        XCTAssert(labeled(app, "Последний вагон").exists)
        let news = start("-tab", "settings"); pause(3)
        for _ in 0..<5 where !labeled(news, "Уведомления").hasFocus { press(.down); pause(0.4) }
        shot("settings-top"); press(.select); pause(2); shot("notices")
        XCTAssert(news.buttons["Прочитать все"].exists)
        press(.select); pause(3); shot("notice-opened")
        XCTAssert(labeled(news, "Продолжить").exists)
    }

    /// Любимая озвучка в «Аниме», список студий и страница тайтла.
    func testDubs() {
        let app = start("-tab", "anime", "-dub", "ask")
        XCTAssert(app.buttons["Отмечать"].waitForExistence(timeout: 12)); pause(2); shot("dubs-ask")
        press(.down); press(.down); pause(0.5)
        for _ in 0..<4 { press(.down); pause(0.8) }
        shot("dubs-season")
        _ = start("-open", "screen:studios"); pause(3); shot("dubs-studios")
        let title = start("-open", "title:saito")
        XCTAssert(title.staticTexts.matching(NSPredicate(format: "label CONTAINS 'озвучено до 8-й серии'")).firstMatch.waitForExistence(timeout: 12)); pause(1.5); shot("dubs-title")
    }

    func testSections() {
        for t in ["movies", "anime", "list", "search", "settings"] { _ = start("-tab", t); pause(3.5); shot(t) }
        _ = start(scenario: "login"); pause(4); shot("state-login")
        _ = start(scenario: "empty"); pause(3); shot("state-empty")
        _ = start(scenario: "error"); pause(3); shot("state-error")
    }

    /// Плагины с пульта: меню у тайтла, страница листается по фокусу, вход — кодом с экрана.
    func testPlugins() {
        var app = start("-open", "title:saito"); pause(4.5)
        press(.down); if !labeled(app, "Продолжить").hasFocus { press(.up) }
        for _ in 0..<8 where !focused(app, app.buttons["Ещё"]) { press(.right) }
        XCTAssert(focused(app, app.buttons["Ещё"]))
        press(.select); pause(1); shot("plugin-menu"); press(.select); pause(1)
        // Всплывающего текста в дереве доступности телевизора нет: он виден на снимке
        XCTAssert(focused(app, app.buttons["Ещё"])); shot("plugin-done")
        for _ in 0..<16 where !app.staticTexts["Все копии"].isHittable { press(.down) }
        pause(1); shot("plugin-section")

        app = start("-open", "plugin:pl2"); pause(4); shot("plugin-page")
        XCTAssert(app.staticTexts["Цель недели"].exists)
        for _ in 0..<12 where !app.buttons["Убрать: Итоги прошлой недели"].isHittable { press(.down) }
        pause(1); shot("plugin-page-2")
        XCTAssert(app.buttons["Убрать: Итоги прошлой недели"].exists)

        app = start("-open", "account:pl3"); pause(4); shot("account")
        press(.down, 2); shot("account-focus"); press(.select)
        XCTAssert(app.staticTexts["КИНО-42"].waitForExistence(timeout: 5)); pause(0.7); shot("account-code")
        XCTAssert(app.buttons["Проверить"].waitForExistence(timeout: 15)); pause(1); shot("account-on")
    }

    /// Свои плагины с пульта: каталог, вопрос о правах, установка; данные вводят не здесь.
    func testOwnPlugins() {
        let app = start("-open", "screen:plugins"); pause(4); shot("own-plugins")
        XCTAssert(labeled(app, "Ночная полка").exists)
        for _ in 0..<6 where !focused(app, labeled(app, "Добавить из")) { press(.down) }
        press(.select); XCTAssert(labeled(app, "Чердак").waitForExistence(timeout: 5)); pause(1); shot("own-catalog")
        for _ in 0..<6 where !focused(app, labeled(app, "Чердак")) { press(.down) }
        press(.select); XCTAssert(app.buttons["Поставить"].firstMatch.waitForExistence(timeout: 5)); pause(1); shot("own-rights")
        for _ in 0..<3 where !focused(app, app.buttons["Поставить"].firstMatch) { press(.up) }
        press(.select); pause(3); shot("own-new")
        XCTAssert(app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH 'Включён'")).firstMatch.exists)
        XCTAssert(app.buttons["Удалить плагин"].exists)
    }
}
