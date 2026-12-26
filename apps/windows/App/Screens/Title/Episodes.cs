using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using static DalyCinema.Ui.TitleParts;

namespace DalyCinema.Ui;

/// <summary>Сезоны и серии на странице тайтла</summary>
static class Episodes {
    private enum Shows { List, Failed, Waiting }

    /// <summary>У фильма места не занимает</summary>
    public static UIElement Make(TitleModel model) => Live(() => model.Value?.Rest.Seasons.Count > 0, yes => !yes ? null : Lane(Column(10, Top(model),
        Live(() => model.Season is { } s && model.Episodes[s] != null ? Shows.List : model.EpisodesError != null ? Shows.Failed : Shows.Waiting, what => what switch {
            Shows.List => Column(0, List(model), Lacking(model)),
            Shows.Failed => Column(4, Txt(() => model.EpisodesError ?? "", 14, color: Ink.Text3), TextButton(L("Повторить"), () => App.Now.Model.Go(() => model.LoadEpisodes(model.Season, true)))).Margin(0, 20, 0, 20),
            _ => LoadingView(200),
        })), 1040).Side());

    private static UIElement Top(TitleModel model) {
        Season? Now() => model.Value?.Rest.Seasons.FirstOrDefault(s => s.Number == model.Season);
        return Stacked(6, Live(() => model.Value?.Rest.Seasons.Count > 1, many => {
            if (!many) return Head(L("Серии"), 22).Mid().Least(height: 30);
            Press p = null!;
            p = new Press(() => Menu(p, [.. (model.Value?.Rest.Seasons ?? []).Select(s => new Item(Format.Season(s), () => model.Season = s.Number) { On = s.Number == model.Season })]),
                Row(8, Txt(() => Now() is { } s ? Format.Season(s) : L("Сезон"), 22, Weight.Semi, lines: 1), Sign(Ic.down, 14, Ink.Text3)).Mid()) {
                MinHeight = 44, Radius = 8, Padding = Pads(10, 0), Margin = new(-10, 0, 0, 0), HorizontalAlignment = HorizontalAlignment.Left,
            };
            AutomationProperties.SetHeadingLevel(p, AutomationHeadingLevel.Level2);
            return p.Bind(x => x.Label = Now() is { } s ? $"{L("Сезон")}: {Format.Season(s)}" : L("Сезон"));
        }), Live(Now, s => s == null ? null : Txt(Format.Join(" · ", s.Year?.ToString(), s.WatchedCount is { } n and > 0 ? L("просмотрено %@ из\u00A0%@", n, s.EpisodeCount) : Format.Episodes(s.EpisodeCount)) ?? "", 14, color: Ink.Text3)),
            DubLines(model), TitleStatus.Make(model, StatusPlace.Episodes));
    }

    private static UIElement List(TitleModel model) {
        // В списке — номера: отметили серию или досмотрели — меняется её строка, а прокрутка и фокус остаются где были
        var known = new Dictionary<string, Episode>();
        IReadOnlyList<Episode> All() => model.Season is { } s ? model.Episodes[s] ?? [] : [];
        Episode Find(string id) => All().FirstOrDefault(e => e.Id == id) is { } e ? known[id] = e : known[id];
        return Lazy.Rows(() => { foreach (var e in All()) known[e.Id] = e; return All().Select(e => e.Id); }, id => id, id => Line(model, Memo(() => Find(id))));
    }

    private sealed record Look(Episode Episode, bool Compact, bool Current, bool Hidden, bool Starts, bool Saves);

    private static UIElement Line(TitleModel model, State<Episode> episode) {
        var (app, space) = (App.Now.Model, Here<Space>());
        var look = Memo(() => episode.Value is var e ? new Look(e, space.Compact, e.Id == model.Value?.Rest.Target?.EpisodeId, Spoilers.Hides(e), model.CanStart(e), app.Me?.Offline == true && e.Available) : null!);
        var p = new Press(() => model.Start(episode.Value)) { More = (at, point) => Menu(at, Choices(model, episode.Value), point) };
        // Недоступная серия не нажимается, но не выключена: до её меню и названия можно дойти с клавиатуры
        p.Bind(x => {
            var k = look.Value;
            (x.Busy, x.Lit, x.Padding) = (!k.Starts, k.Starts ? Lit.Row : Lit.None, Pads(12, 12));
            x.Label = Format.Join(", ", Format.Heading(Spoilers.Safe(k.Episode)), k.Episode.DurationMs is { } ms ? Format.Runtime(ms) : null, Status(k));
        });
        p.Content = Live(() => look.Value, k => Inside(k, () => p.Over));
        // Глазок и загрузка лежат над строкой, а не внутри неё: у них свои нажатия
        return Column(0, Hair(), Box(p,
            Live(() => (look.Value.Hidden, look.Value.Compact), k => !k.Hidden ? null : Box(Spoilers.Eye(episode.Value).Center().Mid()).Also(b => { var w = Side(k.Compact); b.Size(w, w * 9 / 16).Left().Margin(12, 12, 0, 12); if (k.Compact) b.Top(); else b.Mid(); })),
            Live(() => look.Value.Saves ? (episode.Value, look.Value.Compact) : ((Episode, bool)?)null, k => k is not { } x ? null : Box(DownloadParts.Mark(model.Id, x.Item1)).Right().Also(b => { if (x.Item2) b.Top().Margin(top: 12, right: 4); else b.Mid().Margin(right: 12); })))
            .Margin(-12, 0, -12, 0));
    }
    private static double Side(bool compact) => compact ? 136 : 220;

    private static UIElement Inside(Look k, Func<bool> over) {
        var e = k.Episode;
        var (w, watched) = (Side(k.Compact), e.Watched);
        var still = Box(Picture(e.Still, w, radius: Metrics.Radius, veiled: () => k.Hidden), watched ? Plate(null, Ink.Of(Ink.Black(0.45)), Metrics.Radius) : null,
            k.Hidden || !k.Starts ? null : Sign(Ic.play, 26, Ink.Snow).Center().Mid().ShowIf(() => k.Current || over()),
            watched ? Sign(Ic.checkCircleFill, 18, Ink.Snow).Right().Top().Margin(top: 6, right: 6) : null,
            e.Progress > 0 ? ProgressLine(e.Progress).Bottom().Margin(8, 0, 8, 8) : null).Size(w, w * 9 / 16);
        var about = e.Overview is { Length: > 0 } o && !k.Hidden ? Txt(o, k.Compact ? 13 : 14, color: Ink.Text2, lines: 2) : null;
        var note = Format.Join(" · ", e.DurationMs is { } ms ? Format.Runtime(ms) : null, Status(k));
        var words = Column(5, Txt(Format.Heading(Spoilers.Safe(e)), k.Compact ? 15 : 16, Weight.Semi, watched ? Ink.Text2 : Ink.Text1, 2),
            note == null ? null : Txt(note, 12, color: k.Current ? Ink.Amber : Ink.Text3), k.Compact ? null : about).Grow();
        if (k.Saves) words.Margin(right: 44);
        var row = k.Compact ? Column(8, Row(12, still.Top(), words.Top()), about) : Row(20, still, words.Mid());
        return row.Fade(k.Starts ? 1 : 0.5);
    }
    private static string? Status(Look k) {
        var e = k.Episode;
        if (!e.Available) return k.Starts ? L("найти и\u00A0смотреть") : L("ещё нет на\u00A0сервере");
        if (k.Current) return e.Progress > 0 ? Format.Left((e.DurationMs ?? 0) - (e.PositionMs ?? 0)) : L("следующая");
        return e.Watched ? L("просмотрено") : !e.HasDub && e.HasSubs ? L("субтитры") : null;
    }

    private static IReadOnlyList<Item> Choices(TitleModel model, Episode e) {
        var app = App.Now.Model;
        Item?[] all = [
            Spoilers.RevealItem(e),
            new Item(L("Смотреть"), () => model.Start(e), Ic.play) { Enabled = model.CanStart(e) },
            new Item(e.Watched ? L("Снять отметку") : L("Отметить просмотренной"), () => app.Go(() => app.SetWatched(model.Id, !e.Watched, episodeId: e.Id)), Ic.checkCircle),
            new Item(L("Отметить весь сезон"), () => app.Go(() => app.SetWatched(model.Id, true, e.Season)), Ic.checks),
            app.Me?.Offline == true && e.Available && model.Card is { } card ? DownloadParts.Item(model, card, e) : null,
            PluginParts.EpisodeItem(model, e),
        ];
        return [.. all.OfType<Item>()];
    }

    /// <summary>Сезон неполный: загрузчик ищет сам, зритель просит</summary>
    private static UIElement Lacking(TitleModel model) => Live(() => !model.LacksEpisodes ? null : App.Now.Model.Me?.CanFind == true ? true : model.CanAsk ? false : (bool?)null, finds => finds switch {
        null => null,
        true => TextButton(L("Найти недостающие"), () => model.OpenReleases(), Ic.search).Margin(top: 8),
        _ => TextButton(L("Попросить недостающие"), model.Ask, Ic.hand).Margin(top: 8),
    });
}
