using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

/// <summary>Раздел «Фильмы», «Сериалы», «Аниме»: всё кино, рядом — только то, что на сервере</summary>
static class SectionScreen {
    public static UIElement Make(Scope scope) {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        var explore = Loader.Of((a, ct) => Discover.Fetch(a, scope, ct), () => app.Revision);
        var own = Loader.Of((a, ct) => OwnRow.Fetch(a, scope.Raw(), ct), () => app.Revision);
        var mine = scope == Scope.Series ? Loader.Of((a, ct) => MyShows.Fetch(a, scope, ct), () => app.Revision) : null;
        // Без вопроса об озвучке раздел целый
        var dubs = scope == Scope.Anime ? Loader.Of(async (a, ct) => { try { return await a.Get<MyDubs>("/api/anime/dubs", ct: ct); } catch (ApiError e) when (e is not ApiError.Unauthorized) { return new MyDubs(); } }) : null;
        var (late, server) = (new State<bool>(), new State<bool>());
        Launch(async ct => { await Task.Delay(1500, ct); late.Value = true; });

        // Без ключа TMDB показать нечего, кроме своего
        bool Closed() => explore.Value is { Enabled: false, Shelves.Count: 0 };
        bool Here() => Closed() || server.Value;
        // Полки и каталог появляются вместе: иначе полки сдвинули бы то, на что уже смотрят
        bool Ready() => explore.Settled && (own.Settled || late.Value) && mine?.Settled != false;
        var library = new Catalog(CatalogSource.Server, "all", scope, on: () => Ready() && Here());
        var whole = new Catalog(CatalogSource.All, "all", scope, on: () => Ready() && !Here());
        Catalog Now() => Here() ? library : whole;
        bool Filtered() => !Now().Filter.IsEmpty;
        var rows = Memo(() => (Here() ? HomeRow.Mix(null, null, own.Value?.Where(r => r.Shelf.Source == CatalogSource.Server).ToList()) : HomeRow.Mix(explore.Value, null, own.Value)).DistinctBy(r => r.Id).ToLossy());

        void Switch(bool to) { if (server.Value == to) return; Now().Filter = Now().Filter.Cleared; server.Value = to; }
        UIElement Head() => Row(8, Chip(() => L("Всё"), () => Switch(false), () => !server.Value, quiet: true).ShowIf(() => explore.Settled && !Closed()), Chip(() => L("На\u00A0сервере"), () => Switch(true), () => server.Value, quiet: true).ShowIf(() => explore.Settled && !Closed()), Spring(),
            scope == Scope.Anime ? Chip(() => L("Озвучка"), () => stack.Open(new Route.Studios()), icon: Ic.mic, quiet: true, label: () => L("Выбрать любимые студии")).Tip(L("Выбрать любимые студии")) : null,
            // Сам каталог ниже полок, а отобрать можно не листая до него
            SignButton(Ic.sliders, L("Подобрать по\u00A0фильтрам"), () => Filters.Sheet(Now())).ShowIf(() => Ready() && rows.Value.Count > 0 && !app.Shelves.Old && !Filtered())).Side();

        return Screen(scope.Title(), () => {
            var body = Column(0, Head().Below(12).ShowIf(() => scope == Scope.Anime || !Closed() || rows.Value.Count > 0),
                Live(() => explore.Value?.Enabled == false && HomeScreen.AddsKey ? HomeScreen.Note().Below(12) : null),
                Live(() => Ready() && !Filtered() && dubs?.Value?.Suggest is { } s ? MyShows.Ask(dubs, s).Below(28) : null),
                Live(Ready, r => r ? null : explore.Error is { } ? null : LoadingView(400)),
                Live(Ready, r => !r ? null : Column(0, mine == null ? null : MyShows.Line(() => mine.Value ?? []).ShowIf(() => mine.Value is { Count: > 0 } && !server.Value),
                    HomeRows.View(() => rows.Value, scope).ShowIf(() => rows.Value.Count > 0), Head2().ShowIf(() => !Here())).Gaps().Below(16).ShowIf(() => !Filtered() && (rows.Value.Count > 0 || !Here() || mine?.Value is { Count: > 0 } && !server.Value))),
                Live(() => Ready() ? Here() : (bool?)null, k => k is { } lib ? lib ? library.View() : whole.View(() => { if (explore.Error != null) explore.Again(); }) : null));
            // Отобранное встаёт сразу под шапку, на место полок
            Effect(Filtered, _ => Reorder.Above(body)?.ChangeView(null, 0, null, true), first: false);
            return body;
        });
        static UIElement Head2() => ShelfHeader(L("Весь каталог"));
    }
    private static Grid Below(this UIElement e, double gap) => Box(e).Margin(bottom: gap);
}
