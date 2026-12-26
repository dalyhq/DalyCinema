using System.Globalization;

namespace DalyCinema.Core;

/// <summary>Фильм ещё не вышел в хорошем качестве</summary>
public sealed record Premiere(
    // День без времени: 2026-12-03
    string Cinema,
    // Уже идёт в кино
    bool Showing = false,
    // null — выпуск не объявлен
    string? Home = null,
    // Просили сказать, когда выйдет
    bool Waiting = false) {
    /// <summary>Чего ждать: выхода, если день объявлен, иначе — премьеры</summary>
    public string When(Date? now = null) => Home != null ? L("Выйдет %@", Day(Home, now)) : L("В\u00A0кино %@%@", Showing ? L("с\u00A0") : "", Day(Cinema, now));
    /// <summary>Строка на странице фильма</summary>
    public string Line(Date? now = null) => Format.Join(" · ", Showing ? L("Пока только в\u00A0кино") : L("Ещё не\u00A0вышел"), Showing && Home == null ? null : When(now))!;

    /// <summary>Год нужен, только когда день далеко</summary>
    public static string Day(string s, Date? now = null) => Format.Parse(s) is { } d ? Format.Day(d, year: Math.Abs(d.DayNumber - Format.Today(now).DayNumber) > 300) : s;
}
public static partial class Format {
    /// <summary>«2026-12-03»; что после — не важно</summary>
    internal static DateOnly? Parse(string s) => DateOnly.TryParseExact(s.Length > 10 ? s[..10] : s, "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var d) ? d : null;
    internal static DateOnly Today(Date? now) => DateOnly.FromDateTime((now ?? Date.Now).LocalDateTime);
}

/// <summary>Другие виды одной полки: берутся по нажатию</summary>
public sealed record ShelfChoice(string Id, string Title);

/// <summary>Out — уже вышла, Progress — 0…1 у начатой</summary>
public sealed record SagaPart(DiscoverItem Item, double Progress, string? Date = null, bool Out = false, bool Watched = false);
/// <summary>Франшиза по порядку. Total и Watched считают вышедшие части</summary>
public sealed record Saga(
    string Id,
    string Name,
    int Total,
    int Watched,
    string? PosterUrl = null,
    string? BackdropUrl = null,
    // null — просмотрено всё, что вышло
    SagaPart? Next = null,
    // Только на странице саги
    Lossy<SagaPart>? Parts = null) {
    public bool Begun => Watched > 0 || Next?.Progress > 0;
    public string Seen => Begun ? L("Посмотрено %@ из\u00A0%@", Watched, Total) : Count(Total, "часть", "части", "частей");
    /// <summary>Место следующей среди всех частей, с нуля</summary>
    public int? NextIndex => Next == null ? null : (Parts ?? []).Index().Where(p => p.Item.Item == Next.Item).Select(p => (int?)p.Index).FirstOrDefault();
}
public sealed record SagaRef(string Id, string Name);
