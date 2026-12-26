namespace DalyCinema;

// Озвучка, субтитры, версия и качество: выбор, сдвиг, загрузка реплик

sealed partial class PlayerModel {
    /// <summary>Дорожка, которую человек сделал основной для сериала</summary>
    private string? MainAudio { get => Read(field); set => Write(ref field, value); }
    /// <summary>null — не сериал</summary>
    public bool? AudioKept => Session?.Episode == null ? null : MainAudio != null && MainAudio == AudioId;
    public AudioTrack? Audio => Session?.Version.Audio.FirstOrDefault(a => a.Id == AudioId);
    public SubtitleTrack? SubtitleTrack => Session?.Subtitles.FirstOrDefault(s => s.Id == SubtitleId);
    /// <summary>Субтитры выбрал или выключил сам человек: найденные позже его не перебивают</summary>
    private bool choseSubtitle;

    /// <summary>`quiet` — выбрал не этот человек: остальным в комнате не повторяем</summary>
    public void Choose(AudioTrack a, bool quiet = false) {
        if (a.Id == AudioId || Session is not { } s) return;
        AudioId = a.Id;
        if (!quiet) { Together?.Voice(a.Id); KeepAudio(); }
        if (engine?.Voice(a.Id, s.Version.Audio) == true) Report(IsPlaying ? "playing" : "paused"); else Go(() => Reopen(r => r with { AudioTrackId = a.Id }));
    }
    /// <summary>Делает нынешнюю озвучку основной: с ней откроются и остальные серии</summary>
    public void KeepAudio() {
        if (Session is not { } s || Audio is not { } a) return;
        MainAudio = a.Id;
        Go(async () => { try { await api.Call("PUT", $"/api/titles/{s.Title.Id}/prefs", a.Prefs(s.Version.Audio)); } catch { MainAudio = null; if (!s.IsLocal) throw; } });
    }

    /// <summary>null — без субтитров</summary>
    public void Choose(SubtitleTrack? t) {
        if (t?.Id == SubtitleId || Session is not { } s) return;
        choseSubtitle = true;
        // Графические субтитры живут в самом кадре: включить и выключить их может только сервер
        if (t?.Format == SubtitleFormat.Bitmap || s.BurnedSubtitleId != null) {
            if (s.IsLocal) Tell(L("В\u00A0скачанном эти субтитры — часть кадра")); else Go(() => Reopen(r => r with { Subtitle = t == null ? SubtitleChoice.Off : new SubtitleChoice.Track(t.Id) }));
            return;
        }
        SubtitleId = t?.Id;
        LoadCues();
        Report(IsPlaying ? "playing" : "paused");
    }

    public void Choose(Version v) => Go(() => Reopen(r => r with { VersionId = v.Id, Quality = Quality.Original, AudioTrackId = null, Subtitle = SubtitleChoice.ByPreference }));
    public void Choose(Quality q) => Go(() => Reopen(r => r with { Quality = q }));

    private PlaybackRequest Same(PlaybackSession s) => new(s.Title.Id, s.Episode?.Id, s.Version.Id, null, AudioId, SubtitleId is { } id ? new SubtitleChoice.Track(id) : SubtitleChoice.Off, s.Quality);
    /// <summary>Новый сеанс с того же места</summary>
    private async Task Reopen(Func<PlaybackRequest, PlaybackRequest> change) {
        if (Session is not { } s) return;
        // Место просмотра сервер берёт из последнего отчёта
        await Send("paused");
        if (!closed) await Open(change(Same(s)), PositionMs);
    }

    /// <summary>Что можно выбрать в «Качестве»: сами файлы и, для слабой сети, сжатие на сервере. Выбрано всегда одно</summary>
    public sealed record Choice(string Name, string? Meta, bool On, bool Squeezed, Action Pick);
    public IReadOnlyList<Choice> Pictures {
        get {
            // Один файл без сжатия: выбирать не из чего
            if (Session is not { } s || s.Versions.Count <= 1 && s.Qualities.Count <= 1) return [];
            return [.. s.Versions.Select(v => new Choice(v.Label, Format.VersionMeta(v), s.Quality == Quality.Original && v.Id == s.Version.Id, false, () => { if (v.Id != s.Version.Id) Choose(v); else if (s.Quality != Quality.Original) Choose(Quality.Original); })),
                .. s.Qualities.Where(q => q != Quality.Original).Select(q => new Choice(Format.Quality(q), null, s.Quality == q, true, () => { if (q != s.Quality) Choose(q); }))];
        }
    }

    // Сдвиг виден сразу, сохраняется, когда перестали нажимать

    private readonly LiveMap<string, int?> shifts = new();
    private CancellationTokenSource? saving;
    public int SubtitleOffset => SubtitleTrack is { } t ? shifts[t.Id] ?? t.OffsetMs ?? 0 : 0;
    /// <summary>Графические сервер впечатывает в кадр: их уже не сдвинуть</summary>
    public bool CanShift => SubtitleTrack is { } t && t.Format != SubtitleFormat.Bitmap && t.Id != Session?.BurnedSubtitleId;
    public void Shift(int ms) {
        if (Session is not { } s || SubtitleTrack is not { } t) return;
        shifts[t.Id] = ms = Math.Clamp(ms, -600_000, 600_000);
        LoadCuePart();
        Cues = Active(PositionMs);
        saving?.Cancel();
        var stop = saving = new();
        Go(async () => {
            await Task.Delay(700, stop.Token);
            try { await api.Call("PUT", $"/api/versions/{s.Version.Id}/subtitle-offset", Wire.Body(("trackId", t.Id), ("ms", ms))); } catch (ApiError) when (s.IsLocal) { }
        });
    }

    // Реплики

    private IReadOnlyList<Cue> all = [];
    private CancellationTokenSource? reading;
    private readonly HashSet<int> parts = [];
    private int? part;

    private IReadOnlyList<Cue> Active(int ms) => Vtt.Active(all, ms - SubtitleOffset);
    private void Show(int ms) { var c = Active(ms); if (!c.SequenceEqual(Cues)) Cues = c; }
    private void Add(IReadOnlyList<Cue> more) {
        all = Vtt.Merge(all, more);
        // На паузе время не идёт: показать реплику сразу
        Show(PositionMs);
    }
    private void ForgetCues() { reading?.Cancel(); reading = null; all = []; part = null; parts.Clear(); Cues = []; }
    private CancellationToken Reading() { reading?.Cancel(); return (reading = new()).Token; }

    private void LoadCues() {
        ForgetCues();
        if (SubtitleTrack is not { VttUrl: { } path } t) return;
        if (t.PartMs != null) { LoadCuePart(); return; }
        var ct = Reading();
        Go(async () => { if (await Read(path, ct) is { } more) Add(more); else if (!ct.IsCancellationRequested) Tell(L("Субтитры не загрузились")); });
    }
    /// <summary>Файл ещё качается: берём кусок под нынешним местом и следующий за ним</summary>
    private void LoadCuePart() {
        if (SubtitleTrack is not { PartMs: > 0 and var step, VttUrl: { } path }) return;
        var now = Math.Max(0, PositionMs - SubtitleOffset) / step;
        if (now == part) return;
        part = now;
        var ct = Reading();
        Go(async () => {
            for (var n = now; n <= now + 1; n++) {
                if ((long)n * step >= DurationMs || parts.Contains(n)) continue;
                if (await Read($"{path}{(path.Contains('?') ? '&' : '?')}part={n}", ct) is { } more) { parts.Add(n); Add(more); continue; }
                // Кусок ещё не скачан: спросим снова, если за это время никуда не ушли
                await Task.Delay(5000, ct);
                part = null;
                return;
            }
        });
    }
    /// <summary>null — не вышло или уже не нужно</summary>
    private async Task<IReadOnlyList<Cue>?> Read(string path, CancellationToken ct) {
        try {
            var data = path.StartsWith("file:", StringComparison.Ordinal) ? await File.ReadAllBytesAsync(new Uri(path).LocalPath, ct) : await api.Data(path, ct);
            var cues = await Task.Run(() => Vtt.Parse(System.Text.Encoding.UTF8.GetString(data)), ct);
            return ct.IsCancellationRequested ? null : cues;
        } catch (Exception e) when (e is ApiError or IOException or OperationCanceledException or UnauthorizedAccessException) { return null; }
    }
    /// <summary>Сервер нашёл субтитры, пока человек смотрел. Включаются сами, если он ничего не выбирал</summary>
    private void Joined(string id, IReadOnlyList<SubtitleTrack> found) {
        if (Session is not { } s || s.Id != id || found.Where(x => s.Subtitles.All(y => y.Id != x.Id)).ToList() is not { Count: > 0 } fresh) return;
        Session = s with { Subtitles = s.Subtitles.Concat(fresh).ToLossy() };
        if (SubtitleId == null && !choseSubtitle) { SubtitleId = fresh[0].Id; LoadCues(); }
        Tell(L("Нашлись субтитры: %@", Format.SubtitleName(fresh[0])));
    }

    // Как идёт видео

    public IReadOnlyList<(string name, string value)> Stats {
        get {
            if (Session is not { } s) return [];
            static string Mbit(double bps) => L("%@\u00A0Мбит/с", (bps / 1e6).ToString("0.0", Lang.Culture));
            var v = s.Version;
            var all = new List<(string, string)> { (L("Как идёт"), s.Decision?.Video == "transcode" ? L("сервер перекодирует видео") : s.Decision?.Audio == "transcode" ? L("сервер перекодирует звук") : L("без изменений")) };
            if (s.Decision?.Reason is { } why) all.Add((L("Почему"), why));
            all.Add((L("Файл"), Format.Join(" · ", v.Label, Format.Size(v.SizeBytes), v.DurationMs > 0 ? Mbit(v.SizeBytes * 8000.0 / v.DurationMs) : null) ?? ""));
            all.Add((L("Видео"), Format.Join(" · ", Format.Codec(v.Codec), v.Width is { } w ? $"{w}×{v.Height}" : null) ?? ""));
            if (engine?.Size is { width: > 0 } z) all.Add((L("На экране"), $"{z.width}×{z.height}"));
            if (Up.Stat is { } better) all.Add((L("Улучшение"), better));
            if (Audio is { } a) all.Add((L("Звук"), $"{Format.AudioName(a)} · {Format.Codec(a.Codec)}"));
            all.Add((L("Запас"), L("%@\u00A0с", Math.Max(0, BufferedMs - PositionMs) / 1000)));
            if (engine?.NetBps is > 0 and var bps) all.Add((L("Сеть"), Mbit(bps)));
            return all;
        }
    }
}
