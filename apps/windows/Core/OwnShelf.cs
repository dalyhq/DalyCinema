using System.Text.Json;
using System.Text.Json.Serialization;

namespace DalyCinema.Core;

/// <summary>Своя полка: сохранённый отбор. Наполняется при каждом показе, поэтому новое подходящее появляется само</summary>
public sealed record OwnShelf(
    string Id,
    string Title,
    Scope Section,
    CatalogSource Source,
    string Query,
    // Показывать и на главной
    bool Home = false) {
    public CatalogFilter Filter() => CatalogFilter.Parse(Source, Query);
}

public abstract record OwnItems {
    public sealed record Titles(Lossy<TitleCard> Items) : OwnItems;
    public sealed record Wide(Lossy<DiscoverItem> Items) : OwnItems;
}
[JsonConverter(typeof(Raw))]
public sealed record OwnRow(OwnShelf Shelf, OwnItems Items, bool More = false) {
    public bool IsEmpty => Items is OwnItems.Titles { Items.Count: 0 } or OwnItems.Wide { Items.Count: 0 };

    public sealed class Raw : Reader<OwnRow> {
        protected override OwnRow From(JsonElement o) {
            var shelf = o.Must<OwnShelf>("shelf");
            return new(shelf, shelf.Source == CatalogSource.Server ? new OwnItems.Titles(o.Rows<TitleCard>("items")) : new OwnItems.Wide(o.Rows<DiscoverItem>("items")), o.Maybe<bool?>("more") ?? false);
        }
    }
    /// <summary>Без своих полок страница остаётся целой: ни старый сервер, ни сбой её не держат</summary>
    public static async Task<IReadOnlyList<OwnRow>> Fetch(Api api, string on, CancellationToken ct = default) {
        try { return await api.Get<Lossy<OwnRow>>("/api/shelves/rows", [("on", on)], ct: ct).ConfigureAwait(false); } catch (ApiError e) when (e is not ApiError.Unauthorized) { return []; }
    }
}
