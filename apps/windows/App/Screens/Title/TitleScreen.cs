using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static DalyCinema.Ui.TitleParts;

namespace DalyCinema.Ui;

/// <summary>Страница тайтла: кадр с названием, действия, серии, полки</summary>
static class TitleScreen {
    public static UIElement Make(string id, TitleCard? card) => Page(new TitleModel(App.Now.Model, id), card);
    /// <summary>Тайтл витрины, которого на сервере нет: видно сразу, заводится тем временем</summary>
    public static UIElement Make(DiscoverItem item, bool releases) {
        var model = new TitleModel(App.Now.Model, item.TitleId ?? "", item);
        if (releases) model.OpenReleases();
        return Page(model, null);
    }

    private enum Shows { Page, Failed, Waiting }

    private static UIElement Page(TitleModel model, TitleCard? known) {
        var (app, place) = (App.Now.Model, Here<Place>());
        TitleCard? Card() => model.Card ?? known;
        var tries = new State<int>();
        (int, int)? done = null;
        Launch(() => place.Shown ? (app.Revision, tries.Value) : ((int, int)?)null, async (now, ct) => {
            // Вернулись на экран, а ничего не изменилось
            if (now == null || now == done) return;
            await model.Load(ct);
            if (!ct.IsCancellationRequested && model.Value != null) done = now;
        });
        var tuned = 0;
        Launch(() => place.Shown ? app.Retuned[model.Id] : tuned, (n, ct) => { if (n == tuned) return Task.CompletedTask; tuned = n; return model.Refresh(ct); });
        Launch(() => model.Value?.Id, (_, ct) => model.LoadSoundtrack(ct));
        // Первый сезон приходит вместе со страницей, остальные — когда их выбрали
        int? was = null;
        Launch(() => model.Season, (s, ct) => { var first = was == null; was = s; return first ? Task.CompletedTask : model.LoadEpisodes(s, ct: ct); });
        // Пока страница открыта, видно, что тайтл начали смотреть вместе
        Launch(() => place.Shown && app.Player == null, async (on, ct) => { while (on && !ct.IsCancellationRequested) { await app.RefreshRooms(); await Task.Delay(15000, ct); } });
        Releases.Watch(model);
        TitleStatus.Watch(model);
        var asking = ScoreParts.WhenFinished(model);
        var plugins = PluginParts.Actions(model);

        return Screen(() => Card()?.Title ?? "", () => Live(() => model.Value == null && model.Detail.Error != null ? Shows.Failed : Card() == null ? Shows.Waiting : Shows.Page, what => what switch {
            Shows.Failed => FailView(model.Detail.Error!, () => tries.Value++).Margin(top: Metrics.Top),
            Shows.Waiting => LoadingView(480),
            _ => Stacked(40, Top(model, () => Card()!, asking, plugins), Live(() => model.Value != null, ready => !ready ? LoadingView(160)
                : Stacked(40, Episodes.Make(model), TitleShelves.Franchise(model), TitleShelves.Similar(model), TitleShelves.People(model), PluginParts.Sections(model), TitleShelves.Details(model)))),
        }), under: true);
    }

    // Верх

    private static UIElement Top(TitleModel model, Func<TitleCard> card, State<bool> asking, Func<IReadOnlyList<Item>> plugins) {
        var (space, page) = (Here<Space>(), Owner.Now!);
        return Live(() => space.Compact, compact => {
            var facts = Stacked(10, Fitting(() => [.. new[] { 2, 1, 0 }.Select(n => Facts(card(), n))]), ScoreParts.Line(model, card));
            var actions = Actions(model, card, compact, asking, plugins, page);
            var under = compact ? facts : Column(0, Lane(facts, 760), Lane(actions, 680).Margin(top: 14));
            Border? held = null;
            // Кадр и название бывают на карточке другими, чем на странице: кадр сменится, а всё под названием останется тем же
            var hero = Live(() => card() is var c ? (c.Title, c.Logo, c.Backdrop, c.Poster) : default, _ => {
                if (held != null) held.Child = null;
                held = new Border { Child = under };
                return Slides.Hero(card(), () => compact ? Math.Min(space.Height * 0.56, space.Width * 1.2) : Math.Max(560, space.Height * 0.84), held);
            });
            return compact ? Column(0, hero, actions.Side(top: 16)) : hero;
        });
    }
    private static string Facts(TitleCard c, int genres) => Format.Join(" · ", Format.Kind(c.Kind, c.Anime), Format.Meta(c, genres), c.Height >= 2160 ? "4K" : null) ?? "";

    private static Flex Actions(TitleModel model, Func<TitleCard> card, bool compact, State<bool> asking, Func<IReadOnlyList<Item>> plugins, Owner page) {
        UIElement?[] row = [.. Buttons(model, card, compact, plugins, page)];
        var about = Live(() => card().Overview, o => string.IsNullOrEmpty(o) ? null : Lane(Overview(o, compact ? 14 : 16), 620));
        return Stacked(compact ? 10 : 16, [
            .. compact ? (UIElement[])[Primary(model, true), Row(0, row), about] : [about, Wrapped(10, 10, [Primary(model, false), .. row])],
            Live(() => model.Value?.Available == true, yes => yes ? Rooms.Join(model) : null),
            TitleStatus.Make(model),
            Column(0, ScoreParts.Ask(model, asking), Now(model, card), Wrapped(18, 0, TrackSheet.Line(model, page), Soundtrack(model))),
        ]);
    }

    /// <summary>Саундтрек в DalyWave: такая же тихая строка, как озвучка рядом</summary>
    private static UIElement Soundtrack(TitleModel model) => Live(() => model.Soundtrack is { } s && (s.App ?? s.Web) != null ? s : null, s => s == null ? null
        : new Press(() => OpenApp(s.App, s.Web), Row(8, Sign(Ic.music, 18, Ink.Text3), Txt(L("Саундтрек в\u00A0DalyWave"), 14, color: Ink.Text2, lines: 1), Sign(Ic.external, 14, Ink.Text3)).Mid()) {
            Label = $"{L("Саундтрек в\u00A0DalyWave")}: {s.Name}", MinHeight = 44, Radius = 8, Padding = Pads(10, 0), Margin = new(-10, 0, 0, 0), HorizontalAlignment = HorizontalAlignment.Left,
        }.Tip(s.Name));

    private static UIElement Primary(TitleModel model, bool wide) => Live(() => model.Missing, missing => missing ? Releases.Missing(model, wide) : Changing(() => model.Value?.Rest.Target, t => {
        var p = PlayButton(t == null ? L("Смотреть") : Format.Play(t), model.Play, Ic.play, t is { State: PlayState.Resume } ? Format.Left(t.LeftMs) : null).When(() => model.Value != null);
        return wide ? p.Wide() : p;
    }));

    private static IEnumerable<UIElement?> Buttons(TitleModel model, Func<TitleCard> card, bool compact, Func<IReadOnlyList<Item>> plugins, Owner page) {
        var app = App.Now.Model;
        yield return RowAction(() => model.InList ? Ic.check : Ic.plus, () => model.InList ? L("В списке") : L("В список"), () => app.Go(model.ToggleList), compact, () => model.InList);
        yield return RowAction(() => card().Watched ? Ic.checkCircleFill : Ic.checkCircle, () => L("Просмотрено"), () => app.Go(model.ToggleWatched), compact, () => card().Watched);
        var save = Live(() => app.Me?.Offline == true && model.Value is { Available: true } v ? v.Card : null, c => c == null ? null : DownloadParts.Button(model, c));
        yield return compact ? save.Grow() : save;
        yield return ScoreParts.Button(model, card, compact, page);
        // Остальное — под «Ещё»: на странице только частое
        Press more = null!;
        more = RowAction(() => Ic.more, () => L("Ещё"), () => page.Do(() => Menu(more, More(model, card(), plugins))), compact).When(() => model.Value != null);
        yield return more;
    }
    private static IReadOnlyList<Item> More(TitleModel model, TitleCard card, Func<IReadOnlyList<Item>> plugins) {
        var app = App.Now.Model;
        Item?[] all = [
            model.Value?.Available == true ? new Item(L("Смотреть вместе"), () => app.Go(() => app.OpenRoom(model.Id, model.Value?.Rest.Target?.EpisodeId)), Ic.people) : null,
            new Item(L("Посоветовать другу…"), () => Friendly.Advise(card), Ic.send),
            new Item(L("В\u00A0подборку…"), () => CollectSheet.Open(card), Ic.addTo),
            app.Me?.CanDownload == true ? new Item(model.Value?.Follow == null ? L("Следить…") : L("Слежение…"), () => model.WantsFollow = true, Ic.binoculars) : null,
            .. plugins(),
        ];
        return [.. all.OfType<Item>()];
    }

    /// <summary>На чём остановились: название серии, а после долгого перерыва — когда это было и «Напомнить, что было»</summary>
    private static UIElement Now(TitleModel model, Func<TitleCard> card) => Live(() => model.Value?.Rest.Target is { } t ? (t, hidden: Spoilers.Hides(t)) : ((PlayTarget t, bool hidden)?)null, k => {
        if (k is not { } x) return null;
        var t = x.t;
        var words = t.Recall is { } d && Format.LongAgo(d) ? Format.LastSeen(d) : t.State != PlayState.Rewatch && !x.hidden && t.EpisodeTitle is { } name ? L("«%@»", name) : null;
        if (words == null && t.Recall == null) return null;
        return Wrapped(24, 0, words == null ? null : Box(Txt(words, 14, color: Ink.Text2, lines: 1).Mid()).Least(height: 34),
            t.Recall == null ? null : TextButton(L("Напомнить, что было"), () => Recall.Open(new RecallAsk(t.TitleId, card().Title))));
    });
}
