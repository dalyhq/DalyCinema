namespace DalyCinema.Core;

/// <summary>Полка главной или раздела: библиотеки, витрины, ряд студий или своя — сохранённый отбор</summary>
public abstract record HomeRow(string Id) {
    public sealed record Mine(Shelf Shelf) : HomeRow($"mine/{Shelf.Id}");
    public sealed record Wide(ExploreShelf Shelf) : HomeRow($"explore/{Shelf.Id}");
    public sealed record Brands(Lossy<Brand> Items) : HomeRow("brands");
    public sealed record Sagas(Lossy<Saga> Items) : HomeRow("sagas");
    public sealed record Own(OwnRow Row) : HomeRow($"own/{Row.Shelf.Id}");

    /// <summary>
    /// «Продолжить», что смотрят, студии, «Для вас», свои полки, а дальше полки витрины вперемежку с библиотечными.
    /// Порядок тот же, что в apps/web/app/utils/shelves.ts.
    /// </summary>
    public static IReadOnlyList<HomeRow> Mix(Explore? explore, Home? home, IReadOnlyList<OwnRow>? own = null) {
        var shown = explore?.Shelves ?? [];
        var wide = new Queue<ExploreShelf>(shown.Where(s => s.Items.Count > 0));
        Shelf[] mine = [.. (home?.Shelves ?? []).Where(s => !s.IsEmpty)];
        // «Для вас» и «Похоже на…» есть и там и там: про всё кино интереснее
        var left = mine.Where(s => !s.IsContinue && !shown.Any(e => e.Id == s.Id || e.Title == s.Title));
        var rest = new Queue<Shelf>(wide.Count == 0 ? left : left.OrderBy(s => s.Id != "list"));
        var o = new List<HomeRow>();
        void Take() { if (wide.TryDequeue(out var s)) o.Add(new Wide(s)); }
        o.AddRange(mine.Where(s => s.IsContinue).Select(s => new Mine(s)));
        Take();
        if (explore is { Brands.Count: > 0 }) o.Add(new Brands(explore.Brands));
        if (explore?.Sagas is { Count: > 0 } sagas) o.Add(new Sagas(sagas));
        // Сезон короткий: пока он идёт, полка на виду
        foreach (var id in new[] { "for-you", "season" }) if (wide.TryPeek(out var s) && s.Id == id) Take();
        o.AddRange((own ?? []).Where(r => !r.IsEmpty).Select(r => new Own(r)));
        while (rest.Count + wide.Count > 0) { if (rest.TryDequeue(out var s)) o.Add(new Mine(s)); Take(); }
        return o;
    }
}

/// <summary>Кадр витрины: обычно из всего кино, без него — из библиотеки</summary>
public abstract record Slide(string Id, TitleCard Card) {
    public sealed record Mine(Spotlight Spot) : Slide(Spot.Id, Spot.Card);
    public sealed record Wide(DiscoverItem Item) : Slide(Item.Key, TitleCard.From(Item));

    public static IReadOnlyList<Slide> All(Explore? explore, Home? home) => explore is { Spotlight.Count: > 0 } ? [.. explore.Spotlight.Select(i => new Wide(i))] : [.. (home?.Spotlight ?? []).Select(s => new Mine(s))];
}
