using System.Text.Json.Nodes;

namespace DalyCinema;

/// <summary>Данные страницы тайтла. `seed` — что известно о недоступном тайтле с карточки витрины</summary>
sealed class TitleModel(AppModel app, string id, DiscoverItem? seed = null) : Model {
    public DiscoverItem? Seed => seed;
    /// <summary>Пустой, пока сервер заводит тайтл из витрины</summary>
    public string Id { get => Read(field); private set => Write(ref field, value); } = id;
    public Loader<TitleDetail> Detail { get; } = new();
    public Loader<List<TitleCard>> Similar { get; } = new();
    public LiveMap<int, IReadOnlyList<Episode>?> Episodes { get; } = new();
    public string? EpisodesError { get => Read(field); private set => Write(ref field, value); }
    public int? Season { get => Read(field); set => Write(ref field, value); }
    public bool InList { get => Read(field); private set => Write(ref field, value); }
    public int Liked { get => Read(field); private set => Write(ref field, value); }
    public int? Score { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Кто из друзей смотрел: и строка о них, и средняя оценка</summary>
    public IReadOnlyList<TitleFriend> Friends { get => Read(field); private set => Write(ref field, value); } = [];
    public Soundtrack? Soundtrack { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Версия, выбранная здесь: важна, когда у двух версий одна высота</summary>
    public string? VersionId { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Раздача, которую открыли из списка: играть её, а не ту, что крупнее</summary>
    private string? releaseId;
    /// <summary>Начатая отсюда загрузка: ждём, когда появится что смотреть</summary>
    public string? Download { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Просят показать раздачи; пока тайтл заводится, просьба ждёт</summary>
    public bool WantsReleases { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Серия, ради которой ищут раздачу</summary>
    public int? WantsEpisode { get => Read(field); private set => Write(ref field, value); }
    private int? sought;
    /// <summary>Окна заявки и слежения</summary>
    public bool WantsAsk { get => Read(field); set => Write(ref field, value); }
    public bool WantsFollow { get => Read(field); set => Write(ref field, value); }
    public bool Asking { get => Read(field); private set => Write(ref field, value); }

    public void OpenReleases(int? episode = null) { WantsEpisode = episode; WantsReleases = true; }
    public void CloseReleases() { sought = WantsEpisode; WantsEpisode = null; WantsReleases = false; }

    public TitleDetail? Value => Detail.Value;
    /// <summary>Смотреть нечего. О тайтле витрины это известно до ответа сервера</summary>
    public bool Missing => Value is { } v ? !v.Available : seed != null;
    /// <summary>То, что известно уже сейчас: настоящая страница или карточка</summary>
    public TitleCard? Card => Value?.Card ?? (seed == null ? null : TitleCard.From(seed));

    /// <summary>Просит зритель, и только то, о чём ещё не просил. Кому открыт выбор раздач, ищет сам</summary>
    public bool CanAsk => Value?.CanAsk(app.Me) ?? app.Me?.CanAsk == true;
    /// <summary>Вышло, но на сервере этого сезона ещё нет или он неполный</summary>
    public bool LacksEpisodes => Season is { } s && Value?.LacksEpisodes(Episodes[s]) == true;
    /// <summary>Фильм просят сразу, у сериала спрашивают сезоны</summary>
    public void Ask() {
        if (Asking) return;
        if ((Value?.Card.Kind ?? seed?.Kind) == Kind.Series) { WantsAsk = true; return; }
        Asking = true;
        app.Go(async () => { try { if (await Settle()) await app.Ask(Id, [], ""); } finally { Asking = false; } });
    }
    public Version? Version => Value?.Version(VersionId);
    public AudioTrack? Audio => Value?.Audio(VersionId);
    public SubtitleTrack? Subtitle => Value?.Subtitle(VersionId);

    private async Task<TitleDetail> Fetch(Api api, CancellationToken ct) => (await api.Get<TitleDetail>($"/api/titles/{Id}", ct: ct)).Without(app.Me?.Features);
    /// <summary>Страница целиком. Зовут при открытии и после перемен (`app.Revision`)</summary>
    public async Task Load(CancellationToken ct = default) {
        await Detail.Load(async (api, c) => { if (Id.Length == 0 && seed != null) Id = await app.Adopt(seed); return await Fetch(api, c); }, ct);
        if (Value is not { } d || app.Api is not { } api || ct.IsCancellationRequested) return;
        Id = d.Id;
        (InList, Liked, Score) = (d.Card.InList, d.Card.Liked ?? 0, d.Card.MyScore);
        Season = d.OpenSeason(Season);
        // Открытый сезон меняется на месте: пропади он на миг, страница прыгнула бы под курсором
        foreach (var k in Episodes.All.Keys.ToList()) if (k != Season) Episodes[k] = null;
        await LoadEpisodes(Season, true, ct);
        // Старый сервер о друзьях не знает: строка не обязательна
        try { Friends = await api.Get<Lossy<TitleFriend>>($"/api/titles/{Id}/friends", ct: ct); } catch (ApiError) { }
        if (Similar.Value == null) await Similar.Load(async (a, c) => [.. await a.Get<Lossy<TitleCard>>($"/api/titles/{Id}/similar", ct: c)], ct);
    }
    /// <summary>Страницу не задерживает. Не ответили — кнопки просто нет</summary>
    public async Task LoadSoundtrack(CancellationToken ct) {
        if (Soundtrack != null || Value == null || app.Api is not { } api) return;
        try { Soundtrack = (await api.Get<Soundtrack.Answer>($"/api/titles/{Id}/soundtrack", ct: ct)).Soundtrack; } catch (ApiError) { }
    }
    /// <summary>Озвучку или другой выбор поменяли, возможно на другом устройстве</summary>
    public Task Refresh(CancellationToken ct) => Value == null ? Task.CompletedTask : Detail.Load(Fetch, ct);
    public async Task LoadEpisodes(int? season, bool again = false, CancellationToken ct = default) {
        if (app.Api is not { } api || season is not { } s || !again && Episodes[s] != null || Value?.Card.Kind != Kind.Series) return;
        try { Episodes[s] = await api.Get<Lossy<Episode>>($"/api/titles/{Id}/episodes", [("season", $"{s}")], ct: ct); EpisodesError = null; } catch (ApiError e) { EpisodesError = e.Words(); }
    }

    public void Play() => app.Play(new PlaybackRequest(Id, Value?.Rest.Target?.EpisodeId, VersionId, ReleaseId: releaseId));
    public void Play(Episode e) => app.Play(new PlaybackRequest(Id, e.Id, ReleaseId: releaseId));
    /// <summary>После списка раздач: та серия, за которой пришли, иначе следующая</summary>
    public void PlaySought() { if (Season is { } s && Episodes[s]?.FirstOrDefault(e => e.Number == sought && e.Available) is { } e) Play(e); else Play(); }
    /// <summary>Серия на сервере играет, остальную загрузчик может найти</summary>
    public bool CanStart(Episode e) => e.Available || app.Me?.CanFind == true && e.Aired();
    public void Start(Episode e) { if (e.Available) Play(e); else if (CanStart(e)) OpenReleases(e.Number); }

    // Раздачи

    /// <summary>Отдаёт раздачу серверу. Для просмотра ждёт, пока он узнает список файлов и заведёт серии</summary>
    public async Task Open(TitleRelease r, int? season, int? episode, bool keep, CancellationToken ct = default) {
        if (app.Api is not { } api) throw new OperationCanceledException();
        var d = await api.Send<Download>("POST", "/api/downloads", Wire.Filled(("source", r.Source), ("keep", keep), ("titleId", Id), ("season", season), ("episode", episode)), Api.Patient, ct);
        if (keep) Download = d.Id; else { await WaitForVideo(d.Id, season, episode, ct); VersionId = null; releaseId = d.Id; }
        if (season != null) Season = season;
    }
    /// <summary>Смотреть можно и во время загрузки: страница обновится сама</summary>
    public async Task FollowDownload(CancellationToken ct) {
        if (Download is not { } id) return;
        try { await WaitForVideo(id, ct: ct); } catch (ApiError e) { app.Handle(e); }
        Download = null;
    }
    private async Task WaitForVideo(string download, int? season = null, int? episode = null, CancellationToken ct = default) {
        if (app.Api is not { } api) throw new OperationCanceledException();
        for (var i = 0; i < 60; i++) {
            if ((await api.Get<TitleDetail>($"/api/titles/{Id}", ct: ct)).Rest.Target != null) {
                if (season == null || episode == null) { await Load(ct); return; }
                if ((await api.Get<Lossy<Episode>>($"/api/titles/{Id}/episodes", [("season", $"{season}")], ct: ct)).Any(e => e.Number == episode && e.Available)) { Season = season; await Load(ct); return; }
            }
            var d = (await api.Get<Lossy<Download>>("/api/downloads", ct: ct)).FirstOrDefault(x => x.Id == download);
            if (d?.State == DownloadState.Error) throw new ApiError.Server(0, "download", d.Error ?? L("Раздача не открылась"));
            await Task.Delay(2000, ct);
        }
        throw new ApiError.Offline(L("Раздача пока не отвечает. Попробуйте другую или зайдите позже"));
    }

    /// <summary>Кнопки работают сразу: действие дождётся, пока тайтл заведут</summary>
    public async Task<bool> Settle() {
        if (Id.Length > 0 || seed == null) return true;
        try { Id = await app.Adopt(seed); return true; } catch (ApiError e) { app.Handle(e); return false; }
    }
    public async Task ToggleList() { var on = InList = !InList; InList = await Settle() ? await app.SetInList(Id, on) : !on; }
    /// <summary>null — убрать. Видно сразу, а не приняли — возвращается прежнее</summary>
    public async Task SetScore(int? n) {
        if (!await Settle()) return;
        var old = (Liked, Score);
        (Liked, Score) = (Core.Score.Liked(n), n);
        if (!await app.SetScore(Id, n)) (Liked, Score) = old;
    }
    public async Task ToggleWatched() { if (await Settle()) await app.SetWatched(Id, Value?.Card.Watched != true); }

    // Выбор дорожки запоминается для всего тайтла, а не для одного файла
    public Task Choose(AudioTrack a) => Prefer(a.Prefs(Version?.Audio ?? []));
    /// <summary>null — не сериал: помнить не для чего</summary>
    public bool? AudioKept => Value?.AudioKept;
    public void KeepAudio() { if (Audio is { } a) app.Go(() => Choose(a)); }
    /// <summary>null — без субтитров</summary>
    public Task ChooseSubtitle(SubtitleTrack? s) => Prefer(Wire.Body(("subtitleMode", s == null ? "off" : s.Forced ? "forced" : "always"), ("subtitleLang", s?.Lang)));
    public Task Choose(Version v) { VersionId = v.Id; releaseId = null; return Prefer(Wire.Body(("versionHeight", v.Height), ("release", v.Release))); }
    private async Task Prefer(JsonObject b) {
        try { if (app.Api is { } api) await api.Call("PUT", $"/api/titles/{Id}/prefs", b); await Detail.Load(Fetch); } catch (ApiError e) { app.Handle(e); }
    }
}
static class TrackPrefs {
    /// <summary>Что запомнить о выбранной дорожке</summary>
    public static JsonObject Prefs(this AudioTrack a, IReadOnlyList<AudioTrack> all) => Wire.Body(("audioLang", a.Lang), ("audioStudioId", a.StudioId), ("dubType", a.DubType), ("audioName", a.Title), ("audioIndex", all.ToList().FindIndex(x => x.Id == a.Id) is >= 0 and var i ? i : (int?)null));
}
