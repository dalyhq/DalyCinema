using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace DalyCinema.Ui;

/// <summary>Панель отбора: частое — строкой, остальное — в окне «Фильтры», выбранное — метками, которые снимаются нажатием</summary>
static class Filters {
    /// <summary>Меню выбирает из значений-структур, а жанры и страны — строки</summary>
    private readonly record struct Word(string Value);
    private static Press WordMenu(string name, Func<IEnumerable<CatalogFields.Choice>> all, Func<string?> value, string any, Action<string?> set, string? face = null, Func<string?>? several = null) =>
        FilterMenu(name, () => [.. all().Select(c => (new Word(c.Value), c.Name))], () => value() is { } v ? new Word(v) : (Word?)null, any, w => set(w?.Value), face, several);

    public static Flex Head(Catalog m) {
        var app = App.Now.Model;
        CatalogFields Fields() => m.Known;
        IReadOnlyList<FilterChip> Chips() => m.Filter.Chips(Fields());
        var all = Chip(() => Chips() is { Count: > 0 } c ? $"{c.Count}" : L("Фильтры"), () => Sheet(m), icon: Ic.sliders, label: () => Chips() is { Count: > 0 } c ? $"{L("Фильтры")}, {L("выбрано %@", c.Count)}" : L("Фильтры")).ShowIf(() => !app.Shelves.Old);
        var kind = WordMenu(L("Тип"), () => Fields().Kinds, () => m.Filter.Kind, L("Фильмы и\u00A0сериалы"), v => m.Filter = m.Filter with { Kind = v }, L("Тип")).ShowIf(() => m.Filter.Kind == null && Fields().Kinds.Count > 0);
        // Снаружи жанр один; несколько и «кроме» — в окне
        var genre = WordMenu(L("Жанр"), () => Fields().Genres, () => null, L("Все жанры"), v => { if (v != null) m.Filter = m.Filter.ToggleGenre(v); }, L("Жанр")).ShowIf(() => m.Filter.Genres.Count == 0 && Fields().Genres.Count > 0);
        var year = FilterMenu<Span>(L("Год"), () => [.. CatalogFilter.Spans(single: app.Shelves.Old).Select(y => (new Span(y.From, y.To), Format.Years(y)))], () => null, L("Любой год"), v => { if (v is { } y) m.Filter = m.Filter with { Years = new(y.From, y.To) }; }, L("Год")).ShowIf(() => m.Filter.Years == null);
        var clear = TextButton(L("Сбросить"), () => { m.Filter = m.Filter.Cleared; (all.Visibility == Visibility.Visible ? all : kind).Focus(FocusState.Programmatic); }, quiet: true).Margin(left: 0, right: 0).ShowIf(() => Chips().Count > 0);
        var line = Wrapped(8, 8, all, kind, genre, year, clear);
        // Метки — между «Фильтрами» и меню, по одной: окно узкое, и ряд переносится
        Into(line, 1, Chips, c => Chip(() => c.Name, () => { all.Focus(FocusState.Programmatic); m.Filter = c.Without; }, () => true, tail: Ic.close, label: () => L("Убрать: %@", c.Name)));

        Press sort = null!;
        string Order() => m.Sorts.FirstOrDefault(s => s.Value == m.Filter.Sort).Name ?? m.Usual;
        // Порядок — не фильтр: «Сбросить» его не трогает
        sort = new Press(() => Menu(sort, [new(m.Usual, () => m.Filter = m.Filter with { Sort = null, Order = null }) { On = m.Filter.Sort == null }, .. m.Sorts.Select(s => new Item(s.Name, () => m.Filter = m.Filter with { Sort = s.Value, Order = null }) { On = m.Filter.Sort == s.Value })]),
            Row(5, Txt(Order, 14, color: Ink.Text2, lines: 1), Sign(Ic.down, 12, Ink.Text3)).Mid()) { MinHeight = 34, Padding = Pads(8, 0), Margin = new(-8, 0, 0, 0), Radius = 8, HorizontalAlignment = HorizontalAlignment.Left }.Bind(p => p.Label = $"{L("Порядок")}: {Order()}");
        return Column(6, line, Row(6, Txt(() => m.Found?.Name is { } n ? $"{n} ·" : "", 14, color: Ink.Text3, lines: 1).ShowIf(() => m.Found?.Name != null), sort, Spring(), OwnShelfParts.Save(m))).Side();
    }
    private readonly record struct Span(int? From, int? To);

    /// <summary>Метки прямо в ряд с переносом, начиная с места `at`: `Each` встал бы в него одним куском</summary>
    private static void Into(Wrap box, int at, Func<IReadOnlyList<FilterChip>> items, Func<FilterChip, UIElement> make) {
        var known = new List<(Owner owner, UIElement view)>();
        var outer = Owner.Now;
        Effect(() => {
            // Отбор «без неё» меняется с каждой соседней меткой: метка строится заново вместе с ним
            foreach (var (o, view) in known) { o.Dispose(); box.Children.Remove(view); }
            known.Clear();
            foreach (var (i, c) in items().DistinctBy(c => c.Id).Index()) { var o = new Owner(outer); var view = o.Do(() => make(c)); known.Add((o, view)); box.Children.Insert(at + i, view); }
        });
    }

    /// <summary>Все фильтры каталога. Чего провайдер не умеет, того здесь нет; сетка под окном меняется сразу</summary>
    public static void Sheet(Catalog m) => Panel(L("Фильтры"), s => {
        CatalogFields Fields() => m.Known;
        var groups = Column(24,
            Live(() => Fields().Kinds, k => k.Count == 0 ? null : Group(L("Тип"), One(k, () => m.Filter.Kind, v => m.Filter = m.Filter with { Kind = v }))),
            Live(() => Fields().Genres, k => k.Count == 0 ? null : Group(L("Жанры"), Wrapped(8, 8, k.Select(g => Chip(() => g.Name, () => m.Filter = m.Filter.ToggleGenre(g.Value), () => m.Filter.Genres.Contains(g.Value)))),
                Many(L("Кроме"), L("Кроме жанров"), k, () => m.Filter.Without, v => m.Filter = m.Filter.ToggleWithout(v)))),
            Group(L("Годы"), Row(10, Edge(m, true), Txt("—", color: Ink.Text3).Mute(), Edge(m, false))),
            Group(L("Оценка не\u00A0ниже"), One([.. CatalogFields.Ratings.Select(r => new CatalogFields.Choice(r, r))], () => m.Filter.MinRating, v => m.Filter = m.Filter with { MinRating = v })),
            Live(() => (Fields().Episodes, Fields().Status), k => Column(24, Group(k.Episodes ? L("Длина серии") : L("Длина"), One(Fields().Lengths, () => m.Filter.Length, v => m.Filter = m.Filter with { Length = v })),
                k.Status ? Group(L("Выход"), One(CatalogFields.Statuses, () => m.Filter.Status, v => m.Filter = m.Filter with { Status = v })) : null)),
            Live(() => Fields().Countries, k => k.Count == 0 ? null : Group(L("Страна"), WordMenu(L("Страна"), () => k, () => m.Filter.Countries.FirstOrDefault(), L("Любая страна"), v => m.Filter = m.Filter with { Countries = v == null ? [] : [v] }))),
            Live(() => (Fields().Dubbed, Fields().Langs), k => !k.Dubbed ? null : Group(L("Озвучка"), Chip(() => L("Есть озвучка"), () => m.Filter = m.Filter with { Dubbed = !m.Filter.Dubbed }, () => m.Filter.Dubbed),
                k.Langs.Count == 0 ? null : Many(L("Язык озвучки"), L("Язык озвучки"), k.Langs, () => m.Filter.Langs, v => m.Filter = m.Filter with { Langs = CatalogFilter.Toggle(m.Filter.Langs, v) }))),
            Group(L("Просмотренное"), Chip(() => L("Не\u00A0начинали"), () => m.Filter = m.Filter with { Unseen = !m.Filter.Unseen }, () => m.Filter.Unseen)));
        // Ответ, сколько нашлось, и «Сбросить» видны при любой прокрутке
        var done = new Press(s.Close, Txt(() => m.Found?.Show ?? L("Показать"), 15, Weight.Semi, Ink.OnAmber, 1, middle: true).Center().Mid()) { Fill = Ink.Amber, Lit = Lit.Ring, Radius = 10, MinHeight = 46, VerticalAlignment = VerticalAlignment.Center }.Bind(p => p.Label = m.Found?.Show ?? L("Показать"));
        var foot = Row(24, done.Grow(), TextButton(L("Сбросить"), () => { m.Filter = m.Filter.Cleared; done.Focus(FocusState.Programmatic); }, quiet: true).ShowIf(() => !m.Filter.IsEmpty)).Margin(top: 14);
        var g = new Grid { RowDefinitions = { new() { Height = new(1, GridUnitType.Star) }, new() { Height = GridLength.Auto } } };
        var body = Scroll(new Border { Child = groups, Padding = new(0, 0, 14, 4) });
        Grid.SetRow(foot, 1);
        g.Children.Add(body); g.Children.Add(foot);
        return g;
    }, 620, scroll: false);

    private static Flex Group(string name, params UIElement?[] all) => Column(10, [Kit.Head(name, 15), .. all]);
    /// <summary>Одно из нескольких: повторное нажатие снимает</summary>
    private static Wrap One(IReadOnlyList<CatalogFields.Choice> all, Func<string?> value, Action<string?> set) => Wrapped(8, 8, all.Select(c => Chip(() => c.Name, () => set(value() == c.Value ? null : c.Value), () => value() == c.Value)));
    /// <summary>Несколько из многих: меню закрылось бы после первого, поэтому варианты раскрываются здесь же</summary>
    private static Flex Many(string name, string empty, IReadOnlyList<CatalogFields.Choice> all, Func<IReadOnlyList<string>> on, Action<string> toggle) {
        var open = new State<bool>();
        string Picked() => string.Join(", ", all.Where(c => on().Contains(c.Value)).Select(c => c.Name));
        var face = Chip(() => Picked() is { Length: > 0 } p ? $"{name}: {p}" : empty, () => open.Value = !open.Value, () => on().Count > 0, tail: Ic.down);
        face.Bind(p => AutomationProperties.SetHelpText(p, open.Value ? L("Свернуть") : ""));
        return Column(10, face, Live(() => open.Value, o => o ? Wrapped(8, 8, all.Select(c => Chip(() => c.Name, () => toggle(c.Value), () => on().Contains(c.Value)))) : null));
    }
    private static Press Edge(Catalog m, bool from) {
        (int, string)[] all = [.. Enumerable.Range(1900, DateTime.Now.Year - 1899).Reverse().Select(y => (y, $"{y}"))];
        return FilterMenu(from ? L("С") : L("По"), () => all, () => from ? m.Filter.Years?.From : m.Filter.Years?.To, from ? L("С\u00A0любого") : L("По\u00A0любой"), v => {
            var y = m.Filter.Years ?? new();
            y = from ? y with { From = v } : y with { To = v };
            // Края не перекрещиваются: второй идёт за первым
            if (y.From > y.To) y = new(v, v);
            m.Filter = m.Filter with { Years = y == new YearSpan() ? null : y };
        });
    }
}
