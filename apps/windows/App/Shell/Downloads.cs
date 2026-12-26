using System.Net.NetworkInformation;
using System.Text.Json;
using Files = DalyCinema.Core.OfflineFiles;

namespace DalyCinema;

/// <summary>
/// Скачанное на компьютер: очередь, файлы, место остановки. Договор с сервером и решения — `Offline` и `OfflineFiles` из Core, байты качает `Fetch`.
/// Всё состояние — в потоке окна, на диск ходим из фоновых. Плееру: `Open`, `Read`, `Watched`, `Saved`, `File`, `Track`, `Caps`
/// </summary>
sealed class Downloads(AppModel app) : Model {
    public IReadOnlyList<SavedVideo> Items { get => Read(field); private set { Write(ref field, value); Any = value.Any(d => d.State == SavedState.Done); Listed = value.Count > 0; } } = [];
    /// <summary>Чьи загрузки лежат на компьютере: работает и без сети</summary>
    public Me? Owner { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Есть что посмотреть без сервера</summary>
    public bool Any { get => Read(field); private set => Write(ref field, value); }
    /// <summary>В списке что-то есть, пусть ещё и качается</summary>
    public bool Listed { get => Read(field); private set => Write(ref field, value); }
    public long? FreeBytes { get => Read(field); private set => Write(ref field, value); }
    private bool Up { get => Read(field); set => Write(ref field, value); } = true;
    /// <summary>Сеть есть, а сервер молчит</summary>
    private bool Silent { get => Read(field); set => Write(ref field, value); }
    /// <summary>Вход отозвали: ждём, пока сервер снова назовёт человека</summary>
    private bool Stopped { get => Read(field); set => Write(ref field, value); }
    public bool DropWatched { get => Read(field); set { Write(ref field, value); app.Prefs[Seen] = value ? "1" : null; Sweep(); } } = app.Prefs.Flag(Seen);
    /// <summary>Что играет этот компьютер: сервер готовит копию под него. Плеер ставит своё; без него — то, что умеет любой</summary>
    public Func<Task<ClientCaps>> Caps { get; set; } = () => Task.FromResult(new ClientCaps(AppModel.Platform, new[] { "h264" }.ToLossy(), new[] { "aac" }.ToLossy(), new[] { "mp4" }.ToLossy(), MaxChannels: 2));

    private const string User = "offlineUser", Seen = "offlineDropWatched";
    private static readonly string home = Path.Combine(Places.Home, "offline");
    private string? root, server;
    private bool prepared;

    private sealed class Job { public readonly CancellationTokenSource Stop = new(); public Task Done = Task.CompletedTask; }
    private readonly Dictionary<string, Job> jobs = [];
    /// <summary>Прежняя загрузка того же видео ещё дописывает или убирает за собой</summary>
    private readonly Dictionary<string, Task> leaving = [];
    private readonly Dictionary<string, int> tries = [];
    private CancellationTokenSource? again;

    /// <summary>Просмотр, который идёт сейчас: запись в истории и когда о нём слышали</summary>
    private sealed class Viewing(string id) { public string Id => id; public string Log { get; } = Guid.NewGuid().ToString(); public DateTimeOffset? Heard; }
    private Viewing? viewing;
    private Task syncing = Task.CompletedTask;
    private DateTimeOffset synced;

    private Api? Server => app.Api is { Token: not null } a ? a : null;
    private bool Online => Up && !Stopped && Server != null;

    public long UsedBytes => Items.Sum(d => d.State == SavedState.Done ? d.Total : d.Bytes);
    public SavedVideo? Item(string titleId, string? episodeId) => Find(SavedVideo.IdOf(titleId, episodeId));
    public SavedVideo? Find(string id) => Items.FirstOrDefault(d => d.Id == id);
    /// <summary>Чего ждёт очередь; null — ничего</summary>
    public string? Held => !Online || Silent ? L("Ждёт связи") : null;

    // Жизнь

    /// <summary>До ответа сервера: скачанное должно открыться и без него. Дважды не вредит</summary>
    public void Prepare() {
        if (prepared) return;
        prepared = true;
        if (app.Prefs[User] is { } user) Load(user);
        Up = NetworkInterface.GetIsNetworkAvailable();
        void Look() { var up = NetworkInterface.GetIsNetworkAvailable(); App.Later(() => Changed(up)); }
        NetworkChange.NetworkAvailabilityChanged += (_, _) => Look();
        NetworkChange.NetworkAddressChanged += (_, _) => Look();
        _ = new Core.Owner(null, () => Effect(() => App.Now.Window.Front, Scene, first: false));
    }
    /// <summary>Сервер ответил и назвал человека</summary>
    public void Connected(Me me) {
        Prepare();
        if (Server is not { } api) return;
        var host = api.Base.ToString();
        if (Owner?.Id != me.Id || server != host) Load(me.Id);
        (server, Stopped, Silent) = (host, false, false);
        Keep(me);
        // Чужое с этого компьютера: прежний человек уже вышел. Недокачанное и забытое — тоже
        var known = Items.Select(d => Path.Combine(root!, Files.Safe(d.Id))).Append(root).ToHashSet();
        List<string> stale = [];
        try { stale = [.. Directory.GetDirectories(home).Concat(Directory.GetDirectories(root!)).Where(d => !known.Contains(d))]; } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { App.Log(e); }
        var before = leaving.Values.ToList();
        if (stale.Count > 0) app.Go(async () => { await Task.WhenAll(before); await Drop(stale); });
        Sync(true);
        foreach (var d in Items) if (d is { State: SavedState.Done, CopyId: not null }) app.Go(() => Finish(d.Id));
        Pump();
    }
    public void Keep(Me me) { if (root == null) return; Owner = me; Save(); }

    private void Load(string user) {
        foreach (var id in jobs.Keys.ToList()) Hold(id, SavedState.Waiting);
        var dir = Path.Combine(home, Files.Safe(user));
        try { Directory.CreateDirectory(dir); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { App.Log(e); }
        app.Prefs[User] = user;
        SavedIndex? index = null;
        try { index = Wire.ReadOrNull<SavedIndex>(System.IO.File.ReadAllBytes(Path.Combine(dir, Files.Index))); } catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException) { }
        // Тот же человек, но другой сервер — другая медиатека
        if (index?.Server != app.Api?.Base.ToString()) index = null;
        (root, server, Owner) = (dir, app.Api?.Base.ToString(), index?.Owner);
        Items = Files.Restore(index?.Items ?? [], (d, name) => new FileInfo(Path.Combine(dir, Files.Safe(d.Id), name)) is { Exists: true } f ? f.Length : null);
        Measure();
    }
    private SavedIndex? fresh;
    private void Save() {
        if (root is not { } dir || Owner is not { } me || server is not { } host) return;
        var index = fresh = new(me, host, Items.ToLossy());
        // Пока стояли в очереди, список сменился: запишет следующий
        OnDisk(() => { if (ReferenceEquals(Volatile.Read(ref fresh), index)) Write(Path.Combine(dir, Files.Index), Wire.Write(index)); });
    }
    /// <summary>Появляется целиком или никак</summary>
    private static void Write(string to, byte[] data) { System.IO.File.WriteAllBytes(to + ".new", data); System.IO.File.Move(to + ".new", to, true); }
    private void Measure() { try { FreeBytes = new DriveInfo(Path.GetPathRoot(Path.GetFullPath(home))!).AvailableFreeSpace; } catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException) { FreeBytes = null; } }

    private Task disk = Task.CompletedTask;
    /// <summary>Запись и удаление — по одному и по порядку. Работа, которая ждёт загрузку, сюда не годится: загрузка сама ждёт этой очереди</summary>
    private Task OnDisk(Action work) {
        return disk = After(disk);
        async Task After(Task before) { await before; try { await Task.Run(work); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { App.Log(e); } }
    }

    /// <summary>Открытый файл Windows не отдаёт: такая папка уйдёт при следующем подключении</summary>
    private Task Drop(params IEnumerable<string> folders) => OnDisk(() => { foreach (var f in folders) try { if (Directory.Exists(f)) Directory.Delete(f, true); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { App.Log(e); } });

    /// <summary>Вход отозвали: качать нечем, а скачанное дождётся того же человека</summary>
    public void Halt() { Stopped = true; Rest(); Save(); }
    private void Rest() { foreach (var d in Items) if (d.Active) Hold(d.Id, SavedState.Waiting); }
    /// <summary>Выход: на компьютере ничего не остаётся</summary>
    public void Wipe() {
        Halt();
        var (old, all) = (root, leaving.Values.ToList());
        app.Prefs[User] = null;
        (Items, Owner, root, server, viewing) = ([], null, null, null, null);
        app.Go(async () => { await Task.WhenAll(all); if (old != null && old != root) await Drop(old); });
    }
    /// <summary>Приложение закрывается: очередь продолжится с того же места</summary>
    public async Task Quit() { Halt(); await Task.WhenAll(leaving.Values.ToList()); await disk; }

    private void Changed(bool up) {
        var back = up && !Up;
        Up = up;
        if (up) Silent = false;
        if (back) { app.Go(Again); Sync(true); }
        if (!Online) Rest();
        Pump();
    }
    /// <summary>Окно снова перед человеком или спрятано</summary>
    private void Scene(bool on) {
        if (!on) return;
        Silent = false;
        if (app.Now is AppModel.Phase.Offline) app.Go(Again); else Sync(true);
        Pump();
    }
    /// <summary>Пробует вернуться к серверу и остаться на том же месте. Во время просмотра не дёргаем: экран построился бы заново</summary>
    public async Task Again() {
        if (app.Now is not AppModel.Phase.Offline || app.Player != null || returning) return;
        returning = true;
        var here = Any;
        try { await app.Launch(); } finally { returning = false; }
        if (here && app.Me != null) app.Jump ??= new Route.Downloads();
    }
    private bool returning;

    // Очередь

    /// <summary>null вместо серии — фильм</summary>
    public void Add(TitleCard card, IEnumerable<Episode?> episodes, Quality quality, string? audio) {
        Items = [.. Items, .. episodes.Where(e => Item(card.Id, e?.Id) == null).Select(e => new SavedVideo(card, quality, e, audio))];
        Save();
        Pump();
    }
    public void Resume(string id) { tries.Remove(id); Silent = false; Set(id, d => d with { State = SavedState.Waiting, Error = null }); Pump(); }
    public void Pause(string id) { Hold(id, SavedState.Paused); Pump(); }
    /// <summary>Останавливает, сохраняя скачанное</summary>
    private void Hold(string id, SavedState state) {
        // Скачанное, у которого дозабираются субтитры, остаётся скачанным
        Set(id, d => d.State == SavedState.Done ? d : d with { State = state });
        if (jobs.Remove(id, out var job)) { leaving[id] = job.Done; job.Stop.Cancel(); }
    }
    public void Remove(IEnumerable<string> which) {
        var ids = which.ToHashSet();
        foreach (var id in ids) {
            tries.Remove(id);
            if (Find(id)?.CopyId is { } copy) Release(copy);
            jobs.Remove(id, out var job);
            job?.Stop.Cancel();
            leaving[id] = Gone(job?.Done ?? leaving.GetValueOrDefault(id) ?? Task.CompletedTask, root == null ? null : Path.Combine(root, Files.Safe(id)));
        }
        Items = [.. Items.Where(d => !ids.Contains(d.Id))];
        Save();
        Pump();
        async Task Gone(Task before, string? dir) { await before; if (dir != null) await Drop(dir); Measure(); }
    }
    /// <summary>Серверу копия больше не нужна; не дозвонились — он уберёт её сам</summary>
    private void Release(string copy) { if (Server is { } api) app.Go(async () => { try { await api.Call("DELETE", $"/api/offline/{copy}"); } catch (ApiError) { } }); }
    private void Set(string id, Func<SavedVideo, SavedVideo> change) { Items = [.. Items.Select(d => d.Id == id ? change(d) : d)]; Save(); }

    private void Pump() {
        if (!Online || root == null) return;
        foreach (var id in Offline.Next(Items)) {
            Set(id, d => d with { State = SavedState.Preparing, Error = null });
            leaving.Remove(id, out var before);
            var job = jobs[id] = new Job();
            job.Done = Run(id, job, before ?? Task.CompletedTask);
        }
    }
    private async Task Run(string id, Job job, Task before) {
        // Остальная очередь расставляется раньше, чем начнётся эта загрузка
        await Task.Yield();
        await before;
        var stop = job.Stop.Token;
        try { if (!stop.IsCancellationRequested) await Work(id, stop); } catch (OperationCanceledException) { } catch (Exception e) { App.Log(e); if (!stop.IsCancellationRequested) Fail(id, e.Words()); }
        // Отменённую уже сменила или убрала другая
        if (jobs.GetValueOrDefault(id) == job) jobs.Remove(id);
        Pump();
    }
    private async void Later(int ms = 20_000) {
        if (again != null && ms >= 20_000) return;
        again?.Cancel();
        var mine = again = new();
        try { await Task.Delay(ms, mine.Token); } catch (OperationCanceledException) { return; }
        again = null;
        Pump();
    }
    private void Fail(string id, string why) => Set(id, d => d with { State = SavedState.Failed, Error = why });

    /// <summary>Одно видео от просьбы к серверу до файла на месте</summary>
    private async Task Work(string id, CancellationToken stop) {
        if (Server is not { } api) { Set(id, d => d with { State = SavedState.Waiting }); return; }
        string? part = null;
        long had = 0;
        using var both = CancellationTokenSource.CreateLinkedTokenSource(stop);
        var extra = Task.FromResult(false);
        try {
            if (await Order(api, id, stop) is not { } copy) return;
            Silent = false;
            extra = Gather(api, id, both.Token);
            await Ready(api, id, copy, stop);
            part = Path.Combine(Folder(id) ?? throw new OperationCanceledException(), Files.Part);
            had = Length(part);
            await Take(api, id, part, stop);
            await extra;
            await Finish(id);
        } catch (Exception e) when (stop.IsCancellationRequested) { throw new OperationCanceledException(e.Message, e); } catch (ApiError.Unauthorized e) {
            Set(id, d => d with { State = SavedState.Waiting });
            Halt();
            app.Handle(e);
        } catch (DiskError e) { Fail(id, e.Full ? Lacks(id) : L("Не\u00A0удалось сохранить файл")); } catch (ApiError.Offline e) {
            var got = part == null ? 0 : Length(part);
            if (part == null) Silent = true;
            // Обрыв посреди файла: пока он растёт, пробуем сколько угодно
            else if (got > had) tries.Remove(id); else tries[id] = tries.GetValueOrDefault(id) + 1;
            if (tries.GetValueOrDefault(id) > 5) { tries.Remove(id); Fail(id, e.Message); return; }
            Set(id, d => d with { State = SavedState.Waiting, Bytes = got > 0 ? got : d.Bytes });
            Later(got > had ? 1000 : 20_000);
        } catch (ApiError.Server e) {
            var n = tries.GetValueOrDefault(id);
            if (e.Code == "offline_many") { Set(id, d => d with { State = SavedState.Waiting }); Later(); }
            // Копии уже нет: просим новую
            else if (e.Status == 404 && part != null && n < 3) { tries[id] = n + 1; Set(id, d => d with { State = SavedState.Waiting, CopyId = null }); Later(1000); }
            else if (e.Status == 403) Fail(id, L("Скачивать на\u00A0устройство вам не\u00A0открыто"));
            else Fail(id, part != null && e.Code != "offline_failed" ? L("Сервер не\u00A0отдал файл (%@)", e.Status) : e.Message.Sentence());
        } catch (ApiError e) { Fail(id, e.Message); } finally {
            both.Cancel();
            try { await extra; } catch (Exception) { /* о главном уже сказано */ }
        }
    }
    /// <summary>Просит у сервера копию. Та же просьба второй раз даёт ту же копию</summary>
    private async Task<OfflineCopy?> Order(Api api, string id, CancellationToken stop) {
        if (Find(id) is not { } d) return null;
        var c = await api.Send<OfflineCopy>("POST", "/api/offline", Wire.Node(new OfflineOrder(d.Card.Id, d.Episode?.Id, d.AudioTrackId, d.Quality, await Caps())), Api.Patient, stop);
        if (Find(id) == null) { Release(c.Id); return null; }
        stop.ThrowIfCancellationRequested();
        // Прежней копии уже нет: её начало к новой не подойдёт
        var anew = d.CopyId != null && c.Id != d.CopyId;
        if (anew && Folder(id) is { } dir) await OnDisk(() => { var part = Path.Combine(dir, Files.Part); System.IO.File.Delete(part); FileFetch.ForgetMark(part); });
        stop.ThrowIfCancellationRequested();
        Set(id, x => { var s = c.Session ?? x.Session; return x with { CopyId = c.Id, Total = c.SizeBytes, Prepared = c.Progress, Session = s, Card = s?.Title ?? x.Card, Episode = s?.Episode ?? x.Episode, Bytes = anew ? 0 : x.Bytes }; });
        return c;
    }
    /// <summary>Ждёт, пока сервер соберёт копию</summary>
    private async Task Ready(Api api, string id, OfflineCopy c, CancellationToken stop) {
        while (c.State != CopyState.Ready) {
            if (c.State == CopyState.Failed) throw new ApiError.Server(409, "offline_failed", L("Сервер не\u00A0смог подготовить это видео"));
            if (Find(id)?.Prepared != c.Progress) Set(id, d => d with { Prepared = c.Progress });
            await Task.Delay(App.Now.Window.Front ? 2000 : 8000, stop);
            c = await api.Get<OfflineCopy>($"/api/offline/{c.Id}", ct: stop);
        }
        stop.ThrowIfCancellationRequested();
        Set(id, d => d with { Total = c.SizeBytes, Prepared = 1 });
    }
    private async Task Take(Api api, string id, string part, CancellationToken stop) {
        var url = Find(id)?.Session?.Url ?? throw new ApiError.BadResponse();
        Measure();
        if (Missing(id, part) > 0) throw new DiskError(true, new IOException());
        Set(id, d => d with { State = SavedState.Loading, Bytes = Length(part) });
        while (true) {
            long said = 0;
            // Кольцо перерисовывается на каждые полпроцента, а не на каждый кусок
            try { await api.Fetch(url, part, (n, all) => { if (n - said > Math.Max(all, 1) / 200 || n == all) { said = n; App.Later(() => Moved(id, n)); } }, stop); break; } catch (ApiError.Server e) when (e.Status == 503) {
                // Ещё готовится
                stop.ThrowIfCancellationRequested();
                Set(id, d => d with { State = SavedState.Preparing });
                await Task.Delay(5000, stop);
                Set(id, d => d with { State = SavedState.Loading });
            }
        }
        stop.ThrowIfCancellationRequested();
        var to = Path.Combine(Path.GetDirectoryName(part)!, Files.Video);
        await OnDisk(() => { System.IO.File.Move(part, to, true); FileFetch.ForgetMark(part); });
        stop.ThrowIfCancellationRequested();
        var size = Length(to);
        if (size == 0) throw new DiskError(false, new IOException());
        tries.Remove(id);
        Set(id, d => d with { State = SavedState.Done, Bytes = size, Total = size, Prepared = null });
        Measure();
    }
    private void Moved(string id, long n) { if (Find(id) is { State: SavedState.Loading }) Items = [.. Items.Select(d => d.Id == id ? d with { Bytes = n } : d)]; }
    private static long Length(string file) => new FileInfo(file) is { Exists: true } f ? f.Length : 0;
    /// <summary>Сколько байт не хватает, чтобы скачать и оставить запас; меньше нуля — хватает</summary>
    private long Missing(string id, string part) => (Find(id)?.Total ?? 0) - Length(part) + Offline.SpareBytes - (FreeBytes ?? long.MaxValue / 2);
    private string Lacks(string id) { Measure(); return L("Не\u00A0хватает места: нужно ещё %@", Format.Size(Math.Max(1_000_000, root == null ? 0 : Missing(id, Path.Combine(root, Files.Safe(id), Files.Part))))); }

    // Рядом с видео

    /// <summary>Папка видео, готовая к записи; null — человек вышел</summary>
    private string? Folder(string id) {
        if (root == null) return null;
        try { return Directory.CreateDirectory(Path.Combine(root, Files.Safe(id))).FullName; } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { throw new DiskError(false, e); }
    }
    /// <summary>Видео уже здесь. Субтитры сервер отдаёт, пока копия за нами: отпускаем её, когда забрали всё</summary>
    private async Task Finish(string id) {
        if (Server is not { } api || !await Gather(api, id, default) || Find(id)?.CopyId is not { } copy) return;
        Set(id, d => d with { CopyId = null });
        Release(copy);
    }
    /// <summary>
    /// Субтитры, картинки и кадры для перемотки. false — связь оборвалась, спросим при следующей.
    /// Отказ сервера и недоступная картинка копию не держат: их на сервере у компьютера немного
    /// </summary>
    private async Task<bool> Gather(Api api, string id, CancellationToken stop) {
        if (Find(id) is not { Session: { } s } d || Folder(id) is not { } dir) return false;
        var whole = true;
        async Task One(string name, string url) {
            stop.ThrowIfCancellationRequested();
            var to = Path.Combine(dir, name);
            if (Find(id) == null || System.IO.File.Exists(to)) return;
            try { var data = await api.Data(url, stop); await OnDisk(() => { if (Directory.Exists(dir)) Write(to, data); }); } catch (ApiError.Offline) { whole = false; } catch (ApiError) { }
        }
        foreach (var t in s.Subtitles) if (t.VttUrl is { } u) await One(Files.Track(t), u);
        foreach (var (name, path, width) in new[] { (Files.Poster, d.Card.Poster, 480), (Files.Backdrop, d.Card.Backdrop, 960), (Files.Still, d.Episode?.Still, 480) }) if (api.Image(path, width) is { } u) await One(name, u);
        if (s.Storyboard is { } b) for (var n = 0; n < Files.Boards(b); n++) await One(Files.Board(n), b.Url.Replace("{n}", $"{n}"));
        return whole;
    }
    private string? At(string id, string name) => root != null && Path.Combine(root, Files.Safe(id), name) is var f && System.IO.File.Exists(f) ? f : null;
    private string? Local(string id, string name) => At(id, name) is { } f ? new Uri(f).AbsoluteUri : null;
    /// <summary>Картинка с диска, а пока её нет — с сервера. `hide` — кадр серии выдал бы лишнее: вместо него общий кадр тайтла</summary>
    public string? Picture(SavedVideo d, bool hide = false) => d.Episode == null ? Local(d.Id, Files.Poster) ?? d.Card.Poster
        : (hide ? null : Local(d.Id, Files.Still) ?? d.Episode.Still) ?? Local(d.Id, Files.Backdrop) ?? d.Card.Backdrop;

    // Просмотр

    /// <summary>Скачанное целиком: фильм (`episodeId` — null) или серия. null — играть с сервера</summary>
    public SavedVideo? Saved(string titleId, string? episodeId) => Item(titleId, episodeId) is { State: SavedState.Done } d && File(d) != null ? d : null;
    /// <summary>Путь к видео на диске: MP4 с одной озвучкой</summary>
    public string? File(SavedVideo v) => At(v.Id, Files.Video);
    /// <summary>Путь к субтитрам в WebVTT; null — у этой дорожки файла нет (впечатана в кадр или не скачалась)</summary>
    public string? Track(SavedVideo v, SubtitleTrack s) => At(v.Id, Files.Track(s));

    /// <summary>Сеанс из скачанного: `IsLocal`, адреса — `file:`. null — не скачано, спрашивать сервер. С него же начинается учёт места: дальше зовут `Watched`</summary>
    public PlaybackSession? Open(PlaybackRequest r) {
        if (Saved(r.TitleId, r.EpisodeId) is not { } d || Files.Session(d, Items, name => Local(d.Id, name), app.Me != null && Up) is not { } s) return null;
        viewing = new(d.Id);
        return s;
    }
    /// <summary>Субтитры и листы кадров скачанного: то же, что `api.Data`, но с диска</summary>
    public static Task<byte[]> Read(string url, CancellationToken ct = default) => System.IO.File.ReadAllBytesAsync(new Uri(url).LocalPath, ct);
    /// <summary>Плеер сообщает место: запоминаем здесь, серверу — когда получится. `state` — playing, paused, stopped, ended</summary>
    public void Watched(PlaybackSession s, int ms, string state) {
        if (viewing is not { } v || v.Id != SavedVideo.IdOf(s.Title.Id, s.Episode?.Id)) return;
        var now = DateTimeOffset.UtcNow;
        var spent = v.Heard is { } h ? (int)Math.Clamp((now - h).TotalMilliseconds, 0, 15_000) : 0;
        v.Heard = state == "playing" ? now : null;
        Set(v.Id, d => Offline.Moved(d, ms, state == "ended", spent, v.Log, now));
        Sync(state != "playing");
    }
    /// <summary>Плеер закрыли: место должно уйти раньше, чем обновятся страницы</summary>
    public async Task Closed() {
        if (viewing == null) return;
        viewing = null;
        await syncing;
        Sync(true);
        await syncing;
        Sweep();
    }

    /// <summary>Обмен местами остановки. Свежее побеждает — здесь и там</summary>
    private void Sync(bool force) {
        var now = DateTimeOffset.UtcNow;
        if (!Online || !syncing.IsCompleted || !force && now - synced < TimeSpan.FromSeconds(60) || Server is not { } api) return;
        var sent = Items.Where(d => d.State == SavedState.Done).ToList();
        if (sent.Count == 0) return;
        synced = now;
        syncing = Exchange(api, sent, now);
    }
    private async Task Exchange(Api api, List<SavedVideo> sent, DateTimeOffset now) {
        Lossy<OfflineNow> answer;
        try { answer = await api.Send<Lossy<OfflineNow>>("POST", "/api/offline/sync", Wire.Node(OfflineReport.Of(sent, AppModel.Platform, now)), TimeSpan.FromSeconds(10)); } catch (ApiError) { return; }
        // Пока ждали, могли выйти или войти другим
        if (answer.Count != sent.Count || Stopped || root == null || Server?.Base != api.Base) return;
        var by = sent.Zip(answer).ToDictionary(x => x.First.Id);
        Items = [.. Items.Select(d => by.TryGetValue(d.Id, out var x) && !x.Second.Closed ? d with { Place = Offline.Merged(d.Place, x.First.Place, x.Second, DateTimeOffset.UtcNow) } : d)];
        Save();
        // Пока идёт просмотр, из-под ног файл не убираем
        var gone = sent.Where(d => by[d.Id].Second.Closed && d.Id != viewing?.Id).ToList();
        if (gone.Count > 0) { Remove(gone.Select(d => d.Id)); app.Say(L("«%@» вам больше не\u00A0открыт: скачанное убрано", gone[0].Card.Title)); }
        Sweep();
    }
    private void Sweep() { if (DropWatched && Offline.Stale(Items, viewing?.Id) is { Count: > 0 } old) Remove(old); }
}
