namespace DalyCinema.Core;

/// <summary>Оценка службы: TMDB, IMDb, плагин</summary>
public sealed record ScoreFrom(string Source, string Name, double Value, double Max);
/// <summary>Ответ на «Статус» и «Оценку». Прежний сервер `Liked` не присылает</summary>
public sealed record Marks(WatchStatus? MyStatus = null, int? MyScore = null, bool InList = false, int? Liked = null);

/// <summary>Своя оценка 1…10. С «нравится» это одно мнение: от восьми — нравится, до четырёх — нет</summary>
public static class Score {
    public const int Least = 1, Most = 10;
    private static string[] All => [L("ужасно"), L("очень плохо"), L("плохо"), L("слабо"), L("средне"), L("неплохо"), L("хорошо"), L("очень хорошо"), L("отлично"), L("шедевр")];
    public static string Word(int n) => All[Math.Clamp(n, Least, Most) - 1];
    public static int Liked(int? n) => n switch { null => 0, >= 8 => 1, <= 4 => -1, _ => 0 };
    public static string Text(ScoreFrom r) => r.Max == 100 ? $"{Format.Round(r.Value)}{Format.Nb}%" : Format.Rating(r.Value);

    public sealed record Average(double Value, string? Name);
    /// <summary>Имя есть, когда оценил один. Средняя среди друзей, которые показывают, что смотрят: остальных сервер не присылает</summary>
    public static Average? Friends(IEnumerable<TitleFriend> list) =>
        list.Where(f => f.Score != null).ToArray() is { Length: > 0 } rated ? new(rated.Average(f => f.Score!.Value), rated is [var one] ? one.Name : null) : null;
}
