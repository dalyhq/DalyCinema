namespace DalyCinema.Core.Tests;

public class OfflineTests {
    private static readonly Date now = Date.FromUnixTimeSeconds(1_800_000_000);
    private static TitleCard Card(string id) => Read<TitleCard>($$"""{"id":"{{id}}","kind":"series","title":"{{id}}","addedAt":"2026-12-20T10:00:00Z"}""");
    private static PlaybackSession Session(Episode? episode, string markers = "[]") => Read<PlaybackSession>($$"""
        {"id":"c","title":{"id":"t","kind":"series","anime":false,"title":"Т","genres":[],"hasDub":false,"hasSubs":false,"inList":false,"liked":0,"watched":false,"addedAt":"2026-12-20T10:00:00Z"},
         "mode":"direct","url":"/api/offline/c/file","quality":"720","qualities":["720"],"durationMs":100000,"positionMs":5000,"versions":[],"selection":{},"subtitles":[],"skip":{"recap":"ask","opening":"ask","ending":"ask","credits":"ask"},"streaming":false,
         "version":{"id":"v","label":"720p","height":720,"codec":"h264","sizeBytes":1,"durationMs":100000,"audio":[],"subtitles":[],"streaming":false},"markers":{{markers}}}
        """) with { Episode = episode };
    private static Episode Ep(int n, int season = 1) => new($"e{season}-{n}", season, n, Available: true, HasDub: true);
    private static SavedVideo Saved(int n, SavedState state = SavedState.Done, int season = 1, string title = "t") => new(Card(title), Quality.P720, Ep(n, season), State: state, Session: Session(Ep(n, season)));

    /// <summary>Одновременно идёт немного, начатые и поставленные на паузу место в очереди не занимают дважды</summary>
    [Fact] public void Queue() {
        SavedState[] states = [SavedState.Done, SavedState.Loading, SavedState.Preparing, SavedState.Paused, SavedState.Failed, SavedState.Waiting, SavedState.Waiting, SavedState.Waiting];
        Assert.Equal(["e1-6", "e1-7"], Offline.Next([.. states.Select((s, i) => Saved(i + 1, s))]));
        Assert.Empty(Offline.Next([.. Enumerable.Range(1, 4).Select(n => Saved(n, SavedState.Loading)), Saved(9, SavedState.Waiting)]));
    }
    [Fact] public void PlaceMovesAndFinishes() {
        var d = Offline.Moved(Saved(1), 40_000, ended: false, 9000, "a", now);
        Assert.Equal(new SavedPlace(now, "a", 40_000, 100_000, WatchedMs: 9000), d.Place);
        Assert.Equal(0.4, d.Progress);
        d = Offline.Moved(d, 50_000, ended: false, 10_000, "a", now);
        Assert.Equal(19_000, d.Place?.WatchedMs);
        // Почти конец — досмотрено, место с начала
        d = Offline.Moved(d, 94_000, ended: false, 0, "a", now);
        Assert.True(d is { Place.Finished: true, PositionMs: 0, SeenHere: true });
        // Пересматривают: отметка остаётся, просмотр в истории — новый
        d = Offline.Moved(d, 10_000, ended: false, 4000, "b", now);
        Assert.True(d.Place is { Watched: true, Finished: false, WatchedMs: 4000 });
        // Титры начались раньше последних процентов
        var film = Saved(2) with { Session = Session(null, """[{"id":"m","type":"credits","startMs":80000,"endMs":100000,"confidence":0.95,"verified":true,"source":"chapters"}]""") };
        Assert.True(Offline.Moved(film, 81_000, ended: false, 0, "c", now).Place?.Finished);
        // Шесть часов в миллисекундах, умноженные на сто, в int не помещаются
        var longOne = Saved(3) with { Session = Session(Ep(3)) with { DurationMs = 21_600_000 } };
        Assert.Equal([false, true], new[] { 10_000_000, 21_000_000 }.Select(ms => Offline.Moved(longOne, ms, ended: false, 0, "d", now).SeenHere));
    }
    /// <summary>Сервер решил, чьё место свежее; но сдвинувшееся за время обмена он ещё не видел</summary>
    [Fact] public void PlacesMerge() {
        var mine = new SavedPlace(now.AddSeconds(-60), "a", 40_000, 100_000);
        var theirs = new OfflineNow("t", Closed: false, PositionMs: 70_000, Watched: false, AgoMs: 5000);
        var nothing = new OfflineNow("t", Closed: false);
        Assert.Equal(mine with { PositionMs = 70_000, Sent = true, At = now.AddSeconds(-5) }, Offline.Merged(mine, mine, theirs, now));
        var later = mine with { PositionMs = 45_000, At = now };
        Assert.Equal(later, Offline.Merged(later, mine, theirs, now));
        // Первые секунды сервер просмотром не считает и ничего не помнит: своё место остаётся
        Assert.Equal(mine with { Sent = true }, Offline.Merged(mine, mine, nothing, now));
        Assert.Equal(70_000, Offline.Merged(null, null, theirs, now)?.PositionMs);
        Assert.Null(Offline.Merged(null, null, nothing, now));
    }
    [Fact] public void NextEpisode() {
        var first = Saved(1);
        SavedVideo[] list = [first, Saved(3), Saved(2), Saved(2, title: "other")];
        string? After(int? next) => Offline.After(first with { Session = first.Session! with { Next = next is { } n ? Ep(n) : null } }, list)?.Id;
        // Сервер назвал следующей другую: пропуск лишнего решает он
        Assert.Equal(["e1-2", "e1-3", null], new int?[] { null, 3, 4 }.Select(After));
        Assert.Null(Offline.After(Saved(1), [Saved(1), Saved(2, SavedState.Loading)]));
    }
    [Fact] public void GroupsAndCleaning() {
        var g = Offline.Groups([Saved(2), Saved(1), Saved(1, season: 2), Saved(5, title: "b"), Saved(3)]);
        Assert.Equal(["t", "b"], g.Select(x => x.Id));
        Assert.Equal(["e1-1", "e1-2", "e1-3", "e2-1"], g[0].Items.Select(x => x.Id));
        var fresh = Offline.Moved(Saved(1), 99_000, ended: true, 0, "a", now);
        // Сервер ещё не знает, что досмотрено: убирать рано
        Assert.Empty(Offline.Stale([fresh], null));
        var seen = fresh with { Place = fresh.Place! with { Sent = true } };
        Assert.Equal(["e1-1"], Offline.Stale([seen], null));
        Assert.Empty(Offline.Stale([seen], "e1-1"));
        // Досмотрено когда-то раньше, а скачано, чтобы пересмотреть
        Assert.Empty(Offline.Stale([seen with { SeenHere = false }], null));
    }
    [Fact] public void SurvivesDisk() {
        var d = Offline.Moved(Saved(1), 40_000, ended: false, 9000, "a", now) with { CopyId = "c", Total = 10, Bytes = 5 };
        Assert.Equal(d, Wire.Read<SavedVideo>(Wire.Write(d)));
        var all = new SavedIndex(Read<Me>("""{"id":"u","name":"Мира","settings":{}}"""), "http://cinema.local/", [d]);
        Assert.Equal(all, Wire.Read<SavedIndex>(Wire.Write(all)));
        // Сломанная запись не уносит остальные
        Assert.Equal(["e1-1"], Read<SavedIndex>($$$"""{"owner":{"id":"u","name":"Мира","settings":{}},"server":"","items":[{"сломано":1},{{{Wire.Node(d).ToJsonString()}}}]}""").Items.Select(x => x.Id));
    }
    /// <summary>Серверу уходит только то место, о котором он не знает</summary>
    [Fact] public void Report() {
        var d = Offline.Moved(Saved(1), 40_000, ended: false, 9000, "a", now.AddSeconds(-3));
        Assert.Equal("""{"items":[{"titleId":"t","episodeId":"e1-1","place":{"positionMs":40000,"durationMs":100000,"watched":false,"agoMs":3000,"versionId":"v","logId":"a","watchedMs":9000,"platform":"windows"}},{"titleId":"t","episodeId":"e1-2"}]}""",
            Wire.Node(OfflineReport.Of([d, Saved(2)], "windows", now)).ToJsonString(Wire.Json));
    }
    [Fact] public void StatusText() {
        static string Text(SavedVideo d, string? held = null) => Offline.Status(d, held).Replace(Nb, " ");
        var d = Saved(1, SavedState.Loading) with { Bytes = 250_000_000, Total = 1_000_000_000 };
        Assert.Equal(0.25, d.Fraction);
        Assert.Equal("Ждёт Wi-Fi", Text(d, "Ждёт Wi-Fi"));
        Assert.Equal("Пауза · 25 %", Text(d with { State = SavedState.Paused }));
        Assert.Equal("Сервер готовит · 40 %", Text(d with { State = SavedState.Preparing, Prepared = 0.4 }));
        Assert.Equal(["В очереди", "Скачивается", "Не скачалось"], new[] { d with { State = SavedState.Waiting }, d with { Total = 0 }, d with { State = SavedState.Failed } }.Select(x => Text(x)));
        Assert.True(!d.Session!.IsLocal && (d.Session with { Url = "file:///a.mp4" }).IsLocal);
    }

    // На диске

    [Fact] public void FilesNamedSafely() {
        Assert.Equal("a___b-1", OfflineFiles.Safe("a/..b-1"));
        Assert.Equal("s_1.vtt", OfflineFiles.Track(new("s:1", "", SubtitleFormat.Vtt)));
        Assert.Equal([1, 1, 2], new[] { 1, 25, 26 }.Select(n => OfflineFiles.Boards(new("b", 160, 90, 5, 5, 1000, n))));
    }
    /// <summary>После перезапуска начатое продолжается, пропавшее качается заново</summary>
    [Fact] public void Restored() {
        SavedState[] states = [SavedState.Done, SavedState.Done, SavedState.Loading, SavedState.Paused];
        var list = OfflineFiles.Restore(states.Select((s, i) => Saved(i + 1, s) with { CopyId = "c" }), (d, name) => (d.Episode!.Number, name) switch { (1, OfflineFiles.Video) => 10, (>= 3, OfflineFiles.Part) => 7, _ => null });
        Assert.Equal([SavedState.Done, SavedState.Waiting, SavedState.Waiting, SavedState.Paused], list.Select(d => d.State));
        Assert.Equal([0, 0, 7, 7], list.Select(d => d.Bytes));
        Assert.Equal(["c", null, "c", "c"], list.Select(d => d.CopyId));
    }
    [Fact] public void LocalSession() {
        var (one, two) = (Saved(1), Saved(2));
        var tracks = new[] { new SubtitleTrack("a", "", SubtitleFormat.Vtt, VttUrl: "/a"), new SubtitleTrack("b", "", SubtitleFormat.Vtt, VttUrl: "/b") }.ToLossy();
        one = one with { Session = one.Session! with { Subtitles = tracks, Next = Ep(9), Storyboard = new("/api/board-{n}.jpg", 160, 90, 5, 5, 1000, 30) } };
        string? At(string name) => name is OfflineFiles.Video or "a.vtt" or "board-0.jpg" ? "file:///x/" + name : null;
        var s = OfflineFiles.Session(one, [one, two], At, online: true)!;
        Assert.True(s is { IsLocal: true, Mode: StreamMode.Direct, PositionMs: 5000 });
        Assert.Equal(["file:///x/a.vtt", "/b"], s.Subtitles.Select(t => t.VttUrl));
        Assert.Equal("file:///x/board-{n}.jpg", s.Storyboard?.Url);
        // Названная сервером серия не скачана: с сервером — она, без него — никакой
        Assert.Equal("e1-9", s.Next?.Id);
        Assert.Null(OfflineFiles.Session(one, [one, two], At, online: false)!.Next);
        Assert.Null(OfflineFiles.Session(one, [one], _ => null, online: true));
    }
}
