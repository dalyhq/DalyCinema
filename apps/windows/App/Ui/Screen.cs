using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace DalyCinema.Ui;

static partial class Kit {
    /// <summary>
    /// Экран: шапка со стрелкой назад и прокрутка. `content` — столбец; поля по бокам он ставит сам через `Side(…)`, а при `column` они уже есть, строки не шире этого и стоят посередине.
    /// `under` — кадр заходит под шапку, она темнеет, когда его прокрутили. `end` — долистали почти до низа.
    /// </summary>
    public static Grid Screen(string title, Func<UIElement> content, Func<UIElement?>? actions = null, UIElement? lead = null, double column = 0, bool under = false, Action? end = null) => Screen(() => title, content, actions, lead, column, under, end);
    public static Grid Screen(Func<string> title, Func<UIElement> content, Func<UIElement?>? actions = null, UIElement? lead = null, double column = 0, bool under = false, Action? end = null) {
        var space = Here<Space>();
        var scrolled = new State<bool>();
        var body = new Border { Child = content() }.Bind(b => b.Padding = column > 0 ? new(space.Pad, under ? 0 : Metrics.Top + 4, space.Pad, 56) : new(0, under ? 0 : Metrics.Top + 4, 0, 56));
        // Узкая колонка — посередине окна, как на планшете и на Mac: у левого края справа оставалась пустая половина
        var s = Scroll(column > 0 ? new Amid { Children = { body } }.Bind(a => a.Most = column + space.Pad * 2) : body);
        var owner = Owner.Now;
        s.ViewChanged += (_, _) => {
            scrolled.Value = s.VerticalOffset > (under ? Math.Max(200, space.Height * 0.45) : 4);
            if (end != null && s.VerticalOffset > s.ScrollableHeight - 900) owner?.Do(end);
        };
        return Box(Plate(null, Ink.Night), s, TopBar(() => under && !scrolled.Value ? "" : title(), actions, lead, () => under && !scrolled.Value));
    }
    /// <summary>Шапка сама по себе — для экранов со своей прокруткой. Верхние точки — полоса окна: там только его кнопки</summary>
    public static FrameworkElement TopBar(Func<string> title, Func<UIElement?>? actions = null, UIElement? lead = null, Func<bool>? clear = null) {
        var (space, place, stack) = (Here<Space>(), Here<Place>(), Here<Stack>());
        var row = Row(8, lead ?? (place.Deep ? SignButton(Ic.back, L("Назад"), () => stack.Back()).Margin(left: -10) : null), Head("", place.Deep ? 19 : 26, place.Deep ? Weight.Semi : Weight.Bold, 1).Bind(t => t.Text = title()).Grow(), actions?.Invoke());
        return new Border { Child = row, Height = Metrics.Top, VerticalAlignment = VerticalAlignment.Top }.Bind(b => { b.Padding = new(space.Pad, Metrics.Cap, space.Pad, 0); b.Background = clear?.Invoke() == true ? null : Ink.Of(Ink.Black(0.94)); });
    }
    /// <summary>Поля экрана слева и справа</summary>
    public static T Side<T>(this T e, double top = 0, double bottom = 0) where T : FrameworkElement { var s = Here<Space>(); return e.Bind(x => x.Margin = new(s.Pad, top, s.Pad, bottom)); }

    public static UIElement LoadingView(double height = 320) => Box(Spin().Center().Mid()).Least(height: height);
    public static FrameworkElement MessageView(string icon, string title, string? text = null, string? action = null, Action? run = null, double height = 320) =>
        Box(Column(12, Sign(icon, 40, Ink.Text3).Center(), Txt(title, 19, Weight.Semi, middle: true), text == null ? null : Txt(text, 15, color: Ink.Text2, middle: true),
            action == null ? null : GhostButton(action, run ?? (() => { }), compact: true).Center().Margin(top: 8)).Max(440).Center().Mid()).Least(height: height);
    public static FrameworkElement FailView(string error, Action retry) => MessageView(Ic.noConnection, L("Не загрузилось"), error, L("Повторить"), retry);

    /// <summary>Содержимое, ожидание или ошибка с повтором. `content` строится заново на каждый новый ответ</summary>
    public static Grid Loadable<T>(Loader<T> loader, Func<T, UIElement?> content, Action? retry = null) where T : class => Live(() => {
        if (loader.Value is { } v) return content(v);
        return loader.Error is { } e ? FailView(e, retry ?? loader.Again) : LoadingView();
    });

    /// <summary>Затемнение кадра под текст: только к чёрному</summary>
    /// <summary>`close` — окно средней ширины: текст занимает почти весь кадр, и тень тянется за ним</summary>
    public static Grid Scrim(bool side = true, bool close = false) {
        static LinearGradientBrush Fall(bool down, params (double at, double black)[] all) {
            var b = new LinearGradientBrush { StartPoint = new(0, 0), EndPoint = down ? new(0, 1) : new(1, 0) };
            foreach (var (at, black) in all) b.GradientStops.Add(new GradientStop { Offset = at, Color = Ink.Black(black) });
            return b;
        }
        var g = Box(new Border { Background = Fall(true, (0.22, 0), (0.5, 0.4), (0.76, 0.84), (1, 1)) }, side ? new Border { Background = close ? Fall(false, (0, 0.8), (0.62, 0.62), (1, 0.1)) : Fall(false, (0, 0.8), (0.38, 0.4), (0.66, 0)) } : null);
        g.IsHitTestVisible = false;
        return g;
    }
}
