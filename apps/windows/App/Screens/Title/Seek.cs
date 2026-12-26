using System.Text.Json;

namespace DalyCinema;

/// <summary>Один поиск раздач: сезон и серия. Другой сезон, серия или «Повторить» — новый поиск, прежний бросают вместе с начатым ожиданием</summary>
sealed class Seek(AppModel app, TitleModel model, int? season, int? episode) : Model {
    /// <summary>Выбранная раздача: смотреть сразу или оставить на сервере</summary>
    public sealed record Choice(TitleRelease Release, bool Keep);

    public int? Season => season;
    public int? Episode => episode;
    public Lossy<TitleRelease> Rows { get => Read(field); private set => Write(ref field, value); }
    public Lossy<HuntSource> Sources { get => Read(field); private set => Write(ref field, value); }
    public bool Busy { get => Read(field); private set => Write(ref field, value); } = true;
    public string? Error { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Источников нет совсем: искать некому</summary>
    public bool Nowhere { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Осмотр: сколько раздач сервер уже открыл</summary>
    public LiveLook? Look { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Порядок сервера. Пока человек выбирает, список под рукой не двигаем</summary>
    public LiveEnd? Better { get => Read(field); private set => Write(ref field, value); }
    public bool Touched { get => Read(field); set => Write(ref field, value); }
    public string? Selected { get => Read(field); set => Write(ref field, value); }
    public Choice? Start { get => Read(field); set => Write(ref field, value); }
    public string? Problem { get => Read(field); set => Write(ref field, value); }
    /// <summary>Раздача не открылась, потому что нужен свой аккаунт в плагине</summary>
    public bool NeedsAccount { get => Read(field); private set => Write(ref field, value); }

    private readonly string path = $"/api/titles/{model.Id}/releases";
    private readonly (string, object?)[] part = [("season", season), ("episode", episode)];

    public async Task Run(CancellationToken ct) {
        if (app.Api is not { } api) return;
        await Search(api, ct);
        ct.ThrowIfCancellationRequested();
        Busy = false;
        if (!Touched) Rank();
        await Inspect(api, ct);
    }

    /// <summary>Строки появляются, как только источник ответил; лучшая известна, когда ответили все</summary>
    private async Task Search(Api api, CancellationToken ct) {
        try {
            LiveEnd? end = null;
            await foreach (var (name, data) in api.Events($"{path}/live", part, ct)) switch (name) {
                case "start": Sources = Read<HuntStart>(data).Sources; Nowhere = Sources.Count == 0; break;
                case "source": Sources = Hunt.Heard(Sources, Read<HuntSaid>(data)); break;
                default:
                    if (LiveEvent.Of<TitleRelease>(name, data) is var e && e is LiveItems<TitleRelease> more) Rows = Hunt.Merged(Rows, more.Items.Select(r => r with { Recommended = false }).ToLossy(), add: true);
                    else if (e is LiveEnd last) end = last;
                    break;
            }
            Sources = Hunt.Hushed(Sources);
            Better = end ?? new();
        } catch (ApiError.Unauthorized e) { app.Handle(e); } catch (ApiError e) {
            // Сервер старше приложения ищет одним ответом, а отказал по делу — скажет чем
            if (Rows.Count == 0 && Sources.Count == 0 && e is ApiError.BadResponse) { await Whole(api, ct); return; }
            Sources = Hunt.Hushed(Sources);
            if (Rows.Count == 0) Error = e.Words(); else Better = new();
        }
    }
    private async Task Whole(Api api, CancellationToken ct) {
        try {
            var list = await api.Get<ReleaseList>(path, part, Api.Patient, ct);
            (Rows, Sources, Nowhere, Better) = (list.Items, Hunt.Of(list), list.Indexers == 0, new(list.Items.FirstOrDefault(r => r.Recommended)?.Id));
        } catch (ApiError.Unauthorized e) { app.Handle(e); } catch (ApiError e) { Error = e.Words(); }
    }
    private static T Read<T>(string data) { try { return Wire.Read<T>(data); } catch (JsonException) { throw new ApiError.BadResponse(); } }

    /// <summary>Сервер заглядывает внутрь лучших: строки уточняются на своих местах. Не вышло — остаётся то, что было</summary>
    private async Task Inspect(Api api, CancellationToken ct) {
        if (Rows.Count == 0) return;
        try {
            var changed = false;
            await foreach (var (name, data) in api.Events($"{path}/look", part, ct)) {
                // Выбор сделан: скорость нужнее просмотру
                if (Start != null) break;
                switch (LiveEvent.Of<TitleRelease>(name, data)) {
                    case LiveLook l: Look = l.Done < l.Total ? l : null; break;
                    case LiveItems<TitleRelease> more: changed = true; Rows = Hunt.Merged(Rows, more.Items, add: false); break;
                    case LiveEnd end when changed: Better = end; if (!Touched) Rank(); break;
                }
            }
        } catch (ApiError) { /* осмотр — не обязанность */ } finally { Look = null; }
    }
    /// <summary>Лучшие вперёд; негодные, о которых рассказал осмотр, уходят</summary>
    public void Rank() {
        if (Better is not { } end) return;
        Better = null;
        Rows = Hunt.Ranked(Rows, end);
        if (!Touched || Rows.All(r => r.Id != Selected)) Selected = Rows.FirstOrDefault()?.Id;
        Touched = false;
    }

    /// <summary>Открывает выбранную; true — получилось</summary>
    public async Task<bool> Take(Choice c, CancellationToken ct) {
        (Problem, NeedsAccount) = (null, false);
        try {
            await model.Open(c.Release, season, episode, c.Keep, ct);
            return !ct.IsCancellationRequested;
        } catch (ApiError.Unauthorized e) { app.Handle(e); } catch (ApiError e) {
            // Передумали и взяли другую: ошибка прежней уже ни к чему
            if (ct.IsCancellationRequested) return false;
            (Problem, NeedsAccount) = (e.Words(), e.IsPluginAccount);
        }
        Start = null;
        return false;
    }
}
