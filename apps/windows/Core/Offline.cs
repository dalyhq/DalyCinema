namespace DalyCinema.Core;

// Скачивание для просмотра без сети: договор с сервером и то, что можно решить без сети и диска.

public sealed record OfflineOrder(
    string TitleId,
    string? EpisodeId = null,
    // Дорожка другой серии тоже годится: сервер подберёт такую же
    string? AudioTrackId = null,
    Quality? Quality = null,
    ClientCaps? Caps = null);
public sealed record OfflineOptions(Lossy<AudioTrack> Audio, Lossy<OfflineOptions.Size> Qualities, string? AudioTrackId = null) {
    public sealed record Size(Quality Quality, int Height, long SizeBytes);
}
public enum CopyState { Queued, Preparing, Ready, Failed }
/// <summary>Session — только в ответе на просьбу</summary>
public sealed record OfflineCopy(string Id, CopyState State, long SizeBytes, double? Progress = null, PlaybackSession? Session = null);
/// <summary>Как обстоит дело на сервере после обмена местами</summary>
public sealed record OfflineNow(
    string TitleId,
    // Тайтл больше не открыт этому человеку
    bool Closed,
    string? EpisodeId = null,
    int? PositionMs = null,
    bool? Watched = null,
    long? AgoMs = null);
/// <summary>Обмен местами остановки: `POST /api/offline/sync`, в ответ — `Lossy&lt;OfflineNow&gt;` той же длины</summary>
public sealed record OfflineReport(Lossy<OfflineReport.Seen> Items) {
    public sealed record Seen(string TitleId, string? EpisodeId, Spot? Place);
    public sealed record Spot(int PositionMs, int DurationMs, bool Watched, long AgoMs, string VersionId, string LogId, int WatchedMs, string Platform);

    public static OfflineReport Of(IEnumerable<SavedVideo> sent, string platform, Date now) => new(sent.Select(d => new Seen(d.Card.Id, d.Episode?.Id, d.Place is not { Sent: false } p ? null
        : new(p.PositionMs, p.DurationMs, p.Finished, Math.Max(0, (long)(now - p.At).TotalMilliseconds), d.Session?.Version.Id ?? "", p.LogId, p.WatchedMs, platform))).ToLossy());
}

/// <summary>Где остановились в скачанном</summary>
public sealed record SavedPlace(
    Date At,
    // Просмотр в истории: повтор отправки его не удвоит
    string LogId,
    int PositionMs = 0,
    int DurationMs = 0,
    // Досмотрено хоть раз; нынешний просмотр досмотрен, если место при этом нулевое
    bool Watched = false,
    // Сервер об этом месте знает
    bool Sent = false,
    int WatchedMs = 0) {
    public bool Finished => Watched && PositionMs == 0;
}

public enum SavedState { Waiting, Preparing, Loading, Paused, Done, Failed }
/// <summary>Одно скачанное видео: фильм или серия</summary>
public sealed record SavedVideo(
    TitleCard Card,
    Quality Quality,
    Episode? Episode = null,
    string? AudioTrackId = null,
    SavedState State = SavedState.Waiting,
    // Копия на сервере, пока её не забрали
    string? CopyId = null,
    // Сколько сервер уже приготовил, 0…1
    double? Prepared = null,
    long Bytes = 0,
    long Total = 0,
    string? Error = null,
    PlaybackSession? Session = null,
    SavedPlace? Place = null,
    // Досмотрено здесь, а не когда-то раньше: такое можно убирать само
    bool SeenHere = false) {
    public static string IdOf(string title, string? episode) => episode ?? title;
    public string Id => IdOf(Card.Id, Episode?.Id);
    public bool Active => State is SavedState.Preparing or SavedState.Loading;
    public double Fraction => Total > 0 ? Math.Min(1, (double)Bytes / Total) : 0;
    public bool Watched => Place?.Watched ?? Episode?.Watched ?? Card.Watched;
    public int PositionMs => Place?.PositionMs ?? Session?.PositionMs ?? 0;
    public int DurationMs => Session?.DurationMs ?? Episode?.DurationMs ?? 0;
    public double Progress => PositionMs > 0 && DurationMs > 0 ? Math.Min(1, (double)PositionMs / DurationMs) : 0;
}
/// <summary>То, что лежит на диске рядом с видео: чьё это и с какого сервера</summary>
public sealed record SavedIndex(Me Owner, string Server, Lossy<SavedVideo> Items = default);

public static class Offline {
    /// <summary>Столько загрузок идёт сразу</summary>
    public const int AtOnce = 4;
    /// <summary>Место, которое не занимаем никогда</summary>
    public const long SpareBytes = 500_000_000;

    /// <summary>Что начинать теперь, по порядку очереди</summary>
    public static IReadOnlyList<string> Next(IReadOnlyList<SavedVideo> items) => [.. items.Where(d => d.State == SavedState.Waiting).Take(Math.Max(0, AtOnce - items.Count(d => d.Active))).Select(d => d.Id)];

    /// <summary>Просмотр скачанного сдвинулся: `ended` — доиграло само</summary>
    public static SavedVideo Moved(SavedVideo d, int ms, bool ended, int watchedMs, string logId, Date now) {
        if (d.Session is not { } s) return d;
        var tail = Playback.TailStart(s.Markers, s.DurationMs) ?? s.DurationMs;
        var done = ended || (s.DurationMs > 0 && (ms >= tail || ms * 100L >= s.DurationMs * 93L));
        var before = d.Place?.LogId == logId ? d.Place.WatchedMs : 0;
        return d with { Place = new(now, logId, done ? 0 : ms, s.DurationMs, done || d.Watched, WatchedMs: before + watchedMs), SeenHere = done || d.SeenHere };
    }

    /// <summary>Ответ сервера уже учёл наше место: он и есть правда. Но если за время обмена место сдвинулось, наше свежее</summary>
    public static SavedPlace? Merged(SavedPlace? place, SavedPlace? sent, OfflineNow n, Date now) => place != sent ? place
        // Сервер места не запомнил: слишком рано, чтобы это считать просмотром
        : n.AgoMs is not { } ago ? (place == null ? null : place with { Sent = true })
        : new(now.AddMilliseconds(-ago), place?.LogId ?? "", n.PositionMs ?? 0, place?.DurationMs ?? 0, n.Watched ?? false, true, place?.WatchedMs ?? 0);

    /// <summary>Скачанная следующая серия: та, что назвал сервер, а без неё — ближайшая по номеру</summary>
    public static SavedVideo? After(SavedVideo d, IEnumerable<SavedVideo> items) {
        if (d.Episode is not { } e) return null;
        var ready = items.Where(i => i.State == SavedState.Done && i.Card.Id == d.Card.Id);
        return d.Session?.Next is { } n ? ready.FirstOrDefault(i => i.Episode?.Id == n.Id) : ready.FirstOrDefault(i => i.Episode?.Season == e.Season && i.Episode.Number == e.Number + 1);
    }

    public sealed record Group(TitleCard Card, Lossy<SavedVideo> Items) { public string Id => Card.Id; }
    /// <summary>Последнее скачанное — выше; серии — по порядку</summary>
    public static IReadOnlyList<Group> Groups(IReadOnlyList<SavedVideo> items) {
        var by = items.ToLookup(d => d.Card.Id);
        return [.. items.Reverse().Select(d => d.Card.Id).Distinct().Select(id => new Group(by[id].Last().Card, by[id].OrderBy(d => d.Episode?.Season ?? 0).ThenBy(d => d.Episode?.Number ?? 0).ToLossy()))];
    }

    /// <summary>Что убрать само: досмотренное здесь, о чём сервер уже знает</summary>
    public static IReadOnlyList<string> Stale(IEnumerable<SavedVideo> items, string? playing) => [.. items.Where(d => d.State == SavedState.Done && d.SeenHere && d.Id != playing && d.Place is { Finished: true, Sent: true }).Select(d => d.Id)];

    /// <summary>Одной строкой под названием. `held` — ждём сети</summary>
    public static string Status(SavedVideo d, string? held) => d.State switch {
        SavedState.Waiting => held ?? L("В\u00A0очереди"),
        SavedState.Preparing => held ?? (d.Prepared is { } p ? L("Сервер готовит · %@\u00A0%%", (int)(p * 100)) : L("Сервер готовит")),
        SavedState.Loading => held ?? (d.Total > 0 ? L("%@ из\u00A0%@", Format.Size(d.Bytes), Format.Size(d.Total)) : L("Скачивается")),
        SavedState.Paused => L("Пауза · %@\u00A0%%", (int)(d.Fraction * 100)),
        SavedState.Failed => d.Error ?? L("Не\u00A0скачалось"),
        _ => $"{(d.PositionMs > 0 ? Format.Left(Math.Max(0, d.DurationMs - d.PositionMs)) : d.Watched ? L("Просмотрено") : Format.Quality(d.Quality))} · {Format.Size(d.Total)}",
    };
}
