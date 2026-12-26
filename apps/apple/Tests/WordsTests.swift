import Foundation
import Testing

/// Перевод фразы: ключ собирается из кода, подстановки встают куда надо и ничего не роняют.
struct WordsTests {
    @Test func keyIsThePhraseItself() {
        let name = "Анна", n = 3
        let p: Phrase = "\(name) в\u{00A0}сети: \(n) из 100%"
        #expect(p.key == "%@ в сети: %@ из 100%%" && p.args == ["Анна", "3"])
        #expect(p.source == "Анна в\u{00A0}сети: 3 из 100%" && p.text(.ru) == p.source)
        #expect(Phrase(stringLiteral: "Больше 90% серии").key == "Больше 90%% серии")
    }
    @Test func holesAreFilled() {
        #expect(Phrase.fill("%@ of %@", ["2", "9"]) == "2 of 9")
        #expect(Phrase.fill("%2$@, %1$@ — 5%%", ["a", "b"]) == "b, a — 5%")
        // Лишняя, пустая и оборванная подстановка — не повод падать
        #expect(Phrase.fill("%@ %@", ["a"]) == "a " && Phrase.fill("%9$@", ["a"]) == "" && Phrase.fill("50%", []) == "50")
        #expect(Phrase.fill("%@", ["100% %@"]) == "100% %@")
    }
}

/// Формы слова у русского — свои, без системных словарей: в этих проверках приложения рядом нет.
struct FormTests {
    @Test func russianForms() {
        #expect([1, 2, 5, 11, 21, 104, 0].map(Lang.ru.form) == [0, 1, 2, 2, 0, 1, 2])
    }

    /// Кнопки и фильмы — на одном языке, если человек его знает; его собственный выбор важнее.
    @Test func languageFollowsTheServer() {
        let pick = { (chosen: String?, own: Bool, server: String?, knows: [String]) in
            Lang.pick(["en", "ru", "uk"], chosen: chosen, own: own, server: server, knows: knows, system: "en")
        }
        #expect(pick(nil, false, "ru", ["en-US", "de-US", "ru-US"]) == "ru")
        #expect(pick(nil, false, "ru", ["en-US", "de-US"]) == "en", "русского человек не знает")
        #expect(pick(nil, true, "ru", ["en-US", "ru-US"]) == "en", "язык выбран в настройках системы")
        #expect(pick("uk", false, "ru", ["en-US", "ru-US"]) == "uk")
        #expect(pick("xx", false, nil, ["en-US"]) == "en")
        #expect(pick(nil, false, "de", ["de-DE"]) == "en", "на немецкий не переведено")
    }
}
