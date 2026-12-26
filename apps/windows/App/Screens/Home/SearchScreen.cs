using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace DalyCinema.Ui;

/// <summary>Поиск: сначала своё, следом — чего на сервере нет. Пока не спросили — недавние запросы и жанры</summary>
static class SearchScreen {
    private static readonly State<int> call = new();
    /// <summary>Ctrl+F: поле под фокусом, прежний запрос выделен</summary>
    public static void Type() => call.Value++;

    public static UIElement Make() {
        var (app, stack, space, place) = (App.Now.Model, Here<Stack>(), Here<Space>(), Here<Place>());
        var (text, tries) = (new State<string>(""), new State<int>());
        var here = new Loader<SearchResult>();
        // Не на сервере: у каждого вопроса свой ответ
        var wide = new State<Loader<DiscoverResult>>(new());
        var genres = Loader.Of(async (a, ct) => (IReadOnlyList<Genre>)[.. await a.Get<Lossy<Genre>>("/api/genres", ct: ct)], () => app.Revision);
        string Clean() => text.Value.Trim();
        // Старый сервер так искать не умеет
        Task AskWide(string q, CancellationToken ct) => wide.Value.Load(async (a, c) => { try { return await a.Get<DiscoverResult>("/api/discover", [("q", q)], ct: c); } catch (ApiError e) when (e.IsNotFound) { return new DiscoverResult(); } }, ct);
        Launch(() => (Clean(), tries.Value), async (k, ct) => {
            var q = k.Item1;
            if (q.Length == 0) { here.Value = null; return; }
            // Короткая пауза, чтобы не спрашивать сервер на каждую букву
            await Task.Delay(250, ct);
            wide.Value = new();
            await here.Load((a, c) => a.Get<SearchResult>("/api/search", [("q", q)], ct: c), ct);
            // Описания ищет чужой сервис: ждём, пока закончат печатать
            await Task.Delay(350, ct);
            await AskWide(q, ct);
        });

        // Недавнее у каждого своё и только на этом компьютере
        var shelf = $"search:{app.Me?.Id}";
        var recent = new State<IReadOnlyList<string>>(app.Prefs[shelf]?.Split('\n', StringSplitOptions.RemoveEmptyEntries) ?? []);
        void Keep(IReadOnlyList<string> all) { recent.Value = all; app.Prefs[shelf] = all.Count == 0 ? null : string.Join('\n', all); }
        void Remember() {
            var q = Clean().Replace('\n', ' ');
            if (q.Length > 1) Keep([.. recent.Value.Where(x => !x.Equals(q, StringComparison.CurrentCultureIgnoreCase)).Prepend(q).Take(8)]);
        }
        // Помним то, по чему что-то открыли, а не каждую набранную букву
        Effect(() => place.Shown, on => { if (!on && Quiet(() => here.Value is { IsEmpty: false } || wide.Value.Value?.Items.Count > 0)) Remember(); }, first: false);

        Grid body = null!;
        var clear = SignButton(Ic.close, L("Сбросить"), () => text.Value = "", 16, 32, Ink.Text2).ShowIf(() => text.Value.Length > 0);
        // Стирает и Esc, а Tab из поля ведёт сразу к найденному
        clear.IsTabStop = false;
        var field = (Grid)Field(text, L("Поиск"), L("Фильм, сериал, актёр"), plain: true, icon: Ic.search, trailing: clear);
        var box = (TextBox)field.Children[0];
        clear.Click += (_, _) => box.Focus(FocusState.Programmatic);
        box.KeyDown += (_, e) => {
            if (e.Key == VirtualKey.Escape && text.Value.Length > 0) { text.Value = ""; e.Handled = true; }
            if (e.Key is VirtualKey.Down or VirtualKey.Enter) { e.Handled = true; if (FocusManager.FindFirstFocusableElement(body) is Control c) c.Focus(FocusState.Keyboard); }
        };
        void Focus(bool all) => App.Later(() => { if (place.Shown && box.Focus(FocusState.Programmatic) && all) box.SelectAll(); });
        // Вернулись в раздел с готовой выдачей — фокус ей не мешает
        box.Loaded += (_, _) => Focus(false);
        Effect(() => stack.Front, on => { if (on && Quiet(() => text.Value.Length == 0 && place.Shown)) Focus(false); }, first: false);
        Effect(() => call.Value, _ => Focus(true), first: false);

        UIElement Start() => Column(0, Live(() => recent.Value, all => all.Count == 0 ? null : Column(10, ShelfHeader(L("Недавнее"), extra: TextButton(L("Очистить"), () => { Keep([]); Focus(false); }, quiet: true).Margin(right: -10)),
                Wrapped(8, 8, all.Select(q => Chip(() => q, () => { text.Value = q; Focus(false); }, icon: Ic.history))).Side()).Margin(bottom: 32)),
            Live(() => genres.Value is { Count: > 0 }, on => on ? ShelfHeader(L("Жанры")) : null),
            Lazy.Grid(() => genres.Value ?? [], g => g.Name, Cell, 170, 1e6, 50, under: Metrics.Gap).Bind(g => g.Margin = new(space.Pad, 12, space.Pad, 0)));
        Press Cell(Genre g) => new(() => stack.Open(new Route.List(g.Name, CatalogFilter.TextOf([KeyValuePair.Create("genre", g.Name)]) + "&sort=rating&order=desc")), Row(8, Txt(g.Name, 15, Weight.Medium, lines: 1).Grow(), Txt($"{g.Count}", 14, color: Ink.Text3, lines: 1, digits: true)).Mid()) {
            Fill = Ink.Fill1, Radius = 10, Height = 50, Padding = Pads(16, 0), Label = $"{g.Name}, {Format.Titles(g.Count)}",
        };
        UIElement Found(SearchResult r) => Column(0, r.Titles.Count == 0 ? null : ShelfView(L("Фильмы и сериалы"), Lazy.Strip(() => r.Titles, t => t.Id, t => PosterCard(t), Metrics.Poster * 1.5)),
            r.Episodes.Count == 0 ? null : ShelfView(L("Серии"), Lazy.Strip(() => r.Episodes, x => x.Id, x => {
                var (e, hidden) = (x.Episode, Spoilers.Hides(x.Episode));
                return MediaCard(e.Still, Metrics.Still, 16.0 / 9, Spoilers.Safe(e).Title ?? L("%@ серия", e.Number), L("%@ · %@ сезон, %@ серия", x.TitleName, e.Season, e.Number), () => app.Play(new PlaybackRequest(x.TitleId, EpisodeId: e.Id)), veiled: () => hidden,
                    more: (at, p) => Menu(at, [new(L("Смотреть"), () => app.Play(new PlaybackRequest(x.TitleId, EpisodeId: e.Id)), Ic.play), new(L("Подробнее"), () => stack.Open(new Route.Title(x.TitleId)), Ic.info)], p), overlay: PlayMark(null));
            }, Metrics.Still * 9 / 16)),
            r.People.Count == 0 ? null : ShelfView(L("Люди"), Lazy.Strip(() => r.People, p => p.Id, PersonView, 96)), Live(() => Beyond(r))).Gaps(32, 28);
        UIElement? Beyond(SearchResult r) {
            var w = wide.Value;
            if (w.Value is { } v) return v.Items.Count > 0 ? ShelfView(L("Не в\u00A0библиотеке"), Lazy.Strip(() => v.Items, d => d.Key, d => Discover.Card(d), Metrics.Poster * 1.5), r.IsEmpty ? L("На\u00A0сервере ничего не\u00A0нашлось") : null)
                : r.IsEmpty ? MessageView(Ic.search, L("Ничего не нашлось"), L("Проверьте название или попробуйте оригинальное")) : null;
            return w.Error is { } e ? Column(8, ShelfHeader(L("Не в\u00A0библиотеке")), Row(14, Txt(e, 14, color: Ink.Text3), GhostButton(L("Повторить"), () => app.Go(() => AskWide(Clean(), default)), compact: true)).Side()) : LoadingView(r.IsEmpty ? 300 : 120);
        }
        // Поле в шапке не уезжает: поправить запрос можно, не листая наверх
        return Screen("", () => body = Live(() => Clean().Length == 0 ? null : (object?)here.Value ?? here.Error ?? "", k => {
            var view = k switch {
                null => Start(), SearchResult r => Found(r), string { Length: > 0 } e => MessageView(Ic.noConnection, L("Поиск не ответил"), e, L("Повторить"), () => tries.Value++), _ => LoadingView(),
            };
            Reorder.Above(body)?.ChangeView(null, 0, null, true);
            return view;
        }), lead: field.Bind(f => f.Width = Math.Max(200, Math.Min(560, space.Width - space.Pad * 2 - 8))));
    }
}
