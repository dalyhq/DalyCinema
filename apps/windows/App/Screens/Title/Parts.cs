using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Windows.Foundation;

namespace DalyCinema.Ui;

/// <summary>Отступ сверху — только когда внутри есть что показать: пустая часть страницы не оставляет после себя дыры</summary>
sealed partial class Under : Panel {
    private readonly double gap;
    public Under(UIElement inside, double gap) { this.gap = gap; Children.Add(inside); }
    protected override Size MeasureOverride(Size room) {
        Children[0].Measure(new(room.Width, Math.Max(0, room.Height - gap)));
        var d = Children[0].DesiredSize;
        return d.Height > 0 ? new(d.Width, d.Height + gap) : new(0, 0);
    }
    protected override Size ArrangeOverride(Size size) {
        var top = Children[0].DesiredSize.Height > 0 ? gap : 0;
        Children[0].Arrange(new Rect(0, top, size.Width, Math.Max(0, size.Height - top)));
        return size;
    }
}

/// <summary>Равные колонки не уже `least`: сколько поместилось. Строка высотой с самую длинную ячейку</summary>
sealed partial class Tiles : Panel {
    public double Least { get; init; }
    public double Gap { get; init; }
    public double Under { get; init; }
    private (int n, double w) Cells(double room) {
        if (double.IsInfinity(room)) return (Math.Max(1, Children.Count), Least);
        var n = (int)Math.Max(1, Math.Floor((room + Gap) / (Least + Gap)));
        return (n, Math.Max(0, (room - Gap * (n - 1)) / n));
    }
    private double Lay(double room, bool arrange) {
        var (n, w) = Cells(room);
        double y = 0;
        foreach (var line in Children.Chunk(n)) {
            var h = line.Max(c => c.DesiredSize.Height);
            if (arrange) for (var i = 0; i < line.Length; i++) line[i].Arrange(new Rect(i * (w + Gap), y, w, h));
            y += h + Under;
        }
        return Math.Max(0, y - Under);
    }
    protected override Size MeasureOverride(Size room) {
        var (n, w) = Cells(room.Width);
        foreach (var c in Children) c.Measure(new(w, double.PositiveInfinity));
        return new(double.IsInfinity(room.Width) ? n * (w + Gap) - Gap : room.Width, Lay(room.Width, false));
    }
    protected override Size ArrangeOverride(Size size) { Lay(size.Width, true); return size; }
}

/// <summary>Из чего сложена страница тайтла</summary>
static class TitleParts {
    /// <summary>Части друг под другом; у пустых нет и промежутка</summary>
    public static Flex Stacked(double gap, params IEnumerable<UIElement?> all) => Column(0, all.OfType<UIElement>().Select((e, i) => i == 0 ? e : new Under(e, gap)));
    /// <summary>Не шире `max` и вровень с левым краем: просто MaxWidth поставил бы посередине</summary>
    public static Grid Lane(UIElement e, double max) => new() { ColumnDefinitions = { new() { MaxWidth = max } }, Children = { e } };
    /// <summary>«**8,1** IMDb»: значение светлее и жирнее подписи</summary>
    public static TextBlock Rich(string strong, string rest, double size = 14, int lines = 0) {
        var t = Txt("", size, color: Ink.Text2, lines: lines, digits: true);
        t.Inlines.Add(new Run { Text = strong, FontWeight = Weight.Semi, FontFamily = Weight.Face(Weight.Semi), Foreground = Ink.Text1 });
        t.Inlines.Add(new Run { Text = rest });
        return t;
    }

    /// <summary>Самая полная из подписей, которая помещается в одну строку</summary>
    public static Grid Fitting(Func<IReadOnlyList<string>> texts, double size = 14) {
        var (room, probe) = (new State<double>(double.PositiveInfinity), Txt("", size, lines: 1));
        bool Fits(string s) { probe.Text = s; probe.Measure(new(double.PositiveInfinity, double.PositiveInfinity)); return probe.DesiredSize.Width <= room.Value + 0.5; }
        var g = Box(Txt(() => { var all = texts(); return all.FirstOrDefault(Fits) ?? all.LastOrDefault() ?? ""; }, size, color: Ink.Text2, lines: 1));
        g.SizeChanged += (_, e) => room.Value = e.NewSize.Width;
        return g;
    }

    /// <summary>Взять фокус, как только появится. Один раз: переставленное на другое место его уже не отнимает</summary>
    public static void Stand(this Control e, FocusState how = FocusState.Programmatic) {
        void Once(object _, RoutedEventArgs __) { e.Loaded -= Once; e.Focus(how); }
        e.Loaded += Once;
    }
    /// <summary>Кнопка, которая сменяется другой: стояла под фокусом — под ним и останется</summary>
    public static Grid Changing<K>(Func<K> key, Func<K, Press> make) {
        Press? now = null;
        return Live(key, k => {
            var stood = now?.FocusState ?? FocusState.Unfocused;
            var p = now = make(k);
            if (stood != FocusState.Unfocused) p.Stand(stood);
            return p;
        });
    }

    /// <summary>Действие рядом с главной кнопкой: в узком окне значок с подписью, в широком — один значок</summary>
    public static Press RowAction(Func<string> icon, Func<string> text, Action run, bool compact, Func<bool>? on = null, Func<string>? label = null) {
        Press p;
        if (!compact) p = SignButton(icon, label ?? text, run, on, side: 50, fill: Ink.Fill2);
        else {
            var (sign, word) = (Sign(Quiet(icon), 24).Center(), Txt("", 12, Weight.Medium, Ink.Text2, 1, middle: true));
            p = new Press(run, Column(5, sign, word).Mid()) { MinHeight = 60 };
            p.Bind(x => { sign.Icon = icon(); sign.Color = on?.Invoke() == true ? Ink.Amber : Ink.Text1; word.Text = text(); x.Label = (label ?? text)(); }).Grow();
        }
        return p.Bind(x => AutomationProperties.SetItemStatus(x, on?.Invoke() == true ? L("Выбрано") : ""));
    }

    /// <summary>До какой серии дошли любимые студии</summary>
    public static UIElement DubLines(TitleModel model) => Live(() => model.Value?.Dubs ?? [], all => {
        var lines = all.Take(3).Where(d => d.Text != null).ToList();
        return lines.Count == 0 ? null : Column(6, lines.Select(d => Row(9, Sign(Ic.mic, 16, Ink.Text3).Top().Margin(top: 2), Rich(d.Studio, $"{Format.Nb}— {d.Text}").Grow())));
    });

    /// <summary>Язык посреди фразы: по-английски он и там с большой буквы</summary>
    public static string Inside(this string s) => Lang.Code == "en" ? s : s.ToLower(Lang.Culture);
}
