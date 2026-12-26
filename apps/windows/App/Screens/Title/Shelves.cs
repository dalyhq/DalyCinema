using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Полки под сериями: порядок просмотра, похожее, люди, подробности</summary>
static class TitleShelves {
    private const double Wide = Metrics.Still * 0.9;

    /// <summary>Порядок просмотра франшизы: где мы в ней, что уже видели и чего нет на сервере</summary>
    public static UIElement Franchise(TitleModel model) => Live(() => (items: model.Value?.Rest.Franchise ?? [], saga: model.Value?.Saga), k => {
        if (k.items.Count < 2 && k.saga == null) return null;
        var stack = Here<Stack>();
        var header = ShelfHeader(L("Порядок просмотра"), all: k.items.Count == 0 || k.saga is not { } s ? null : () => stack.Open(new Route.Saga(s.Id, s.Name)));
        // Других частей на сервере нет — вместо пустого ряда одна карточка
        if (k.items.Count == 0) return Column(8, header, SagaCard(k.saga!).Side(top: 4));
        return Column(8, header, Lazy.Strip(() => k.items.Select((f, i) => (f, n: i + 1)), x => x.f.Id, x => Part(x.f, x.n), Wide * 9 / 16));
    });
    private static Press Part(FranchiseItem f, int n) {
        var stack = Here<Stack>();
        var sub = Format.Join(" · ", f.Year?.ToString(), f.Relation, f.Current ? L("вы здесь") : f.Watched ? L("просмотрено") : f.Available ? null : L("нет на\u00A0сервере"));
        var p = MediaCard(f.Backdrop, Wide, 16.0 / 9, f.Title, sub, () => stack.Open(new Route.Title(f.TitleId)), Format.Join(", ", $"{n}", f.Title, sub), overlay: [
            Plate(Scrim(side: false), radius: Metrics.Radius).Also(b => b.IsHitTestVisible = false), Txt($"{n}", 40, Weight.Bold, f.Current ? Ink.Amber : Ink.Snow, 1).Left().Bottom().Margin(left: 12, bottom: 2)]);
        p.Busy = f.Current || !f.Available;
        return p;
    }
    private static Press SagaCard(SagaRef saga) {
        var stack = Here<Stack>();
        return new Press(() => stack.Open(new Route.Saga(saga.Id, saga.Name)), Txt(L("Вся сага"), 15, Weight.Semi, lines: 1).Center().Mid()) { Fill = Ink.Ink3, Radius = Metrics.Radius, Width = Wide, Height = Wide * 9 / 16, HorizontalAlignment = HorizontalAlignment.Left, Label = L("Вся сага: %@", saga.Name) };
    }

    public static UIElement Similar(TitleModel model) => Live(() => model.Similar.Value is { Count: > 0 }, yes => !yes ? null
        : ShelfView(L("Похожее"), Lazy.Strip(() => model.Similar.Value ?? [], c => c.Id, c => PosterCard(c), Metrics.Poster * 1.5)));

    public static UIElement People(TitleModel model) => Live(() => (model.Value?.Rest is { } r ? r.Cast.Concat(r.Crew) : []).ToLossy(), all => all.Count == 0 ? null
        // Один человек бывает и актёром, и режиссёром: номер отличает его карточки
        : ShelfView(L("Актёры и\u00A0создатели"), Lazy.Strip(() => all.Select((p, i) => (p, i)), x => x.i, x => PersonView(x.p), 112)));

    public static UIElement Details(TitleModel model) => Live(() => (model.Value is { } d ? Facts(d, model.Version) : []).ToLossy(), all => {
        if (all.Count == 0) return null;
        var tiles = new Tiles { Least = 240, Gap = 32, Under = 20 };
        foreach (var (name, text) in all) tiles.Children.Add(Column(4, Txt(name, 13, color: Ink.Text3), Txt(text, 14)));
        return Column(18, Head(L("Подробная информация"), 22), tiles).Side();
    });
    private static IEnumerable<(string, string)> Facts(TitleDetail d, Version? version) {
        var (c, r) = (d.Card, d.Rest);
        if (c.OriginalTitle is { } o) yield return (L("Оригинальное название"), Format.Join("\n", o, r.NativeTitle)!);
        if (r.Studios.Count > 0) yield return (L("Студия"), string.Join(", ", r.Studios));
        if (Format.Join(", ", [c.Year?.ToString(), .. r.Countries]) is { } from) yield return (L("Год и\u00A0страна"), from);
        if (c.Genres.Count > 0) yield return (L("Жанры"), string.Join(", ", c.Genres));
        if (version is not { } v) yield break;
        if (v.Audio.Count > 0) yield return (L("Озвучка"), string.Join("\n", v.Audio.Select(a => $"{Format.AudioName(a)} — {Format.Tongue(a.Lang, a.LangName).Inside()}, {Format.Codec(a.Codec)} {Format.Channels(a.Channels)}")));
        yield return (L("Файл"), $"{v.Label} — {Format.VersionMeta(v)}");
    }
}
