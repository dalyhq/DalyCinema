using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace DalyCinema.Ui;

static partial class Kit {
    public static Grid ProgressLine(double value) {
        var g = new Grid { Height = 3, ColumnDefinitions = { new() { Width = new(Math.Clamp(value, 0.02, 1), GridUnitType.Star) }, new() { Width = new(1 - Math.Clamp(value, 0.02, 1), GridUnitType.Star) } } };
        var back = Plate(null, Ink.Of(Ink.White(0.24)), 1.5); Grid.SetColumnSpan(back, 2);
        g.Children.Add(back); g.Children.Add(Plate(null, Ink.Amber, 1.5));
        return g;
    }

    /// <summary>Подпись под карточкой: одна строка названия и одна — подробностей. Высота всегда `CardTextHeight`: ряды стоят ровно</summary>
    public static Flex CardText(string title, string? sub, DubMark? dub = null) => Column(1, Txt(title, 14, Weight.Medium, lines: 1),
        dub != null ? Row(0, sub == null ? null : Txt($"{sub} · ", 12, color: Ink.Text3, lines: 1), Sign(dub.Here ? Ic.micFill : Ic.mic, 12, Ink.Text3).Margin(right: 3), Txt(dub.Studio, 12, color: Ink.Text3, lines: 1))
        : Txt(sub ?? "", 12, color: Ink.Text3, lines: 1));
    public const double CardTextHeight = 48;

    /// <summary>
    /// Карточка: картинка и подпись — одна кнопка. `width = null` — по ширине ячейки сетки. `glance` — что развернуть, когда курсор задержится;
    /// `more` — меню правой кнопки. `overlay` — поверх картинки.
    /// </summary>
    public static Press MediaCard(string? image, double? width, double aspect, string title, string? sub, Action open, string? label = null, DubMark? dub = null, Func<bool>? veiled = null, Func<GlanceItem>? glance = null, Action<FrameworkElement, Windows.Foundation.Point?>? more = null, params UIElement?[] overlay) {
        var art = Box([Picture(image, width ?? 240, radius: Metrics.Radius, veiled: veiled), .. overlay]);
        // Под курсором кадр чуть светлеет: видно, что нажимается именно он
        var light = Plate(null, Ink.Of(Ink.White(0.06)), Metrics.Radius).Also(b => b.IsHitTestVisible = false);
        art.Children.Add(light);
        if (width is { } w) art.Size(w, Math.Round(w / aspect)); else art.SizeChanged += (_, e) => { var h = Math.Round(e.NewSize.Width / aspect); if (Math.Abs(art.Height - h) > 0.5 || double.IsNaN(art.Height)) art.Height = h; };
        var p = new Press(open, Column(8, art, CardText(title, sub, dub)).Top()) { Lit = Lit.None, Radius = Metrics.Radius, Label = label ?? Format.Join(", ", title, sub), More = more, VerticalAlignment = VerticalAlignment.Top };
        if (width is { } n) { p.Width = n; p.HorizontalAlignment = HorizontalAlignment.Left; }
        light.ShowIf(() => p.Over);
        if (glance != null) GlanceHover.Attach(p, art, glance);
        return p;
    }

    /// <summary>Отметка в углу карточки: просмотрено, есть на сервере</summary>
    public static UIElement CornerMark(string icon) => Plate(Sign(icon, 20, Ink.Snow), Ink.Of(Ink.Black(0.6)), 10).Size(20, 20).Right().Top().Margin(top: 7, right: 7);

    /// <summary>`still` — кадром 16:9, иначе постером. `width = null` — по ячейке сетки. `remove` — «Убрать отсюда» в меню</summary>
    public static Press PosterCard(TitleCard card, double? width = Metrics.Poster, bool still = false, Action? remove = null) {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        var dub = card.Dub?.Shown(app.Me?.Features);
        return MediaCard(still ? card.Backdrop ?? card.Poster : card.Poster ?? card.Backdrop, width, still ? 16.0 / 9 : 2.0 / 3, card.Title, dub == null ? Format.Short(card) : card.Year?.ToString(), () => stack.Open(new Route.Title(card.Id, card)),
            dub == null ? null : $"{card.Title}, {Format.Short(card)}, {dub.Label}", dub, null, () => new GlanceItem(card) { Remove = remove }, (e, at) => GlanceMenu.Show(e, new GlanceItem(card) { Remove = remove }, at),
            card.Watched ? CornerMark(Ic.checkCircleFill) : null);
    }

    // Полки

    /// <summary>Заголовок полки. `all` — «Все» справа</summary>
    public static Flex ShelfHeader(string title, string? reason = null, Action? all = null, UIElement? extra = null) => Row(12, Column(1, Head(title, 19), reason == null ? null : Txt(reason, 13, color: Ink.Text3)).Grow(), extra,
        all == null ? null : TextButton(L("Все"), all, quiet: true).Also(p => { p.Label = L("%@: показать все", title); p.Margin = new(0, 0, -10, 0); })).Side();
    /// <summary>Полка целиком: заголовок и ряд. `row` — обычно Lazy.Strip</summary>
    public static Flex ShelfView(string title, UIElement row, string? reason = null, Action? all = null, UIElement? extra = null) => Column(8, ShelfHeader(title, reason, all, extra), row);

    /// <summary>Сетка постеров по ширине экрана</summary>
    public static ItemsRepeater Posters<T, K>(Func<IEnumerable<T>> items, Func<T, K> key, Func<T, UIElement> card, bool still = false, Action? end = null) where T : notnull where K : notnull =>
        Lazy.Grid(items, key, card, still ? 260 : 156, still ? 16.0 / 9 : 2.0 / 3, CardTextHeight, end: end);

    // Сведения строкой

    public static Flex Rating(double value, double size = 14, Brush? color = null) => Row(4, Sign(Ic.starFill, size - 2, color ?? Ink.Text2), Txt(Format.Rating(value), size, color: color ?? Ink.Text2, lines: 1)).Named(L("Оценка %@", Format.Rating(value)));
    /// <summary>«★ 8,1 · 2025 · 2 сезона · Драма»</summary>
    public static Flex MetaLine(TitleCard card, int genres = 2, double size = 14) => Row(8, card.Rating is { } r and > 0 ? Rating(r, size) : null, Txt(Format.Meta(card, genres), size, color: Ink.Text2, lines: 2).Grow());

    /// <summary>Поверх кадра: нажатие сразу включает видео</summary>
    public static UIElement?[] PlayMark(PlayTarget? t) => [Sign(Ic.play, 28, Ink.Of(Ink.White(0.92))).Center().Mid(), t is { PositionMs: > 0 } ? ProgressLine(t.Progress).Bottom().Margin(10, 0, 10, 10) : null];

    public static Press ContinueCard(ContinueItem item, double? width = Metrics.Still) {
        var app = App.Now.Model;
        var t = item.Target;
        var sub = Format.Join(" · ", Format.Place(t), t.State == PlayState.Next ? L("следующая серия") : Format.Left(t.LeftMs));
        // Кадр следующей серии — уже спойлер: вместо него общий кадр тайтла
        var hidden = Spoilers.Hides(t);
        var glance = new GlanceItem(item.Title) { Target = t, Continue = item };
        return MediaCard(hidden ? item.Title.Backdrop ?? item.Still : item.Still ?? item.Title.Backdrop, width, 16.0 / 9, item.Title.Title, sub, () => app.Play(t), L("Продолжить: %@, %@", item.Title.Title, sub), null,
            () => hidden && item.Title.Backdrop == null, () => glance, (e, at) => GlanceMenu.Show(e, glance, at), PlayMark(t));
    }

    public static Press PersonView(Person person) {
        var stack = Here<Stack>();
        var note = person.Role ?? person.Job;
        var letters = string.Concat(person.Name.Split(' ', StringSplitOptions.RemoveEmptyEntries).Take(2).Select(w => w[0]));
        return new Press(() => stack.Open(new Route.Person(person.Id, person.Name)), Column(3,
            (person.Photo != null ? Picture(person.Photo, 96, false, Ink.Ink3, 48) : Box(Plate(null, Ink.Ink3, 48), Txt(letters, 24, Weight.Semi, Ink.Text3, 1).Center().Mid())).Size(96, 96).Center().Margin(bottom: 6),
            Txt(person.Name, 13, Weight.Medium, lines: 2, middle: true), note == null ? null : Txt(note, 12, color: Ink.Text3, lines: 2, middle: true)).Top()) { Width = 116, Padding = Pads(4, 8), Label = Format.Join(", ", person.Name, note), VerticalAlignment = VerticalAlignment.Top };
    }
}
