namespace DalyCinema.Core;

/// <summary>Как скачанное лежит на диске: у каждого видео своя папка, рядом — картинки, субтитры и кадры для перемотки</summary>
public static class OfflineFiles {
    public const string Video = "video.mp4", Part = "video.part", Poster = "poster.jpg", Backdrop = "backdrop.jpg", Still = "still.jpg", Index = "index.json";

    /// <summary>Имена с сервера в путь как есть не идут</summary>
    public static string Safe(string name) => string.Concat(name.Select(c => char.IsLetterOrDigit(c) || c == '-' ? c : '_'));
    public static string Track(SubtitleTrack t) => Safe(t.Id) + ".vtt";
    public static string Board(int n) => $"board-{n}.jpg";
    /// <summary>Сколько листов кадров у видео</summary>
    public static int Boards(Storyboard b) { var per = Math.Max(1, b.Columns * b.Rows); return (b.Count + per - 1) / per; }

    /// <summary>Список после перезапуска. `size` — размер файла видео, null — его нет. Начатое продолжится с того же места, пропавшее скачается заново</summary>
    public static IReadOnlyList<SavedVideo> Restore(IEnumerable<SavedVideo> items, Func<SavedVideo, string, long?> size) => [.. items.Select(d => d.State == SavedState.Done
        ? size(d, Video) != null ? d : d with { State = SavedState.Waiting, CopyId = null, Bytes = 0 }
        : d with { State = d.Active ? SavedState.Waiting : d.State, Bytes = size(d, Part) ?? 0 })];

    /// <summary>
    /// Сеанс из сохранённого рядом: плеер не отличит его от сеанса сервера, адреса в нём — `file:`. `at` — адрес файла рядом с видео, null — такого нет.
    /// Следующая серия — скачанная, а с сервера — только пока он на связи
    /// </summary>
    public static PlaybackSession? Session(SavedVideo d, IEnumerable<SavedVideo> all, Func<string, string?> at, bool online) {
        if (d.Session is not { } s || at(Video) is not { } video) return null;
        return s with {
            Url = video, Mode = StreamMode.Direct, PositionMs = d.PositionMs > s.DurationMs - 5000 ? 0 : d.PositionMs, Prev = null,
            Next = Offline.After(d, all)?.Episode is { } e ? e with { Available = true } : online ? s.Next : null,
            Title = s.Title with { Poster = at(Poster) ?? s.Title.Poster, Backdrop = at(Backdrop) ?? s.Title.Backdrop },
            Subtitles = s.Subtitles.Select(t => t with { VttUrl = at(Track(t)) ?? t.VttUrl }).ToLossy(),
            Storyboard = s.Storyboard is { } b && at(Board(0)) is { } first ? b with { Url = first.Replace(Board(0), "board-{n}.jpg") } : null,
        };
    }
}
