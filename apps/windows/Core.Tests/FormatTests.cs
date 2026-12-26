using System.Globalization;
using System.Text.RegularExpressions;

namespace DalyCinema.Core.Tests;

// Те же случаи, что в apps/apple/Tests/CoreTests.swift. Фразы — русские: язык по умолчанию.

public class FormatTests {
    [Fact] public void WhyRecommended() {
        static DiscoverItem Item(string extra) => Read<DiscoverItem>($$"""{"provider":"tmdb","id":7,"kind":"movie","anime":false,"title":"Т","available":false,"genres":[]{{extra}}}""");
        Assert.Null(Item("").Why);
        Assert.Equal("Ваш жанр: драма", Item(""","match":null,"reason":"Ваш жанр: драма" """).Why);
        Assert.Equal($"Подходит на 87{Nb}% · Ваш жанр: драма", Item(""","match":87,"reason":"Ваш жанр: драма" """).Why);
    }
    [Fact] public void MyShows() {
        static string Text(string extra) {
            var s = Read<MyShow>($$"""{"title":{"id":"t","kind":"series","anime":false,"title":"Т","genres":[],"liked":0,"addedAt":"2026-12-20T10:00:00Z"},{{extra}}}""");
            var t = Format.Show(s, Noon(2026, 12, 23, 23, 50));
            return $"{t.Sub} | {t.Note}".Replace(Nb, " ");
        }
        const string target = """ "target":{"titleId":"t","episodeId":"e","season":1,"episode":4,"positionMs":0,"durationMs":100,"state":"next"}""";
        Assert.Equal("1 сезон · 4 серия | Осталось 3 серии\nНовая серия завтра", Text($$""" "left":3,"ready":3,{{target}},"next":{"season":1,"episode":7,"date":"2026-12-24"}"""));
        Assert.Equal("1 сезон · 4 серия | Осталась 21 серия, на сервере — 2", Text($""" "left":21,"ready":2,{target}"""));
        Assert.Equal("2 сезон · 1 серия · на сервере нет | Осталась 1 серия", Text(""" "left":1,"ready":0,"target":null,"absent":{"season":2,"episode":1,"title":null,"date":"2026-12-20"}"""));
        Assert.Equal("Новая серия 2 сентября 2027 | 3 сезон · 1 серия", Text(""" "left":0,"ready":0,"next":{"season":3,"episode":1,"date":"2027-09-02"}"""));
        Assert.Equal("Вышедшее просмотрено | Дата новой серии неизвестна", Text(""" "left":0,"ready":0"""));
    }
    [Fact] public void LongTitlesGetSmaller() => Assert.Equal([1.0, 0.78, 0.78, 0.58, 0.58], new[] { 28, 29, 60, 61, 140 }.Select(n => Format.HeadingScale(new('я', n))));
    [Fact] public void Numbers() {
        Assert.Equal([$"2{Nb}сезона", $"11{Nb}серий", $"21{Nb}серия"], [Format.Seasons(2), Format.Episodes(11), Format.Episodes(21)]);
        Assert.Equal(["1:34", "1:02:03"], new[] { 94_000, 3_723_000 }.Select(Format.Clock));
        Assert.Equal([$"1{Nb}ч 58{Nb}мин", $"1{Nb}мин"], new[] { 7_080_000, 1000 }.Select(Format.Runtime));
        Assert.Equal(["1,25×", "1×", "1,1×", "10×"], new[] { 1.25, 1, 1.1, 10 }.Select(Format.Speed));
        Assert.Equal($"1,4{Nb}ГБ", Format.Size(1_400_000_000));
        Assert.Equal($"14,2{Nb}ГБ", Format.Size(14_200_000_000));
        Assert.Equal(["0", $"+150{Nb}мс", $"−1,2{Nb}с"], new[] { 0, 150, -1200 }.Select(Format.Offset));
        Assert.Equal("1–3, 5", Format.Ranges([5, 3, 1, 2, 2]));
    }
    [Fact] public void PlayButton() {
        var t = new PlayTarget("s", 92_000, 1_450_000, PlayState.Resume, Season: 2, Episode: 7);
        Assert.Equal("Продолжить 2×07", Format.Play(t));
        Assert.Equal("Смотреть снова", Format.Play(t with { Season = null, State = PlayState.Rewatch }));
    }
    /// <summary>Прежний сервер о прошлом просмотре молчит: напоминать нечего</summary>
    [Fact] public void Recall() {
        static PlayTarget Target(string extra) => Read<PlayTarget>($$"""{"titleId":"s","season":2,"episode":7,"positionMs":690000,"durationMs":1450000,"state":"resume"{{extra}}}""");
        Assert.Null(Target("").Recall);
        var t = Target(""","recall":"2026-12-01T10:00:00.5Z" """);
        Assert.Equal($"Вы остановились на{Nb}12-й минуте: 2 сезон, 7 серия", Format.Stopped(t));
        Assert.Equal("Дальше — 2 сезон, 7 серия", Format.Stopped(t with { State = PlayState.Next }));
        var at = t.Recall!.Value;
        Assert.True(!Format.LongAgo(at, at.AddDays(13)) && Format.LongAgo(at, at.AddDays(15)));
    }
    [Fact] public void DatesInWords() {
        var now = Noon(2026, 12, 23);
        Assert.Equal("только что", Format.Ago(now.AddSeconds(-20), now));
        Assert.Equal("22 октября 2026 г.", Regex.Replace(Format.Ago(Noon(2026, 10, 22), now), @"\p{Z}", " "));
        Assert.Equal("3 декабря", Format.Day(new DateOnly(2026, 12, 3), year: false));
        static string Day(string code) { using var _ = In(code); return Format.Day(new DateOnly(2026, 12, 3), year: false); }
        Assert.Equal(["December 3", "3 грудня", "3. Dezember", "12月3日", "3 de diciembre"], new[] { "en", "uk", "de", "ja", "es" }.Select(Day));
        foreach (var c in CultureInfo.GetCultures(CultureTypes.AllCultures).Where(c => c.Name.Length > 0)) { var s = Day(c.Name); Assert.True(s.Length > 0 && !s.Contains("2026"), c.Name); }
    }
    /// <summary>Слова системы: их .NET не знает, и берутся они из ICU</summary>
    [Fact] public void AgoInWords() {
        var now = Noon(2026, 12, 23);
        string[] All(string code) { using var _ = In(code); return [.. new[] { 5, 60, 180, 1440, 2880, 20_160 }.Select(min => Format.Ago(now.AddMinutes(-min), now).Replace(Nb, " "))]; }
        Assert.Equal(["5 минут назад", "1 час назад", "3 часа назад", "вчера", "2 дня назад", "14 дней назад"], All("ru"));
        Assert.Equal(["5 minutes ago", "1 hour ago", "3 hours ago", "yesterday", "2 days ago", "14 days ago"], All("en"));
        Assert.Equal(["5 хвилин тому", "1 годину тому", "3 години тому", "учора", "2 дні тому", "14 днів тому"], All("uk"));
        using (In("en")) Assert.Equal(["October 22, 2026", "Japanese", "Japan", "USSR"], [Format.Ago(Noon(2026, 10, 22), now), Format.Language("ja"), Format.Country("JP"), Format.Country("SU")]);
        Assert.Equal(["Японский", "Япония", "СССР", null, "ZZ9"], [Format.Language("ja"), Format.Country("JP"), Format.Country("SU"), Format.Language("qqx"), Format.Country("ZZ9")]);
    }
    [Fact] public void Tracks() {
        var a = new AudioTrack("a", "Русский", DubType.Multi, "eac3", 6, Lang: "ru", Studio: "Северные голоса", OffsetMs: -40);
        Assert.Equal("Северные голоса", Format.AudioName(a));
        Assert.Equal($"Русский · Многоголосая · E-AC-3 5.1 · сдвиг −40{Nb}мс", Format.AudioMeta(a));
        Assert.Equal("Японский · для слабослышащих", Format.SubtitleName(new("s", "Японский", SubtitleFormat.Srt, Lang: "ja", Sdh: true)));
    }
    /// <summary>Подписи идут за языком приложения, а не процесса</summary>
    [Fact] public void ProcessCultureDoesNotMatter() {
        var was = CultureInfo.CurrentCulture;
        try {
            CultureInfo.CurrentCulture = CultureInfo.GetCultureInfo("de-DE");
            using var _ = In("en");
            Assert.Equal([$"1.4{Nb}GB", "1.25×", $"5.4{Nb}Mbps"], [Format.Size(1_400_000_000), Format.Speed(1.25), Format.InsideFile(new("checked", Bitrate: 5_400_000))]);
        } finally { CultureInfo.CurrentCulture = was; }
    }
}
