namespace DalyCinema.Core;

/// <summary>Date — день выхода, «2026-12-29»</summary>
public sealed record EpisodePlace(int Season, int Episode, string? Title = null, string? Date = null) { internal string Text => L("%@ сезон · %@ серия", Season, Episode); }

public enum ShowState { Play, Absent, Wait }
/// <summary>Сериал, который человек смотрит: что включить, чего ещё нет на сервере и чего ждать</summary>
public sealed record MyShow(
    TitleCard Title,
    // Сколько вышло и не просмотрено; Ready — сколько из них есть на сервере
    int Left,
    int Ready,
    PlayTarget? Target = null,
    string? Still = null,
    EpisodePlace? Absent = null,
    EpisodePlace? Next = null) {
    public string Id => Title.Id;
    public ShowState State => Target != null ? ShowState.Play : Left > 0 ? ShowState.Absent : ShowState.Wait;
}

public sealed record ShowText(string Sub, string Note);

public static partial class Format {
    /// <summary>«завтра», «29 декабря», а через полгода и дальше — ещё и год</summary>
    public static string? Day(string date, Date? now = null) => Parse(date) is not { } at ? null : (at.DayNumber - Today(now).DayNumber) switch {
        0 => L("сегодня"),
        1 => L("завтра"),
        var days => at.ToString(days > 180 ? "d MMMM yyyy" : "d MMMM", Lang.Culture),
    };
    /// <summary>Под карточкой — одна строка: что дальше и сколько осталось</summary>
    public static string Brief(MyShow s, Date? now = null) => Show(s, now).Sub is var sub && s.State == ShowState.Play ? L("%@ · осталось %@", sub, s.Left) : sub;
    /// <summary>Какая серия, сколько осталось и, своей строкой, когда новая</summary>
    public static ShowText Show(MyShow s, Date? now = null) {
        var next = s.Next?.Date is { } d ? Day(d, now) : null;
        if (s.State == ShowState.Wait) return next == null ? new(L("Вышедшее просмотрено"), L("Дата новой серии неизвестна")) : new(L("Новая серия %@", next), s.Next!.Text);
        var left = Words.Plural(s.Left, "Осталась\u00A0{n} серия", "Осталось\u00A0{n} серии", "Осталось\u00A0{n} серий").Replace("{n}", $"{s.Left}")
            + (s.Ready > 0 && s.Ready < s.Left ? L(", на\u00A0сервере\u00A0— %@", s.Ready) : "");
        var sub = s.Target != null ? Place(s.Target) ?? "" : (s.Absent == null ? "" : $"{s.Absent.Text} · ") + L("на\u00A0сервере нет");
        return new(sub, Join("\n", left, next == null ? null : L("Новая серия %@", next))!);
    }
}
