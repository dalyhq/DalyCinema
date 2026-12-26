namespace DalyCinema.Core.Tests;

public class WordsTests {
    [Fact] public void PhrasesAreFilledAndTranslated() {
        Assert.Equal("Аккаунт: Мира", L("Аккаунт: %@", "Мира"));
        using var _ = In("en");
        Assert.Equal("Settings", L("Настройки"));
        Assert.Equal("нет такой 5 %", L("нет такой %@ %%", 5));
        Assert.Equal("б а", Words.Fill("%2$@ %1$@", ["а", "б"]));
    }
    [Fact] public void NumbersChooseTheirForm() {
        static string Episodes(int n) => Count(n, "серия", "серии", "серий");
        Assert.Equal(["1\u00A0серия", "3\u00A0серии", "12\u00A0серий", "21\u00A0серия"], new[] { 1, 3, 12, 21 }.Select(Episodes));
        using (In("en")) Assert.Equal(["1\u00A0episode", "3\u00A0episodes", "21\u00A0episodes"], new[] { 1, 3, 21 }.Select(Episodes));
        using (In("uk")) Assert.Equal(["1\u00A0серія", "3\u00A0серії", "12\u00A0серій", "21\u00A0серія"], new[] { 1, 3, 12, 21 }.Select(Episodes));
    }
    /// <summary>Языка ещё нет в словарях: формы — по правилам системы, слова — английские, дроби — свои</summary>
    [Fact] public void LanguagesToCome() {
        static string Take(string code, params int[] n) { Lang.Use(code, c => c == code ? new() { ["день|дня|дней"] = "a|b|c|d|e|f" } : null); try { return string.Concat(n.Select(x => Plural(x, "день", "дня", "дней"))); } finally { Lang.Use("ru"); } }
        Assert.Equal("abbcc", Take("pl", 1, 2, 23, 5, 112));
        Assert.Equal("aaaa", Take("ja", 0, 1, 2, 5));
        Assert.Equal("abcdef", Take("ar", 0, 1, 2, 3, 11, 100));
    }
    [Fact] public void EveryLanguageIsInside() {
        Assert.Equal(["en", "ru", "uk"], Lang.All.Where(c => c is "en" or "ru" or "uk"));
        Assert.Equal(["Русский", "English", "Українська"], new[] { "ru", "en", "uk" }.Select(Lang.Name));
        using var _ = In("uk");
        // Короткое слово и единица не отрываются
        Assert.Contains('\u00A0', L("На\u00A0связи"));
    }
    [Fact] public void LanguageFollowsTheLibraryThePersonKnows() {
        string[] all = ["ru", "en", "uk"];
        Assert.Equal("ru", Lang.Pick(all, null, "ru", ["en-US", "ru-RU"]));
        Assert.Equal("en", Lang.Pick(all, null, "ru", ["en-US", "de"]));
        Assert.Equal("uk", Lang.Pick(all, "uk", "ru", ["en"]));
        Assert.Equal("en", Lang.Pick(all, null, null, ["ja"]));
    }
}
