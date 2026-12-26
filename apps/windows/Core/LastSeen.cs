namespace DalyCinema.Core;

/// <summary>Последние досмотренные серии перед местом остановки, последняя — первой</summary>
public sealed record Recall(PlayTarget Target, Lossy<Episode> Episodes = default);

public static partial class Format {
    /// <summary>За две недели сериал успевает забыться: кнопка становится заметнее. Порог — как на сайте (`utils/recall.ts`)</summary>
    public static bool LongAgo(Date d, Date? now = null) => (now ?? Date.UtcNow) - d > TimeSpan.FromDays(14);
    public static string Stopped(PlayTarget t) {
        var place = Place(t)?.Replace(" · ", ", ") ?? "";
        return t.State == PlayState.Resume ? L("Вы остановились на\u00A0%@-й минуте: %@", t.PositionMs / 60_000 + 1, place) : L("Дальше — %@", place);
    }
    public static string LastSeen(Date d, Date? now = null) => L("Последний раз — %@", Ago(d, now));
}
