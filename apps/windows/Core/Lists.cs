namespace DalyCinema.Core;

/// <summary>Во что сервер умеет выгружать списки</summary>
public enum ListKind { Json, Mal, Letterboxd, Imdb }
public static class ListKindNames {
    public static string Title(this ListKind k) => k switch { ListKind.Mal => "MyAnimeList", ListKind.Letterboxd => "Letterboxd", ListKind.Imdb => "IMDb", _ => "DalyCinema" };
    public static string File(this ListKind k) => k.Title().ToLowerInvariant();
    public static string Note(this ListKind k) => k switch {
        ListKind.Mal => L("Аниме: статусы, серии и\u00A0оценки"),
        ListKind.Letterboxd => L("Просмотренные фильмы и\u00A0оценки"),
        ListKind.Imdb => L("Просмотренные фильмы, сериалы и\u00A0оценки"),
        _ => L("Всё без потерь: на\u00A0другой сервер или про\u00A0запас"),
    };
}

/// <summary>Сколько тайтлов попадёт в каждый файл</summary>
public sealed record ListExport(int Json, int Mal, int Letterboxd, int Imdb) {
    public int this[ListKind k] => k switch { ListKind.Mal => Mal, ListKind.Letterboxd => Letterboxd, ListKind.Imdb => Imdb, _ => Json };
}

public enum ImportState { Reading, Ready, Running, Done, Failed, Unknown }
/// <summary>Импорт: сервер читает список, показывает найденное и после согласия переносит</summary>
public sealed record ListImport(
    string Source,
    string Name,
    ImportState State,
    int Done,
    int Total,
    // Сколько из найденного у человека уже есть
    int Known,
    Lossy<string> Missing = default,
    // Статус — сколько тайтлов; `none` — только оценка
    Dictionary<string, int>? Statuses = null,
    ListImport.Outcome? Result = null,
    string? Error = null) {
    public sealed record Outcome(int Moved, int Kept, int Added, int? Lost = null);
    public sealed record Part(string Name, int Count);

    public bool Going => State is ImportState.Reading or ImportState.Running;
    public bool Same => Total > 0 && Known == Total;
    public double Share => Total > 0 ? Math.Min(1, (double)Done / Total) : 0;
    public string From => Format.Join(", ", Source == "anilist" ? "AniList" : Enum.GetValues<ListKind>().Where(k => k.Raw() == (Source == "dalycinema" ? "json" : Source)).Select(k => k.Title()).FirstOrDefault(), Name) ?? "";
    public IReadOnlyList<Part> Found => [.. new[] {
        ("watching", L("Смотрю")), ("planned", L("В\u00A0планах")), ("completed", L("Просмотрено")), ("paused", L("Отложено")), ("dropped", L("Брошено")), ("none", L("Только оценка")),
    }.Select(p => new Part(p.Item2, Statuses?.GetValueOrDefault(p.Item1) ?? 0)).Where(p => p.Count > 0)];
}
