using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

/// <summary>Строки, которых нет в общем наборе: дело с ожиданием, строка со значком плагина, поле с подписью</summary>
static class Rows {
    // Как у строк настроек: подсветка под курсором выходит за края, а текст стоит вровень
    private const double Out = 12;
    private static Press Wide(Action run, UIElement inside, double height) => new(run, inside) { MinHeight = height, Padding = Pads(Out, 7), Margin = new(-Out, 0, -Out, 0) };

    /// <summary>Дело строкой, без стрелки. Пока идёт — слово меняется на месте и крутится кружок: строка и фокус остаются</summary>
    public static Flex Deed(Func<string> name, Action run, Func<bool>? busy = null, bool danger = false) {
        var ring = Spin(16);
        var p = Wide(run, Row(16, Txt(name, 15, color: danger ? Ink.Danger : Ink.Text1).Grow(), ring).Mid(), 50);
        return Column(0, p.Bind(x => { var b = busy?.Invoke() == true; x.Label = name(); x.Busy = b; ring.IsActive = b; ring.Visibility = b ? Visibility.Visible : Visibility.Collapsed; }), Hair());
    }
    public static Flex Deed(string name, Action run, Func<bool>? busy = null, bool danger = false) => Deed(() => name, run, busy, danger);

    /// <summary>Строка со своей картинкой слева; `end` — перед стрелкой</summary>
    public static Flex Faced(UIElement face, string name, string? sub, Action run, UIElement? end = null, double height = 58) => Column(0,
        Wide(run, Row(14, face, Column(2, Txt(name, 15), sub == null ? null : Txt(sub, 13, color: Ink.Text3)).Grow(), end, Sign(Ic.right, 13, Ink.Text4)).Mid(), height).Also(p => p.Label = sub == null ? name : $"{name}, {sub}"),
        Hair(50));

    /// <summary>Строка, которую только читают; `end` — действие справа</summary>
    public static Flex Fact(string name, string? sub, UIElement? end = null, UIElement? start = null) => Column(0,
        Row(16, start, Column(2, Txt(name, 15), sub == null ? null : Txt(sub, 13, color: Ink.Text3)).Grow(), end).Least(height: 40).Also(r => r.Margin = new(0, 7, 0, 7)), Hair(start == null ? 0 : 37));

    /// <summary>Поле с подписью над ним: что вводить, видно и когда поле уже заполнено</summary>
    public static Flex Labeled(string label, State<string> text, string? hint = null, bool secret = false, int limit = 4000, int lines = 1, Action? done = null, bool focus = false) =>
        Column(6, FieldLabel(label).Mute(), Field(text, label, hint ?? " ", limit, lines, secret, plain: true, done: done, focus: focus));

    /// <summary>Не шире стольких точек и у левого края: растянутое с MaxWidth само встало бы посередине</summary>
    public static Grid Narrow(UIElement e, double width) {
        var g = new Grid { ColumnDefinitions = { new() { Width = new(1000, GridUnitType.Star), MaxWidth = width }, new() { Width = new(1, GridUnitType.Star) } } };
        g.Children.Add(e);
        return g;
    }

    /// <summary>Который раз экран перед человеком: ключ загрузки, чтобы, вернувшись, увидеть свежее</summary>
    public static State<int> Visits() {
        var (place, n) = (Here<Place>(), new State<int>());
        Effect(() => place.Shown, on => { if (on) n.Value++; });
        return n;
    }
}
