using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;

namespace DalyCinema.Ui;

/// <summary>Что умеет место, где стоят блоки. На странице тайтла — только открыть страницу плагина</summary>
sealed class PluginHost {
    /// <summary>Открыть ещё одну страницу плагина</summary>
    public required Action<string> Go { get; init; }
    /// <summary>Сменить место на этой же</summary>
    public Action<PluginPlace> Turn { get; init; } = _ => { };
    public Action<string, JsonObject> Send { get; init; } = (_, _) => { };
    public Func<bool> Busy { get; init; } = () => false;
    /// <summary>Человек сейчас что-то пишет</summary>
    public bool Typing { get; set; }
}

/// <summary>Блоки плагина родными средствами: он присылает данные, рисует приложение</summary>
static class PluginBlocks {
    private const double Wide = 700;

    /// <summary>
    /// Блок и который он среди таких же. То, что меняется на каждой странице, — набранное в поиске, выбранная вкладка, номер страницы — из сравнения убрано:
    /// иначе блок строился бы заново прямо под руками и терял фокус
    /// </summary>
    private sealed record Cell(string Kind, int At, PluginBlock Look);
    private static IEnumerable<Cell> Cells(IEnumerable<PluginBlock> all) {
        var met = new Dictionary<string, int>();
        foreach (var b in all) {
            var kind = b.GetType().Name;
            if (b is PluginBlock.Unknown) continue;
            var at = met[kind] = met.GetValueOrDefault(kind, -1) + 1;
            yield return new(kind, at, b switch {
                PluginBlock.Search s => s with { Value = "" }, PluginBlock.Tabs t => t with { Current = "" }, PluginBlock.Pager p => p with { Page = 0, Pages = 0, Q = "" }, _ => b,
            });
        }
    }

    /// <summary>`side` — поля слева и справа: полка листается до края экрана, поэтому они у каждого блока свои</summary>
    public static UIElement Make(Func<IReadOnlyList<PluginBlock>> blocks, Func<double> side, PluginHost host) {
        // Блок строится один раз, а его меняющееся читается отсюда. Пропал — остаётся последнее: строка сейчас уйдёт
        Func<T> Now<T>(Cell c) where T : PluginBlock { var last = (T)c.Look; return () => last = blocks().OfType<T>().ElementAtOrDefault(c.At) ?? last; }
        T Sided<T>(T e) where T : FrameworkElement => e.Bind(x => x.Margin = new(side(), 0, side(), 0));
        void Push(PluginPress p) {
            void Go() => host.Send(p.Path, []);
            if (p.Confirm == null) Go(); else Ask(p.Confirm, null, new Item(p.Label, Go) { Danger = p.Icon == "trash" });
        }
        UIElement One(Cell c) => c.Look switch {
            PluginBlock.Cards b => Column(8, b.Title == null ? null : Sided(Head(b.Title, 19)), Lazy.Strip(() => b.Items, x => x.Id, x => PosterCard(x), Metrics.Poster * 1.5, pad: side)),
            PluginBlock.Heading b => Sided(Head(b.Value, 19)),
            PluginBlock.Text b => Sided(Rows.Narrow(Prose(b.Value), Wide)),
            PluginBlock.Divider => Sided((FrameworkElement)Hair()),
            PluginBlock.Stats b => Sided(new Evenly { Least = 150, Gap = 20, Under = 18 }.Also(g => { foreach (var x in b.Items) g.Children.Add(Column(3, Txt(x.Value, 26, Weight.Semi, lines: 1, digits: true), Txt(Format.Join(" · ", x.Label, x.Note) ?? "", 13, color: Ink.Text3))); })),
            PluginBlock.Table b => Sided(Sideways(new Ledger(b.Columns, b.Rows))),
            PluginBlock.Lines b => Sided(Column(0, b.Items.Select(x => Line(x, host, Push)))),
            PluginBlock.Button b => Sided(Box(GhostButton(b.Press.Label, () => Push(b.Press)).Wait(host.Busy))),
            PluginBlock.Chart b => Sided(Rows.Narrow(Column(14, Head(b.Title, 19), new Bars(b)), Wide)),
            PluginBlock.Image b => Sided(Shot(b.Url, b.Note)),
            PluginBlock.Progress b => Sided(Rows.Narrow(Column(8, Row(12, Txt(b.Label, 15).Grow(), Txt(b.Note ?? $"{PluginText.Number(b.Value)} / {PluginText.Number(b.Max)}", 15, color: Ink.Text3, digits: true)), ProgressLine(b.Max > 0 ? b.Value / b.Max : 0)), Wide)),
            PluginBlock.Tabs => Sided(Tabs(Now<PluginBlock.Tabs>(c), host)),
            PluginBlock.Search b => Sided(Rows.Narrow(Search(b, Now<PluginBlock.Search>(c), host), 420)),
            PluginBlock.Pager => Sided(Pager(Now<PluginBlock.Pager>(c), host)),
            PluginBlock.Form b => Sided(Rows.Narrow(Form(b, host), 520)),
            _ => new Grid(),
        };
        var list = Each(() => Cells(blocks()), c => (c.Kind, c.At), One, 24);
        // Пока человек пишет, страница сама не обновляется: набранное не должно пропасть
        list.GotFocus += (_, e) => host.Typing = e.OriginalSource is TextBox or PasswordBox;
        list.LostFocus += (_, _) => host.Typing = false;
        return list;
    }

    private static TextBlock Prose(string text) {
        var t = Txt("", 15, color: Ink.Text2, line: 1.5);
        t.IsTextSelectionEnabled = true;
        foreach (var p in PluginText.Pieces(text)) {
            var run = new Run { Text = p.Text };
            if (p.Bold) { run.FontWeight = Weight.Semi; run.FontFamily = Weight.Face(Weight.Semi); run.Foreground = Ink.Text1; }
            if (p.Code) run.FontFamily = new FontFamily("Consolas");
            if (p.Slant) run.FontStyle = Windows.UI.Text.FontStyle.Italic;
            if (p.Gone) run.TextDecorations = Windows.UI.Text.TextDecorations.Strikethrough;
            if (p.Link is not { } url) { t.Inlines.Add(run); continue; }
            run.Foreground = Ink.Text1;
            var link = new Hyperlink { Foreground = Ink.Text1 };
            link.Inlines.Add(run);
            link.Click += (_, _) => OpenPage(url);
            t.Inlines.Add(link);
        }
        return t;
    }

    private static UIElement Line(PluginLine x, PluginHost host, Action<PluginPress> push) {
        var words = Column(3, Txt(x.Title, 15, Weight.Medium), x.Note == null ? null : Txt(x.Note, 13, color: Ink.Text3));
        var url = x.Path == null ? PluginParts.SafeLink(x.Link) : null;
        FrameworkElement line = x.Path == null && url == null ? words.Mid().Margin(0, 10, 0, 10)
            : new Press(() => { if (x.Path is { } path) host.Go(path); else OpenPage(url?.AbsoluteUri); }, Row(12, words.Grow(), Sign(url == null ? Ic.right : Ic.external, 14, Ink.Text4)).Mid()) { MinHeight = 56, Padding = Pads(12, 8), Margin = new(-12, 0, -12, 0), Label = x.Note == null ? x.Title : $"{x.Title}, {x.Note}" };
        return Column(0, Row(16, [line.Grow(), .. (x.Buttons ?? []).Select(p => p.Icon == null
            ? TextButton(p.Label, () => push(p)).Also(b => { b.Margin = new(0); b.Label = $"{p.Label}: {x.Title}"; }).When(() => !host.Busy())
            : SignButton(PluginParts.Symbol(p.Icon), $"{p.Label}: {x.Title}", () => push(p)).When(() => !host.Busy()))]).Least(height: 56), Hair());
    }

    /// <summary>Картинка целиком, в своих пропорциях. Только с нашего сервера: чужой сайт о человеке знать не должен</summary>
    private static Flex Shot(string path, string? note) {
        var place = Plate(null, Ink.Ink2, 10).Size(height: 200);
        if (path.StartsWith('/') && !path.StartsWith("//") && App.Now.Model.Api?.Image(path, 1280) is { } url) Launch(async ct => {
            var b = await Pictures.Get(url, ct);
            if (ct.IsCancellationRequested) return;
            if (b == null || b.PixelWidth == 0) { place.Visibility = Visibility.Collapsed; return; }
            var k = Math.Min(1, Math.Min(Wide / b.PixelWidth, 460.0 / b.PixelHeight));
            place.Height = double.NaN; place.Background = null;
            place.Child = new Image { Source = b, Stretch = Stretch.Uniform, MaxWidth = b.PixelWidth * k, MaxHeight = b.PixelHeight * k, HorizontalAlignment = HorizontalAlignment.Left }.FadeIn().Named(note ?? L("Картинка"));
        }); else place.Visibility = Visibility.Collapsed;
        return Column(8, Rows.Narrow(place, Wide), note == null ? null : Txt(note, 13, color: Ink.Text3));
    }

    // То, чем страницу листают

    private static Wrap Tabs(Func<PluginBlock.Tabs> now, PluginHost host) => Wrapped(6, 6, Quiet(now).Items.Select(t => Chip(() => t.Title, () => { if (now().Current != t.Path) host.Turn(new(t.Path)); }, () => now().Current == t.Path)));
    private static FrameworkElement Search(PluginBlock.Search b, Func<PluginBlock.Search> now, PluginHost host) {
        var text = new State<string>(Quiet(now).Value);
        // Ответ на поиск приходит, когда человек уже пишет дальше: его слова важнее
        Effect(() => now().Value, v => { if (!host.Typing) text.Value = v; }, first: false);
        return Field(text, b.Label ?? L("Поиск"), limit: 200, plain: true, icon: Ic.search, done: () => host.Turn(new(b.Path, text.Value.Trim())));
    }
    private static Flex Pager(Func<PluginBlock.Pager> now, PluginHost host) {
        void Turn(int way) { var b = now(); if (b.Page + way >= 1 && b.Page + way <= b.Pages) host.Turn(new(b.Path, b.Q, b.Page + way)); }
        // На краю кнопка гаснет, но не выключается: выключенная роняет фокус
        Press Arrow(string icon, string label, int way) => SignButton(icon, label, () => Turn(way), 18).Bind(p => { var b = now(); p.Opacity = b.Page + way >= 1 && b.Page + way <= b.Pages ? 1 : 0.34; });
        return Row(8, Arrow(Ic.left, L("Назад"), -1).Margin(left: -11), Txt(() => L("%@ из\u00A0%@", now().Page, now().Pages), 14, color: Ink.Text2, digits: true), Arrow(Ic.right, L("Дальше"), 1));
    }
    /// <summary>То, что шире экрана, листается вбок. Колесо мыши листает страницу, с Shift — само содержимое, как у полок</summary>
    private static ScrollView Sideways(UIElement e) {
        var v = new ScrollView { Content = e, ContentOrientation = ScrollingContentOrientation.Horizontal, HorizontalScrollBarVisibility = ScrollingScrollBarVisibility.Auto, VerticalScrollBarVisibility = ScrollingScrollBarVisibility.Hidden, VerticalScrollMode = ScrollingScrollMode.Disabled, IgnoredInputKinds = ScrollingInputKinds.MouseWheel, IsTabStop = false };
        // Стрелками листают, только когда есть куда
        void Reach() => v.IsTabStop = v.ScrollableWidth > 1;
        v.ExtentChanged += (_, _) => Reach(); v.SizeChanged += (_, _) => Reach();
        v.PointerWheelChanged += (_, a) => {
            var p = a.GetCurrentPoint(v).Properties;
            if (!p.IsHorizontalMouseWheel && !a.KeyModifiers.HasFlag(Windows.System.VirtualKeyModifiers.Shift)) return;
            a.Handled = true;
            v.ScrollBy(p.IsHorizontalMouseWheel ? p.MouseWheelDelta : -p.MouseWheelDelta, 0, new ScrollingScrollOptions(ScrollingAnimationMode.Disabled));
        };
        return v;
    }

    // Поля

    private static Flex Form(PluginBlock.Form b, PluginHost host) {
        var form = new State<PluginForm>(new([.. b.Fields]));
        return Column(18, Fields(form), PlayButton(b.Submit, () => host.Send(b.Path, form.Value.All)).Wait(host.Busy).When(() => host.Busy() || form.Value.Shown.All(f => form.Value.Issue(f) == null)));
    }
    /// <summary>Поля, как их описал плагин. `kept` — секреты, которые уже сохранены: сервер их не показывает</summary>
    public static Flex Fields(State<PluginForm> form, Func<IReadOnlyList<string>>? kept = null) => Each(() => form.Value.Shown, f => f.Key, f => {
        string Now() => form.Value.Values.GetValueOrDefault(f.Key)?.Shown ?? "";
        // Пустое не ругаем: до него ещё не дошли
        return Column(6, One(form, f, Now, () => kept?.Invoke().Contains(f.Key) == true), Live(() => Now().Length > 0 && form.Value.Issue(f, kept?.Invoke()) is { } wrong ? Txt(wrong, 13, color: Ink.Danger) : null));
    }, 18);
    private static UIElement One(State<PluginForm> form, PluginSetting f, Func<string> now, Func<bool> kept) {
        void Put(PluginValue v) => form.Value = form.Value.Put(f.Key, v);
        IReadOnlyList<PluginSetting.Option> options = f.Options ?? [];
        switch (f.Kind) {
            case "switch": return Toggle(f.Label, () => now() == "true", on => Put(new PluginValue.Flag(on)), f.Note);
            case "choice" when f.Many == true:
                IReadOnlyList<string> Picked() => (form.Value.Values.GetValueOrDefault(f.Key) as PluginValue.Many)?.Value ?? [];
                return Column(0, [FieldLabel(f.Label), .. options.Select(o => Toggle(o.Label, () => Picked().Contains(o.Value), on => Put(new PluginValue.Many(Picked().Where(x => x != o.Value).Concat(on ? [o.Value] : []).ToLossy())))), f.Note == null ? null : FormNote(f.Note)]);
            case "choice":
                return Pick(f.Label, now, [.. Quiet(now).Length == 0 ? [("", L("Не выбрано"))] : Array.Empty<(string, string)>(), .. options.Select(o => (o.Value, o.Label))], v => Put(new PluginValue.Text(v)), f.Note);
        }
        var (secret, many) = (f.Kind == "secret", f.Kind is "list" or "text-long");
        var hint = f.Default?.Shown is { Length: > 0 } d ? d : f.Note;
        // Значение по умолчанию — подсказка в пустом поле, а пояснение тогда стоит под ним
        var text = new State<string>(Quiet(now));
        Effect(() => text.Value, v => { if (now() != v) Put(new PluginValue.Text(v)); }, first: false);
        Effect(now, v => text.Value = v, first: false);
        // Секрет сохранился — поле пустеет, и подсказка говорит, что он на месте
        return Column(6, secret ? Live(kept, saved => Rows.Labeled(f.Label, text, saved ? L("Сохранён, можно заменить") : null, true)) : Rows.Labeled(f.Label, text, hint, limit: many ? 20_000 : 4000, lines: many ? 5 : 1), f.Note == null || !secret && f.Note == hint ? null : Txt(f.Note, 13, color: Ink.Text3));
    }
}

/// <summary>Одинаковые столбцы не уже `Least`: сколько поместилось, столько и есть</summary>
sealed partial class Evenly : Panel {
    public double Least { get; init; }
    public double Gap { get; init; }
    public double Under { get; init; }
    private (int n, double w) Fit(double width) { var n = double.IsInfinity(width) ? Math.Max(1, Children.Count) : Math.Max(1, (int)((width + Gap) / (Least + Gap))); return (n, double.IsInfinity(width) ? Least : Math.Max(0, (width - Gap * (n - 1)) / n)); }
    private static double Tall(IEnumerable<UIElement> line) => line.Max(c => c.DesiredSize.Height);
    protected override Windows.Foundation.Size MeasureOverride(Windows.Foundation.Size room) {
        var (n, w) = Fit(room.Width);
        foreach (var c in Children) c.Measure(new(w, double.PositiveInfinity));
        var lines = Children.Chunk(n).ToList();
        return new(n * w + Gap * (n - 1), lines.Sum(Tall) + Under * Math.Max(0, lines.Count - 1));
    }
    protected override Windows.Foundation.Size ArrangeOverride(Windows.Foundation.Size size) {
        var (n, w) = Fit(size.Width);
        double y = 0;
        foreach (var line in Children.Chunk(n)) {
            var h = Tall(line);
            for (var i = 0; i < line.Length; i++) line[i].Arrange(new(i * (w + Gap), y, w, h));
            y += h + Under;
        }
        return size;
    }
}

/// <summary>Таблица: ширину столбцу задаёт самая длинная ячейка, но не больше 220 точек</summary>
sealed partial class Ledger : Panel {
    private const double Gap = 24, Air = 10, Most = 220;
    private readonly int n, count;
    public Ledger(IReadOnlyList<string> columns, IReadOnlyList<Lossy<string>> rows) {
        (n, count) = (columns.Count, rows.Count + 1);
        foreach (var c in columns) Children.Add(Txt(c, 14, color: Ink.Text3));
        foreach (var r in rows) for (var x = 0; x < n; x++) Children.Add(Txt(x < r.Count ? r[x] : "", 14, digits: true));
        foreach (var _ in rows) Children.Add(Hair());
    }
    private UIElement Cell(int y, int x) => Children[y * n + x];
    private double[] Widths => [.. Enumerable.Range(0, n).Select(x => Enumerable.Range(0, count).Max(y => Cell(y, x).DesiredSize.Width))];
    private double Height0(int y) => n == 0 ? 0 : Enumerable.Range(0, n).Max(x => Cell(y, x).DesiredSize.Height) + Air * 2;
    protected override Windows.Foundation.Size MeasureOverride(Windows.Foundation.Size room) {
        for (var i = 0; i < n * count; i++) Children[i].Measure(new(Most, double.PositiveInfinity));
        var width = Widths.Sum() + Gap * Math.Max(0, n - 1);
        for (var i = n * count; i < Children.Count; i++) Children[i].Measure(new(width, 1));
        return new(width, Enumerable.Range(0, count).Sum(Height0));
    }
    protected override Windows.Foundation.Size ArrangeOverride(Windows.Foundation.Size size) {
        var wide = Widths;
        double y = 0;
        for (var line = 0; line < count; line++) {
            var h = Height0(line);
            if (line > 0) Children[n * count + line - 1].Arrange(new(0, y, size.Width, 1));
            double x = 0;
            for (var c = 0; c < n; c++) { Cell(line, c).Arrange(new(x, y + Air, wide[c], h - Air * 2)); x += wide[c] + Gap; }
            y += h;
        }
        return size;
    }
}

/// <summary>Столбцы: ряд значений один, поэтому и цвет один — спокойный; янтарь остаётся прогрессу</summary>
sealed partial class Bars : Panel {
    private const double High = 170;
    private readonly IReadOnlyList<PluginPoint> points;
    private readonly double step; private readonly int marks;
    private readonly List<TextBlock> names = [], labels = [];
    private readonly List<UIElement> lines = [], bars = [];
    public Bars(PluginBlock.Chart b) {
        points = [.. b.Points.Select(p => p with { Value = double.IsFinite(p.Value) ? p.Value : 0 })];
        var max = points.Count == 0 ? 0 : points.Max(p => p.Value);
        step = PluginText.Step(max);
        marks = Math.Max(1, (int)Math.Ceiling(max / step));
        string Said(double v) => Format.Join("\u00A0", PluginText.Number(v), b.Unit)!;
        for (var i = 0; i <= marks; i++) { lines.Add(Hair()); names.Add(Txt(i == marks ? Said(i * step) : PluginText.Number(i * step), 11, color: Ink.Text3, lines: 1, digits: true)); }
        // Непрозрачный: сквозь столбец не должны просвечивать отметки
        foreach (var p in points) { bars.Add(new Border { Background = Ink.Hex(0x888784), CornerRadius = new(4, 4, 0, 0) }.Tip($"{p.Label}: {Said(p.Value)}")); labels.Add(Txt(p.Label, 11, color: Ink.Text3, lines: 1)); }
        foreach (var e in lines.Concat(names).Concat(bars).Concat(labels)) Children.Add(e.Mute());
        this.Named($"{b.Title}. {string.Join(", ", points.Select(p => $"{p.Label} {Said(p.Value)}"))}");
    }
    protected override Microsoft.UI.Xaml.Automation.Peers.AutomationPeer OnCreateAutomationPeer() => new Voice(this);
    /// <summary>Панель для чтения с экрана пуста, а здесь — рисунок со словами</summary>
    private sealed partial class Voice(Bars owner) : Microsoft.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer(owner) {
        protected override Microsoft.UI.Xaml.Automation.Peers.AutomationControlType GetAutomationControlTypeCore() => Microsoft.UI.Xaml.Automation.Peers.AutomationControlType.Image;
        protected override bool IsControlElementCore() => true;
        protected override bool IsContentElementCore() => true;
    }
    protected override Windows.Foundation.Size MeasureOverride(Windows.Foundation.Size room) {
        foreach (var c in Children) c.Measure(new(double.PositiveInfinity, double.PositiveInfinity));
        return new(double.IsInfinity(room.Width) ? 520 : room.Width, High);
    }
    protected override Windows.Foundation.Size ArrangeOverride(Windows.Foundation.Size size) {
        double left = names.Max(t => t.DesiredSize.Width) + 8, line = names[0].DesiredSize.Height, top = line / 2, bottom = size.Height - line - 6;
        double Y(double v) => bottom - (bottom - top) * v / (marks * step);
        for (var i = 0; i <= marks; i++) {
            var y = Y(i * step);
            lines[i].Arrange(new(left, y, Math.Max(0, size.Width - left), 1));
            names[i].Arrange(new(left - 8 - names[i].DesiredSize.Width, y - line / 2, names[i].DesiredSize.Width, line));
        }
        if (points.Count == 0) return size;
        var slot = Math.Max(0, size.Width - left) / points.Count;
        var wide = Math.Max(1, Math.Min(Math.Min(slot - 2, slot * 0.62), 44));
        // Подписи не налезают друг на друга: видна каждая вторая, третья…
        var every = slot <= 0 ? points.Count : Math.Max(1, (int)Math.Ceiling((labels.Max(t => t.DesiredSize.Width) + 6) / slot));
        for (var i = 0; i < points.Count; i++) {
            var (mid, y) = (left + slot * (i + 0.5), Y(Math.Max(0, points[i].Value)));
            bars[i].Arrange(new(mid - wide / 2, y, wide, Math.Max(0, bottom - y)));
            var w = labels[i].DesiredSize.Width;
            labels[i].Opacity = i % every == 0 ? 1 : 0;
            labels[i].Arrange(new(Math.Clamp(mid - w / 2, 0, Math.Max(0, size.Width - w)), size.Height - line, w, line));
        }
        return size;
    }
}
