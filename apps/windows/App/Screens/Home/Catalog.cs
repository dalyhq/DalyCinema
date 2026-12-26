using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

/// <summary>Каталог с отбором: «всё кино» или свой сервер. Для полки витрины — её `id`, для своей полки — она сама</summary>
sealed class Catalog : Model {
    private readonly AppModel app = App.Now.Model;
    private readonly CatalogSource source;
    private readonly string id;
    private readonly Scope scope;
    private readonly Pager<DiscoverItem> wide = new(d => d.Key);
    private readonly Pager<TitleCard> mine = new(c => c.Id);
    private readonly Loader<CatalogFields> fields = new();
    public OwnShelf? Shelf { get; }
    public CatalogFilter Filter { get => Read(field); set => Write(ref field, value); }

    private bool All => source == CatalogSource.All;
    public Found? Found => All ? wide.Found : mine.Found;
    public string? Title => wide.Title;
    /// <summary>Собранное под человека сервер не фильтрует</summary>
    public bool Personal => All && CatalogFilter.Personal(id);
    /// <summary>Раздел, где отбор можно оставить полкой</summary>
    public Scope? Section => scope != Scope.All && id == "all" ? scope : null;
    /// <summary>Порядок, который действует, пока другой не выбран: у полки он свой, у каталога — сначала популярное</summary>
    public string Usual => !All ? L("Сначала новые") : id == "all" ? L("Сначала популярные") : L("По умолчанию");
    public IReadOnlyList<(string Value, string Name)> Sorts => !All ? [("title", L("По названию")), ("year", L("По году")), ("rating", L("По оценке"))]
        : id == "all" ? [("rating", L("По оценке")), ("new", L("Сначала новые"))] : [("popular", L("Сначала популярные")), ("rating", L("По оценке")), ("new", L("Сначала новые"))];
    /// <summary>Чем можно отобрать. Старый сервер знает меньше</summary>
    public CatalogFields Known { get { var f = fields.Value ?? new CatalogFields(); return !All && app.Shelves.Old ? f with { Dubbed = false } : f; } }

    private (string, object?)[] Base => scope switch { Scope.Movies => [("kind", "movie"), ("anime", "false")], Scope.Series => [("kind", "series"), ("anime", "false")], Scope.Anime => [("anime", "true")], _ => [] };
    private (string, object?)[] Query(bool old) {
        if (Personal) return [];
        if (All) return Filter.Query(old);
        var f = Filter;
        return [.. Base, .. f.Query(old).Where(p => p.Item1 is not ("sort" or "order")), ("sort", f.Sort ?? "added"), ("order", f.Order ?? (f.Sort == "title" ? "asc" : "desc"))];
    }

    /// <summary>Заводится в экране и загружается, пока он перед человеком; `on` — и пока выбран именно этот каталог</summary>
    public Catalog(CatalogSource source, string id, Scope scope, OwnShelf? shelf = null, Func<bool>? on = null) {
        (this.source, this.id, this.scope, Shelf) = (source, id, scope, shelf);
        Filter = shelf?.Filter() ?? new CatalogFilter(source);
        var place = Here<Place>();
        bool Live() => place.Shown && on?.Invoke() != false;
        if (!Personal) {
            Launch(() => Live() ? app.Revision : -1, async (n, _) => { if (n >= 0) await app.Shelves.Refresh(app); });
            Launch(Live, async (now, ct) => { if (now && fields.Value == null) await fields.Load(Fields, ct); });
        }
        // О просмотренном витрина ничего не знает: отметки её не меняют
        Launch(() => Live() ? (Filter, app.Shelves.Old, All ? 0 : app.Revision) : ((CatalogFilter, bool, int)?)null, (k, _) => k == null ? Task.CompletedTask : Load());
    }
    private Task Load() {
        if (app.Api is not { } api) return Task.CompletedTask;
        var (q, name) = (Query(app.Shelves.Old), $"{app.Shelves.Old}/{Filter.Text}");
        return All ? wide.Load(name, 0, async at => {
            var p = await api.Get<ExplorePage>($"/api/explore/{id}", [.. q, ("section", scope.Raw()), ("page", at ?? "1")]);
            return new(p.Items, p.Page < p.Pages ? $"{p.Page + 1}" : null, p.Title, p.Pages <= 1 ? new(p.Items.Count, true) : p.Total is { } n ? new(n, false) : null);
        }) : mine.Load(name, app.Revision, at => Titles.Fetch(api, q, at));
    }
    private async Task<CatalogFields> Fields(Api api, CancellationToken ct) {
        if (All) {
            var (kinds, anime) = (CatalogFilter.AnyKind(id, scope), app.Me?.Has(f => f.Anime) != false);
            try { return new(await api.Get<ExploreFields>("/api/explore/filters", [("section", scope.Raw())], ct: ct), scope, kinds, anime); } catch (ApiError e) when (e.IsNotFound) {
                return new(new ExploreFields(await api.Get<Lossy<ExploreGenre>>("/api/explore/genres", [("section", scope.Raw())], ct: ct)), scope, kinds, anime);
            }
        }
        try { return new(await api.Get<Facets>("/api/titles/facets", Base, ct: ct), scope); } catch (ApiError e) when (e.IsNotFound) {
            return new(new Facets((await api.Get<Lossy<Genre>>("/api/genres", Base, ct: ct)).Select(g => new Facets.Value(g.Name, g.Name)).ToLossy()), scope);
        }
    }

    /// <summary>Фильтры и сетка. `retry` — что ещё перечитать по «Повторить»</summary>
    public Flex View(Action? retry = null) {
        // На пустом сервере отбирать не из чего
        bool Bare() => Filter.IsEmpty && (All ? wide.Loaded && wide.Items.Count == 0 : mine.Loaded && mine.Items.Count == 0);
        void Again() { retry?.Invoke(); app.Go(Load); }
        UIElement None() => Live(() => {
            var filtered = !Filter.IsEmpty;
            return !filtered && !All ? Titles.Empty() : MessageView(Ic.search, L("Ничего не нашлось"), filtered ? L("Уберите один из\u00A0фильтров: они действуют все вместе.") : null);
        });
        return Column(14, Personal ? null : Filters.Head(this).ShowIf(() => !Bare()), All ? wide.View(Again, None, d => Discover.Card(d, null, telling: id == "anime-season")) : mine.View(Again, None, c => PosterCard(c, null)));
    }
}
