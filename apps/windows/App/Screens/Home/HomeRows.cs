using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

/// <summary>Полки главной и разделов. Первая полка тайтлов — кадрами, остальные — постерами: ряды не сливаются в одинаковую стену</summary>
static class HomeRows {
    private const double StillHeight = Metrics.Still * 9 / 16, PosterHeight = Metrics.Poster * 3 / 2;

    /// <summary>Полка живёт, пока её `Id` в списке: новое содержимое приходит в неё, а прокрутка ряда остаётся</summary>
    public static Flex View(Func<IReadOnlyList<HomeRow>> rows, Scope scope) => Each(() => {
        var all = rows();
        var still = all.FirstOrDefault(r => r is HomeRow.Wide or HomeRow.Own or HomeRow.Mine { Shelf.IsContinue: false })?.Id;
        return all.Select(r => (r.Id, Still: r.Id == still));
    }, k => k, k => {
        HomeRow last = Quiet(() => rows().First(r => r.Id == k.Id));
        HomeRow Now() => last = rows().FirstOrDefault(r => r.Id == k.Id) ?? last;
        return Soon(50 + CardTextHeight + (k.Still || last is HomeRow.Mine { Shelf.IsContinue: true } ? StillHeight : last is HomeRow.Brands ? 40 : PosterHeight), () => One(Now, scope, k.Still));
    }).Gaps();
    /// <summary>Промежуток между полками</summary>
    public static Flex Gaps(this Flex f, double wide = 40, double compact = 32) { var space = Here<Space>(); return f.Bind(x => x.Gap = space.Compact ? compact : wide); }

    /// <summary>Содержимое строится, когда до него почти долистали: на главной десятки полок и сотни картинок. `height` — сколько места оно займёт</summary>
    public static Border Soon(double height, Func<UIElement> make) {
        var place = new Border { MinHeight = height };
        var owner = Owner.Now;
        void Near(FrameworkElement _, EffectiveViewportChangedEventArgs e) {
            var v = e.EffectiveViewport;
            if (v.Width <= 0 || v.Height <= 0 || v.Bottom < -900) return;
            place.EffectiveViewportChanged -= Near;
            App.Later(() => { if (owner is { Gone: false }) { place.Child = owner.Do(make); place.MinHeight = 0; } });
        }
        place.EffectiveViewportChanged += Near;
        return place;
    }

    private static UIElement One(Func<HomeRow> now, Scope scope, bool still) {
        var stack = Here<Stack>();
        double? width = still ? Metrics.Still : Metrics.Poster;
        var height = still ? StillHeight : PosterHeight;
        Grid Titles(Func<IEnumerable<TitleCard>> all) => Lazy.Strip(all, c => c.Id, c => PosterCard(c, width, still), height);
        Grid Wide(Func<IEnumerable<DiscoverItem>> all, bool telling = false) => Lazy.Strip(all, d => d.Key, d => Discover.Card(d, width, still, telling), height);
        switch (Quiet(now)) {
            case HomeRow.Mine first:
                Shelf Mine() => ((HomeRow.Mine)now()).Shelf;
                return Column(8, Live(() => Mine() is var s && s.Query is { } q ? ShelfHeader(s.Title, s.Reason, () => stack.Open(new Route.List(s.Title, q))) : ShelfHeader(s.Title, s.Reason)), first.Shelf.IsContinue
                    ? Lazy.Strip(() => Mine().Items is ShelfItems.Resume r ? r.Items : [], x => x.Id, x => ContinueCard(x), StillHeight)
                    : Titles(() => Mine().Items is ShelfItems.Titles t ? t.Items : []));
            case HomeRow.Wide first:
                ExploreShelf Explore() => ((HomeRow.Wide)now()).Shelf;
                if (first.Shelf.Switches != null) return Choice(Explore, scope);
                return Column(8, Live(() => { var s = Explore(); return ShelfHeader(s.Title, s.Reason, s.More ? () => stack.Open(new Route.Explore(s.Id, s.Title, scope)) : null); }), Wide(() => Explore().Items, first.Shelf.Id == "anime-season"));
            case HomeRow.Own first:
                OwnRow Own() => ((HomeRow.Own)now()).Row;
                return Column(8, Live(() => { var s = Own().Shelf; return ShelfHeader(s.Title, null, () => stack.Open(new Route.Own(s)), OwnShelfParts.More(() => s)); }), first.Row.Shelf.Source == CatalogSource.Server
                    ? Titles(() => Own().Items is OwnItems.Titles t ? t.Items : []) : Wide(() => Own().Items is OwnItems.Wide w ? w.Items : []));
            case HomeRow.Brands: return ShelfView(L("Студии"), Lazy.Strip(() => ((HomeRow.Brands)now()).Items, b => b.Id, b => Discover.Brand(b, scope), 88));
            default: return ShelfView(L("Саги"), Lazy.Strip(() => ((HomeRow.Sagas)now()).Items, s => s.Id, SagaParts.Card, StillHeight));
        }
    }

    /// <summary>Одна полка вместо нескольких похожих: остальные виды берём, когда на них переключились</summary>
    private static Flex Choice(Func<ExploreShelf> shelf, Scope scope) {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        var id = Quiet(shelf).Id;
        // Прежнее остаётся на месте, пока едет новое
        var (now, shown) = (new State<string>(id), new State<string>(id));
        var got = new LiveMap<string, Lossy<DiscoverItem>>();
        Lossy<ShelfChoice> All() => shelf().Switches ?? [];
        // У полки по настроению название своё, а «до полутора часов» и «на весь вечер» общего имени не имеют
        bool Own() => shelf().Choices == null;
        void Pick(string to) {
            now.Value = to;
            if (to == id || got.Has(to)) shown.Value = to; else Ask(to);
        }
        void Ask(string to) => app.Go(async () => {
                try {
                    if (app.Api is { } api) got[to] = (await api.Get<ExplorePage>($"/api/explore/{to}", [("section", scope.Raw())])).Items;
                    if (now.Value == to) shown.Value = to;
                } catch (ApiError e) { app.Handle(e); if (now.Value == to) now.Value = shown.Value; }
            });
        // «Не показывать» убирает карточку и отсюда
        Effect(() => app.Revision, _ => { foreach (var k in got.All.Keys.Where(k => k != shown.Value).ToList()) got.Remove(k); if (shown.Value != id) Ask(shown.Value); }, first: false);
        return Column(8, Live(() => {
            var (s, at) = (shelf(), shown.Value);
            var title = Own() ? s.Title : All().FirstOrDefault(c => c.Id == at)?.Title ?? s.Title;
            return ShelfHeader(Own() ? s.Title : L("По\u00A0времени"), Own() ? s.Reason : null, s.More ? () => stack.Open(new Route.Explore(at, title, scope)) : null);
        }), Live(All, all => Wrapped(4, 4, all.Select(c => Chip(() => c.Title, () => Pick(c.Id), () => now.Value == c.Id, quiet: true)))).Side(),
            Live(() => shown.Value, at => Lazy.Strip(() => at == id ? shelf().Items : got[at], d => d.Key, d => Discover.Card(d), PosterHeight)));
    }
}
