@testable import DalyCinema
import Testing

/// Форма слова при числе — на том языке, на котором запущено приложение: `-testLanguage uk`.
struct LanguageTests {
    @Test func formsFollowTheLanguage() throws {
        let slavic = [2, 0, 1, 2, 2, 2]
        let known = ["ru": slavic, "uk": slavic, "pl": [2, 0, 1, 2, 2, 2], "en": [1, 0, 1, 1, 1, 1]]
        let got = [0, 1, 2, 5, 11, 112].map(Lang.now.form)
        print("ЯЗЫК \(Lang.now.code): \(got) — \(Format.count(2, "серия", "серии", "серий")), \(L("Мой список")), \(L("Настройки"))")
        if let want = known[Lang.now.code] { #expect(got == want) }
    }
}
