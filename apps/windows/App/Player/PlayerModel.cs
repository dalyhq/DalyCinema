using System.Text.Json;
using Microsoft.UI.Dispatching;
using Windows.Media.Playback;

namespace DalyCinema;

/// <summary>Одна «посадка в кресло»: сеанс сервера, проигрыватель, дорожки, отметки, следующая серия</summary>
sealed partial class PlayerModel(AppModel app, Api api, PlaybackRequest request) : Model {
    public abstract record Stage {
        public sealed record Loading : Stage;
        public sealed record Ready : Stage;
        public sealed record Failed(string Why) : Stage;
    }
    /// <summary>Строка поверх видео. `Action` — слово на кнопке рядом. Сравнивается сама с собой: вторая такая же — новая</summary>
    public sealed class Tip(string text, string? action = null, Action? run = null) { public string Text => text; public string? Action => action; public Action? Run => run; }

    public PlaybackRequest Request => request;
    public Api Api => api;
    public AppModel App => app;

    public Stage Phase { get => Read(field); private set => Write(ref field, value); } = new Stage.Loading();
    /// <summary>Файл в раздаче, и сервер ждёт участников: до минуты</summary>
    public bool FindingPeers { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Остаётся и после закрытия: по нему приложение знает, что смотрели</summary>
    public PlaybackSession? Session { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Комната «Смотреть вместе», в которой мы сейчас</summary>
    public string? RoomId => Together?.Id;
    /// <summary>Пока она есть, пауза, перемотка и серия — общие</summary>
    public Together? Together { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Чем рисовать кадр; null — ещё или уже нечем</summary>
    public MediaPlayer? Media { get => Read(field); private set => Write(ref field, value); }

    /// <summary>Улучшение картинки на этом устройстве</summary>
    public Upscaler Up => up ??= new(this);
    private Upscaler? up;
    /// <summary>Сколько точек в самом видео</summary>
    public (double width, double height) Natural { get => Read(field); private set => Write(ref field, value); }

    public bool IsPlaying { get => Read(field); private set => Write(ref field, value); }
    public bool IsBuffering { get => Read(field); private set => Write(ref field, value); }
    public int PositionMs { get => Read(field); private set => Write(ref field, value); }
    public int BufferedMs { get => Read(field); private set => Write(ref field, value); }
    public string? AudioId { get => Read(field); private set => Write(ref field, value); }
    public string? SubtitleId { get => Read(field); private set => Write(ref field, value); }
    public IReadOnlyList<Cue> Cues { get => Read(field); private set => Write(ref field, value); } = [];
    public double Rate { get => Read(field); private set => Write(ref field, value); } = app.Settings?.Player is { RememberSpeed: true, Speed: { } speed } ? Math.Clamp(speed, 0.25, 4) : 1;
    public static readonly IReadOnlyList<double> Speeds = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2];
    public Playback.Offer? Offer { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Кнопка «Пропустить» только что появилась: видна и без управления</summary>
    public bool OfferFresh { get => Read(field); private set => Write(ref field, value); }
    public int? NextLeftMs { get => Read(field); private set => Write(ref field, value); }
    public bool CreditsDismissed { get => Read(field); set => Write(ref field, value); }
    public Tip? Notice { get => Read(field); private set => Write(ref field, value); }
    public bool ShowStats { get => Read(field); set => Write(ref field, value); }
    /// <summary>Картинка заполняет экран, края обрезаны</summary>
    public bool Filled { get => Read(field); set => Write(ref field, value); }
    /// <summary>Стороны самой картинки: по ним стикеры у всех попадают в одно место</summary>
    public double Aspect { get => Read(field); private set => Write(ref field, value); } = 16.0 / 9;

    public double Volume { get => Read(field); set { value = Math.Clamp(value, 0, 1); Write(ref field, value); Loudness(); } } = Math.Clamp(app.Prefs.Number("volume", 1), 0, 1);
    private double before = 1;
    public void Mute() { if (Volume > 0) (before, Volume) = (Volume, 0); else Volume = before; }

    /// <summary>Экран отпускает кадр раньше, чем проигрывателя не станет</summary>
    public event Action? Closing;

    private Engine? engine;
    private MediaKeys? keys;
    private DispatcherQueueTimer? clock;
    private readonly Health health = new(Now);
    private bool closed;
    /// <summary>Последнее открытие: ответы прежних не в счёт</summary>
    private int opening;
    /// <summary>Не вышло само — сколько раз уже пробовали, открывали ли новый сеанс и каких кодеков больше не просим</summary>
    private int tries; private bool reopened; private readonly HashSet<string> refused = [];
    private string? lastError, introduced;
    private double lastReport, steadySince, seekAt;
    private double? drySince;
    private int? pendingMs, seekMs, nextShownAt;
    private readonly HashSet<string> undone = [];
    private readonly Dictionary<MarkerType, int> manualSkips = [];
    /// <summary>Что мы сами просили у плеера и когда: по этому видно, что его остановили мимо нас</summary>
    public bool Asked { get; private set; } = true;
    public double AskedAt { get; private set; }
    private static double Now => ServerClock.Local;

    // Удобное для экрана

    public int DurationMs => Session?.DurationMs ?? 0;
    public string Title => Session?.Title.Title ?? "";
    public string? Subtitle => Session?.Episode is { } e ? Format.Episode(e) : null;
    public bool Ready => Phase is Stage.Ready;

    // Начало и смена серии

    public async Task Start((string id, bool mine)? room, int? at = null) {
        if (closed) return;
        try {
            engine = new Engine();
            engine.Volume = Volume;
            engine.Opened += Arrived; engine.Changed += Changed; engine.Ended += Finished; engine.Landed += Landed; engine.Failed += Broken; engine.Resized += () => Natural = engine?.Size ?? default;
            keys = new MediaKeys(this, engine.Player);
        } catch (Exception e) {
            // Windows без компонентов мультимедиа: такие продают в Европе
            DalyCinema.App.Log(e);
            Phase = new Stage.Failed(L("В\u00A0этой Windows нет компонентов для\u00A0видео. Поставьте «Пакет компонентов мультимедиа» в\u00A0дополнительных компонентах"));
            return;
        }
        Media = engine.Player;
        clock = DispatcherQueue.GetForCurrentThread().CreateTimer();
        clock.Interval = TimeSpan.FromMilliseconds(100);
        clock.Tick += (_, _) => Tick();
        clock.Start();
        if (room is (var id, var mine)) {
            ownRate = Rate;
            var t = Together = new Together(this, id, mine);
            await t.Join();
            // Пока входили, серию могли сменить
            if (Together != null && t.Room?.Episode?.Id is { } e && e != request.EpisodeId) request = new(request.TitleId, e);
        }
        if (closed || Session != null || Phase is not Stage.Loading || opening != 0) return;
        await Open(request, at);
    }
    public void Retry() { (tries, reopened) = (0, false); app.Go(() => Open(request, Session == null ? null : PositionMs)); }

    /// <summary>`at` — продолжить отсюда, а не с места, которое знает сервер</summary>
    private async Task Open(PlaybackRequest ask, int? at = null) {
        if (closed || engine == null) return;
        var own = ++opening;
        Phase = new Stage.Loading();
        (Offer, NextLeftMs, nextShownAt, CreditsDismissed, Notice, seekMs, pendingMs) = (null, null, null, false, null, null, null);
        // Прежняя серия не должна звучать, пока открывается другая
        engine.Drop();
        Changed();
        using var wait = new CancellationTokenSource();
        try {
            if (Session is { } old) await Stop(old, PositionMs, Counted());
            var caps = await Caps.Now();
            if (closed || own != opening) return;
            var r = request = ask with { Caps = caps with { Video = caps.Video.Where(v => !refused.Contains(v)).ToLossy(), Audio = caps.Audio.Where(v => !refused.Contains(v)).ToLossy() } };
            // Скачанное играет без сервера, если не просят чего-то другого
            if (Together == null && r is { VersionId: null, ReleaseId: null, AudioTrackId: null, Quality: null } && r.Subtitle == SubtitleChoice.ByPreference && app.Downloads.Open(r) is { } here) { await Install(here, at); return; }
            _ = ExplainWait(r, own, wait.Token);
            var s = await Create(r, own);
            if (closed || own != opening) { await Stop(s, s.PositionMs, null); return; }
            FindingPeers = false;
            await Install(s, at);
        } catch (OperationCanceledException) { } catch (ApiError.Unauthorized e) { app.Handle(e); } catch (Exception e) {
            if (e is not ApiError) DalyCinema.App.Log(e);
            if (own == opening && !closed) Phase = new Stage.Failed(e is ApiError ? e.Words() : L("Не удалось открыть видео"));
        } finally {
            wait.Cancel();
            if (own == opening) FindingPeers = false;
        }
    }
    /// <summary>Медленной раздаче даём несколько минут: каждый следующий запрос продолжает с того, что уже пришло</summary>
    private async Task<PlaybackSession> Create(PlaybackRequest r, int own) {
        for (var i = 1; i < 6; i++) try { return await api.Send<PlaybackSession>("POST", "/api/playback", r.Json, Api.Patient); } catch (ApiError e) when (e.IsTorrentSlow && !closed && own == opening) { }
        return await api.Send<PlaybackSession>("POST", "/api/playback", r.Json, Api.Patient);
    }
    /// <summary>Из медиатеки видео открывается сразу. Задержались — узнаём, не из раздачи ли файл</summary>
    private async Task ExplainWait(PlaybackRequest r, int own, CancellationToken ct) {
        try {
            await Task.Delay(1500, ct);
            if (app.Me?.Has(f => f.Downloads) == false) return;
            var v = await api.Get<VersionsResponse>($"/api/titles/{r.TitleId}/versions", [("episode", r.EpisodeId)], ct: ct);
            var id = r.VersionId ?? v.Selection.VersionId;
            if (own == opening && !ct.IsCancellationRequested) FindingPeers = (v.Versions.FirstOrDefault(x => x.Id == id) ?? v.Versions.FirstOrDefault())?.Streaming == true;
        } catch (Exception e) when (e is ApiError or OperationCanceledException) { }
    }

    private async Task Install(PlaybackSession s, int? at) {
        if (engine == null) return;
        Session = s;
        undone.Clear();
        skip = s.Skip;
        health.Fresh(Now);
        if (s.Version is { Width: > 0 and var w, Height: > 0 and var h }) Aspect = (double)w / h;
        // В чужой комнате место — её, а не своё прежнее
        PositionMs = Together is { Leading: false, Room: not null } t ? (int)t.Position : at is { } a ? Math.Min(a, Math.Max(0, s.DurationMs - 5000)) : s.PositionMs;
        BufferedMs = 0;
        AudioId = s.Selection.AudioTrackId ?? s.Version.Audio.FirstOrDefault()?.Id;
        SubtitleId = s.Selection.SubtitleTrackId ?? s.BurnedSubtitleId;
        if (s.AudioKept == true) MainAudio = AudioId;
        LoadCues();
        // В комнате запускает она: когда готовы все
        (Asked, AskedAt, lastReport) = (Together == null, Now, Now);
        keys?.Update();
        await Load(s);
    }
    /// <summary>Отдаёт видео проигрывателю с нынешнего места — и в первый раз, и после обрыва связи</summary>
    private async Task Load(PlaybackSession s) {
        if (engine is not { } e) return;
        if ((s.IsLocal ? new Uri(s.Url) : api.Resolve(s.Url)) is not { } url) { Phase = new Stage.Failed(L("Сервер прислал неверный адрес")); return; }
        var own = opening;
        seekMs = null;
        pendingMs = PositionMs > 1000 ? PositionMs : null;
        if (!await e.Open(s, url, api) || closed || own != opening) return;
        // Просьба до открытия бывает и потеряна: проверим, когда откроется
        if (pendingMs is { } ms) e.Seek(ms);
        if (Asked) e.Run();
        Changed();
    }

    private void Arrived() {
        if (closed || engine is not { } e || Session is not { } s) return;
        if (e.Size is { width: > 0, height: > 0 } size) (Aspect, Natural) = (size.width / size.height, size);
        e.Rate = Rate;
        e.Voice(AudioId ?? "", s.Version.Audio);
        AskedAt = Now;
        Phase = new Stage.Ready();
        if (pendingMs is { } ms && Math.Abs(e.Ms - ms) > 5000) Place(ms, true);
        pendingMs = null;
        if (Asked) e.Run();
        Changed();
    }

    /// <summary>Сеть моргнула — продолжаем сами; сеанс на сервере кончился — открываем новый с того же места; Windows не справилась — просим попроще</summary>
    private void Broken(Fault fault, string what) {
        lastError = what;
        if (closed) return;
        if (Session is { IsLocal: false } s) switch (fault) {
            case Fault.Network when tries < 6:
                // Просьба играть в силе, просто ждём: пауза здесь остановила бы и остальных в комнате
                Phase = new Stage.Loading();
                Changed();
                var own = opening;
                app.Go(async () => { await Task.Delay((int)Reconnect.DelayMs(tries++)); if (!closed && own == opening) await Load(s); });
                return;
            case Fault.Gone when !reopened: reopened = true; app.Go(() => Open(Same(s), PositionMs)); return;
            // Что сервер не трогал, то и не подошло
            case Fault.Decoder when s.Decision?.Video != "transcode" && refused.Add(s.Version.Codec): app.Go(() => Open(Same(s), PositionMs)); return;
            case Fault.Decoder when s.Decision?.Audio != "transcode" && Audio is { } a && refused.Add(a.Codec): app.Go(() => Open(Same(s), PositionMs)); return;
        }
        engine?.Halt();
        IsPlaying = IsBuffering = false;
        Phase = new Stage.Failed(L("Не удалось открыть видео"));
    }

    private void Changed() {
        if (closed) return;
        var was = IsPlaying;
        IsPlaying = !Halted;
        IsBuffering = IsPlaying && !Running;
        health.State(Running, IsBuffering && Ready && !Seeking, Now);
        if (Running) steadySince = steadySince == 0 ? Now : steadySince; else steadySince = 0;
        if (was != IsPlaying && Ready) Report(IsPlaying ? "playing" : "paused");
        keys?.Update();
    }

    // Время

    private void Tick() {
        if (closed || engine is not { } e) return;
        Doze();
        // О конце перемотки система может и не сказать
        if (seekMs != null && Now - seekAt > 8000) Landed(true);
        // Связь пропала надолго: сама система потока уже не поднимет
        drySince = Ready && e.Dry && !Running && !Halted ? drySince ?? Now : null;
        if (drySince is { } dry && Now - dry > 12_000) { drySince = null; Broken(Fault.Network, "stalled"); return; }
        if (!Ready || Session is not { } s || Seeking) return;
        // Идёт ровно — прежние неудачи забыты
        if (steadySince > 0 && Now - steadySince > 30_000) (tries, reopened) = (0, false);
        var ms = (int)e.Ms;
        Show(ms);
        // Экран перерисовывается четыре раза в секунду, субтитры — точнее
        if (Math.Abs(ms - PositionMs) < 240) return;
        PositionMs = ms;
        LoadCuePart();
        var loaded = (int)Math.Min(e.Loaded, s.DurationMs);
        if (Math.Abs(loaded - BufferedMs) >= 1000 || loaded == s.DurationMs) BufferedMs = loaded;
        UpdateOffer(s);
        keys?.Update(false);
        if (IsPlaying && Now - lastReport >= 10_000) Report("playing");
    }

    /// <summary>Настройки поменяли здесь или на другом устройстве. Звук, качество и скорость посреди серии не переключаем</summary>
    public void Heard(UserSettings was, UserSettings now) {
        if (was.Skip == now.Skip) return;
        skip = skip.Follow(was.Skip, now.Skip);
        if (Ready && !Seeking && Session is { } s) UpdateOffer(s);
    }
    private SkipSettings skip = new();

    private void UpdateOffer(PlaybackSession s) {
        var o = Playback.OfferAt(PositionMs, s.Markers, skip, s.DurationMs, s.Next?.Available == true);
        if (o is Playback.Offer.AutoSkip { Marker: var m }) {
            // В комнате сами не прыгаем: перемотка там общая
            if (undone.Contains(m.Id) || Together != null) o = new Playback.Offer.Skip(m); else {
                undone.Add(m.Id);
                Seek(m.EndMs);
                Show(new Tip(L("%@: пропустили", Format.Marker(m.Type)), L("Вернуть"), () => Seek(m.StartMs)));
                o = null;
            }
        }
        if (o is Playback.Offer.Next) {
            if (CreditsDismissed) o = null; else {
                var from = nextShownAt ??= PositionMs;
                var auto = app.Settings?.AutoplayNext != false && Sleep != SleepEnd;
                var left = Playback.CountdownMs - (PositionMs - from);
                NextLeftMs = auto ? Math.Max(0, left) : null;
                if (auto && left <= 0) PlayNext();
            }
        } else (nextShownAt, NextLeftMs) = (null, null);
        Offer = o;
        OfferFresh = o is Playback.Offer.Skip { Marker: var k } && PositionMs - k.StartMs < Playback.FreshMs;
    }

    // Управление

    public void Toggle() { if (Halted) Play(); else Pause(); }
    public void Play() {
        if (Together is { Room: not null } t) { t.Play(); return; }
        if (AtEnd) Place(0);
        Run();
    }
    public void Pause() { if (Together is { Room: not null } t) t.Pause(); else Halt(); }
    public void Seek(double ms) {
        ms = Math.Clamp(ms, 0, Math.Max(0, DurationMs - 500));
        if (Together is { Room: not null } t) t.Seek(ms); else Place((int)ms);
    }
    public void Jump(int seconds) => Seek(PositionMs + seconds * 1000.0);

    /// <summary>Перематывает только здесь. `quiet` — поправка места, а не решение человека: серверу о ней знать незачем</summary>
    public void Place(int ms, bool quiet = false) {
        if (engine is not { } e || Session is not { } s) return;
        ms = Math.Clamp(ms, 0, Math.Max(0, s.DurationMs - 500));
        PositionMs = ms;
        health.Seek(Now);
        Cues = Active(ms);
        LoadCuePart();
        nextShownAt = null;
        if (Playback.TailStart(s.Markers, s.DurationMs) is { } tail && ms < tail) CreditsDismissed = false;
        AskedAt = Now;
        // Ещё открывается: встанет на это место само
        if (!Ready) { pendingMs = ms; return; }
        (seekMs, seekAt) = (ms, Now);
        e.Seek(ms);
        UpdateOffer(s);
        if (!quiet) Report(IsPlaying ? "playing" : "paused");
        keys?.Update();
    }
    private void Landed() => Landed(false);
    private void Landed(bool sure) {
        // Перемотали ещё раз, пока шла прежняя, — ждём последнюю
        if (engine is not { } e || seekMs is not { } ms || !sure && Math.Abs(e.Ms - ms) > 3000) return;
        (seekMs, AskedAt) = (null, Now);
        Show((int)e.Ms);
        Changed();
    }

    /// <summary>В комнате скорость одна на всех: в аккаунт она не идёт</summary>
    public void SetRate(double r) {
        if (Together is { } t) { t.SetRate(r); return; }
        Pace(r);
        if (app.Settings?.Player?.RememberSpeed == true) app.Go(() => app.UpdateSettings(Wire.Body(("player", Wire.Body(("speed", r))))));
    }
    public void Pace(double r) { Rate = r; if (engine != null) engine.Rate = r; keys?.Update(); }
    /// <summary>Догоняющая скорость: на выбор человека не влияет. Мелкие поправки не стоят запинки от самой смены скорости</summary>
    public void Chase(double k) {
        if (engine is not { } e || Halted) return;
        var r = Rate * k;
        if (e.Rate != r && (k == 1 || Math.Abs(e.Rate - r) > 0.011)) e.Rate = r;
    }

    public double ExactMs => engine?.Ms ?? 0;
    public bool Seeking => seekMs != null;
    public bool Running => engine?.State == MediaPlaybackState.Playing;
    /// <summary>Остановлен. Пока грузится, верим тому, о чём сами просили</summary>
    public bool Halted => engine == null || engine.State switch { MediaPlaybackState.Playing => false, MediaPlaybackState.Paused or MediaPlaybackState.None => Ready || !Asked, _ => !Asked };
    public bool AtEnd => DurationMs > 0 && ExactMs >= DurationMs - 500;
    /// <summary>Есть с чем идти дальше: по этому комната решает, ждать ли нас</summary>
    public bool CanRun => !Seeking && engine?.State is MediaPlaybackState.Playing or MediaPlaybackState.Paused;
    public void Run() { (Asked, AskedAt) = (true, Now); engine?.Run(); }
    public void Halt() { if (!Asked && Halted) return; (Asked, AskedAt) = (false, Now); engine?.Halt(); }
    /// <summary>Соглашаемся с тем, что плеером уже распорядились мимо нас</summary>
    public void Agree() => Asked = !Halted;

    public void Skip() {
        if (Offer is not Playback.Offer.Skip { Marker: var m } || Session is not { } s) return;
        undone.Add(m.Id);
        Seek(m.EndMs);
        if (m.Type == MarkerType.Preview) return;
        var n = manualSkips[m.Type] = manualSkips.GetValueOrDefault(m.Type) + 1;
        // Третий пропуск подряд — предлагаем делать это самим, но не меняем настройку без согласия
        if (n != 3 || Playback.Mode(m.Type, skip) != SkipMode.Ask) return;
        Show(new Tip(L("Пропускать «%@» автоматически в «%@»?", Format.Marker(m.Type).ToLower(Lang.Culture), Title), L("Пропускать"), () => Go(async () => {
            await api.Call("PUT", $"/api/titles/{s.Title.Id}/prefs", Wire.Body(("skip", Wire.Body((m.Type.Raw(), "auto")))));
            Tell(L("Готово: изменить можно в настройках"));
        })), 9);
    }

    public void PlayNext() { if (Session?.Next is { Available: true } n) Play(n); }
    public void Play(Episode e) {
        if (Session is not { } s || e.Id == s.Episode?.Id || Phase is Stage.Loading) return;
        if (Together is { Room: not null } t) { t.Episode(e.Id); return; }
        app.Go(() => Open(new(s.Title.Id, e.Id, Quality: request.Quality)));
    }
    private void Finished() {
        if (closed || !Ready) return;
        PositionMs = DurationMs;
        Report("ended");
        if (Session?.Next?.Available == true && app.Settings?.AutoplayNext != false && !CreditsDismissed && Sleep != SleepEnd) PlayNext(); else app.Go(app.ClosePlayer);
    }

    // Таймер сна

    public const int SleepEnd = -1;
    public static readonly IReadOnlyList<int> Sleeps = [0, 15, 30, 45, 60, 90, SleepEnd];
    /// <summary>Через сколько минут остановиться; 0 — не останавливаться, `SleepEnd` — после этой серии</summary>
    public int Sleep { get => Read(field); private set => Write(ref field, value); }
    public int? SleepLeftMs { get => Read(field); private set => Write(ref field, value); }
    private double sleepUntil, quieter = 1;
    public static string SleepName(int minutes) => minutes switch { 0 => L("Выключен"), SleepEnd => L("До конца серии"), _ => L("%@\u00A0мин", minutes) };
    public void SetSleep(int minutes) {
        (Sleep, SleepLeftMs, sleepUntil, quieter) = (minutes, minutes > 0 ? minutes * 60_000 : null, Now + minutes * 60_000.0, 1);
        Loudness();
    }
    private void Doze() {
        if (Sleep <= 0) return;
        var left = (int)(sleepUntil - Now);
        if (left <= 0) {
            Pause();
            SetSleep(0);
            Show(new Tip(L("Таймер сна остановил просмотр")), 60);
            return;
        }
        // Экран перерисовывается раз в секунду, а звук в конце уходит плавно
        if (left / 1000 != (SleepLeftMs ?? 0) / 1000) SleepLeftMs = left;
        if (left < 8000) { quieter = left / 8000.0; Loudness(); }
    }
    private void Loudness() { if (engine != null) engine.Volume = Volume * quieter; }

    // Вместе

    /// <summary>Своя скорость до комнаты: вышли — вернулись к ней</summary>
    private double? ownRate;
    /// <summary>Открывает комнату на том, что идёт сейчас</summary>
    public async Task StartRoom() {
        if (Together != null || Session is not { } s) return;
        try {
            var r = await api.Send<Room>("POST", "/api/rooms", Wire.Filled(("titleId", s.Title.Id), ("episodeId", s.Episode?.Id)));
            if (closed || Together != null) { await api.Call("DELETE", $"/api/rooms/{r.Id}"); return; }
            ownRate = Rate;
            // Просмотр общий: таймер одного остановил бы всех
            SetSleep(0);
            await (Together = new Together(this, r.Id, true)).Join();
        } catch (ApiError e) { if (e.IsNotFound) Tell(L("Сервер старше приложения и этого ещё не умеет")); else Problem(e); }
    }
    /// <summary>Дальше смотрим сами, с того же места</summary>
    public void LeaveRoom() {
        Together?.Leave();
        Together = null;
        Pace(ownRate ?? 1);
        ownRate = null;
    }
    public async Task CloseRoom() {
        if (Together is not { } t) return;
        try { await api.Call("DELETE", $"/api/rooms/{t.Id}"); RoomClosed(); } catch (ApiError e) { if (e.IsNotFound) RoomClosed(); else Problem(e); }
    }
    public void RoomClosed() {
        if (Together == null) return;
        LeaveRoom();
        Tell(L("Комната закрыта"));
    }
    /// <summary>Серию сменил кто-то в комнате, возможно и мы сами</summary>
    public void Follow(Episode e) { if (Session is { } s && s.Episode?.Id != e.Id) app.Go(() => Open(new(s.Title.Id, e.Id, Quality: request.Quality))); }

    // Сообщения поверх видео

    public void Tell(string text) => Show(new Tip(text));
    private async void Show(Tip tip, double seconds = 5) {
        Notice = tip;
        await Task.Delay(TimeSpan.FromSeconds(seconds));
        if (Notice == tip) Notice = null;
    }
    public void Act(Tip tip) { Notice = null; tip.Run?.Invoke(); }
    /// <summary>Плеер закрывает весь экран, поэтому об ошибке говорит сам</summary>
    private void Problem(Exception e) { if (e is ApiError.Unauthorized) app.Handle(e); else if (e is not OperationCanceledException) Tell(e.Words()); }
    private async void Go(Func<Task> work) { try { await work(); } catch (Exception e) { if (e is not (ApiError or OperationCanceledException)) DalyCinema.App.Log(e); if (!closed) Problem(e); } }

    // Отчёты

    private void Report(string state) => _ = Send(state);
    private async Task Send(string state) {
        if (Session is not { } s) return;
        lastReport = Now;
        if (s.IsLocal) { app.Downloads.Watched(s, PositionMs, state); return; }
        var body = Wire.Body(("positionMs", PositionMs), ("state", state), ("audioTrackId", AudioId), ("subtitleTrackId", SubtitleId), ("health", Counted()));
        if (introduced != s.Id) {
            introduced = s.Id;
            body["about"] = Wire.Body(("engine", "MediaPlayer"), ("ua", $"DalyCinema {Built.Version}, Windows {Environment.OSVersion.Version}, {System.Runtime.InteropServices.RuntimeInformation.ProcessArchitecture}"), ("cores", Environment.ProcessorCount));
        }
        try {
            // Пустой ответ — обычный: сказать серверу нечего
            var data = await api.Raw("POST", $"/api/playback/{s.Id}/progress", body: body);
            if (data.Length > 0 && !closed && Wire.ReadOrNull<FoundSubtitles>(data)?.Subtitles is { Count: > 0 } found) Joined(s.Id, found);
        } catch (Exception e) when (e is ApiError or JsonException or OperationCanceledException) { }
    }
    private System.Text.Json.Nodes.JsonObject Counted() => health.Take(Now, new(NetBps: engine?.NetBps, Error: lastError), BufferedMs - PositionMs, Rate, Together?.Room == null ? null : Together.Drift, !DalyCinema.App.Now.Window.Front);
    private async Task Stop(PlaybackSession s, int ms, System.Text.Json.Nodes.JsonObject? health) {
        if (s.IsLocal) { app.Downloads.Watched(s, ms, "stopped"); return; }
        try { await api.Call("POST", $"/api/playback/{s.Id}/stop", Wire.Filled(("positionMs", ms), ("health", health))); } catch (Exception e) when (e is ApiError or OperationCanceledException) { }
    }

    /// <summary>Дальше только титры, и следующей серии нет: досмотрели. Страница тайтла спросит, понравилось ли</summary>
    public bool Over => Session is { DurationMs: > 0, Next: not { Available: true } } s && PositionMs >= (Playback.TailStart(s.Markers, s.DurationMs) ?? s.DurationMs);

    /// <summary>Что бы ни пошло не так, звука после этого нет, а источник отпущен</summary>
    public async Task Close() {
        if (closed) return;
        var (s, ms, last) = (Session, PositionMs, Counted());
        closed = true;
        opening++;
        static void Surely(Action? work) { try { work?.Invoke(); } catch (Exception e) { DalyCinema.App.Log(e); } }
        Surely(() => engine?.Halt());
        Surely(() => clock?.Stop());
        Surely(() => Together?.Leave());
        Surely(ForgetCues);
        Surely(() => keys?.Dispose());
        Surely(Closing);
        Media = null;
        Surely(() => engine?.Dispose());
        engine = null;
        app.Prefs.Number("volume", Volume > 0 ? Volume : before, false);
        if (s != null) await Stop(s, ms, last);
    }
}
