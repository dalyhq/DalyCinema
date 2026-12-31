using System.Globalization;
using System.Net;
using System.Text;
using System.Text.Json;

namespace DalyCinema;

/// <summary>Поиск гифок. Ходит в KLIPY прямо с компьютера: через свой сервер служба не разрешает</summary>
sealed class GifSearch : Model {
    /// <summary>null — ключа на сервере нет, и гифок тоже</summary>
    public GifAccess? Access { get => Read(field); private set => Write(ref field, value); }
    /// <summary>null — показаны свои стикеры</summary>
    public GifKind? Kind { get => Read(field); set => Write(ref field, value); }
    public State<string> Q { get; } = new("");
    public LiveList<Sticker> Found { get; } = new();
    public bool Busy { get => Read(field); private set => Write(ref field, value); }
    public string? Trouble { get => Read(field); private set => Write(ref field, value); }
    public (GifKind? kind, string q) Asked => (Kind, Q.Value.Trim());
    private int page, run;
    private bool last;

    public async Task Allow(Api? api, CancellationToken ct) { try { if (api != null) Access = await api.Find<GifAccess>("/api/gifs", ct: ct); } catch (ApiError) { } }

    /// <summary>Новый запрос: ждём, пока перестанут печатать</summary>
    public async Task Look(CancellationToken ct) {
        run++;
        (page, last, Busy, Trouble) = (0, false, false, null);
        Found.Clear();
        if (Kind == null) return;
        if (Asked.q.Length > 0) { Busy = true; try { await Task.Delay(400, ct); } finally { Busy = false; } }
        await More();
    }
    public async Task More() {
        var ((kind, q), own) = (Asked, run);
        // Анимированный WebP Windows сама не крутит, а GIF — да
        if (Busy || last || Access is not { } a || kind is not { } k || KlipyPage.Url(a, k, q, page + 1, Country, k == GifKind.Clips ? "mp4,webp,gif" : "gif") is not { } url) return;
        (Busy, Trouble) = (true, null);
        string? trouble = null;
        try {
            using var r = await StickerStore.Outside.GetAsync(url);
            var data = await r.Content.ReadAsByteArrayAsync();
            if (own != run) return;
            switch (r.StatusCode) {
                case HttpStatusCode.OK:
                    var p = Wire.Read<KlipyPage>(data);
                    page++;
                    last = p.Data?.HasNext != true;
                    var known = Found.Select(s => s.Id).ToHashSet();
                    Found.AddRange(p.Gifs(k, q).Where(s => known.Add(s.Id)));
                    break;
                case HttpStatusCode.TooManyRequests: trouble = L("Слишком часто ищем: лимит службы гифок кончился. Подождите немного"); break;
                case HttpStatusCode.Unauthorized or HttpStatusCode.Forbidden or HttpStatusCode.NotFound: trouble = L("Служба гифок не приняла ключ. Скажите администратору"); break;
                default: trouble = L("Гифки не загрузились"); break;
            }
        } catch (Exception e) when (e is HttpRequestException or OperationCanceledException or JsonException or IOException) { trouble = L("Гифки не загрузились"); }
        if (own != run) return;
        (Busy, Trouble) = (false, trouble);
    }
    /// <summary>Служба просит отмечать, чем поделились: так она учится показывать нужное</summary>
    public static async Task Shared(Sticker s, Api api) {
        try {
            if (s.Gif is not { } g || await api.Find<GifAccess>("/api/gifs") is not { } a || !Uri.TryCreate($"{a.Api}/{g.Kind.Raw()}/share/{Uri.EscapeDataString(g.Slug)}", UriKind.Absolute, out var url)) return;
            using var body = new StringContent(Wire.Body(("customer_id", a.Who), ("q", g.Q)).ToJsonString(Wire.Json), Encoding.UTF8, "application/json");
            using var r = await StickerStore.Outside.PostAsync(url, body);
        } catch (Exception e) when (e is ApiError or HttpRequestException or OperationCanceledException) { }
    }
    /// <summary>KLIPY ждёт страну, а не язык</summary>
    private static string Country => RegionInfo.CurrentRegion.TwoLetterISORegionName.ToLowerInvariant();
}
