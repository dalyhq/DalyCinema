using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;

namespace DalyCinema.Ui;

/// <summary>Одно дело за раз. Кнопки при этом не гаснут: погасшая теряет фокус</summary>
sealed class Turn : Model {
    public bool Busy { get => Read(field); private set => Write(ref field, value); }
    public void Go(Func<Task> work) {
        if (Busy) return;
        Busy = true;
        App.Now.Model.Go(async () => { try { await work(); } finally { Busy = false; } });
    }
}

/// <summary>
/// Слова и действия рядом, пока словам хватает места; иначе действия — строкой ниже с отступом `Inset`.
/// `Least` — сколько словам надо; без него они встают ровно по себе. `Under` — поле под действиями, вставшими ниже
/// </summary>
sealed partial class Beside : Panel {
    public double Gap { get; init; }
    public double Inset { get; init; }
    public double Under { get; init; }
    public double? Least { get; init; }
    private bool below;
    private double wide;

    public Beside(UIElement words, UIElement actions) { Children.Add(words); Children.Add(actions); }

    protected override Size MeasureOverride(Size room) {
        var (words, actions) = (Children[0], Children[1]);
        actions.Measure(new(room.Width, double.PositiveInfinity));
        var a = actions.DesiredSize;
        var left = Math.Max(0, room.Width - a.Width - (a.Width > 0 ? Gap : 0));
        var need = Least ?? 0;
        // Точка запаса: иначе последнее слово из-за округления ушло бы на новую строку
        if (Least == null) { words.Measure(new(double.PositiveInfinity, double.PositiveInfinity)); need = Math.Ceiling(words.DesiredSize.Width) + 1; }
        below = need > left;
        wide = below ? room.Width : Least == null || double.IsInfinity(left) ? need : left;
        words.Measure(new(wide, double.PositiveInfinity));
        var w = words.DesiredSize;
        return below ? new(Math.Min(room.Width, Math.Max(w.Width, Inset + a.Width)), w.Height + a.Height + (a.Height > 0 ? Under : 0)) : new(wide + (a.Width > 0 ? Gap : 0) + a.Width, Math.Max(w.Height, a.Height));
    }
    protected override Size ArrangeOverride(Size size) {
        var (words, actions) = (Children[0], Children[1]);
        var (w, a) = (words.DesiredSize, actions.DesiredSize);
        if (below) {
            words.Arrange(new(0, 0, size.Width, w.Height));
            actions.Arrange(new(Math.Min(Inset, Math.Max(0, size.Width - a.Width)), w.Height, a.Width, a.Height));
        } else {
            words.Arrange(new(0, (size.Height - w.Height) / 2, wide, w.Height));
            actions.Arrange(new(Math.Max(0, Least == null ? wide + Gap : size.Width - a.Width), (size.Height - a.Height) / 2, a.Width, a.Height));
        }
        return size;
    }
}

static class People {
    /// <summary>Подсветка строки под курсором выходит за её края, а текст стоит вровень с заголовком</summary>
    public const double Out = 12;

    /// <summary>Человек строкой: лицо, имя, чем занят и что можно сделать. Узко — кнопки встают ниже</summary>
    public static FrameworkElement Line(string name, string? url, bool online = false, string? note = null, bool bright = false, Action? open = null, params UIElement?[] actions) {
        FrameworkElement words = Row(14, FriendFace(name, url, online), Column(2, Txt(name, 16, Weight.Medium, lines: 1), note == null ? null : Txt(note, 13, color: bright ? Ink.Text2 : Ink.Text3, lines: 2)).Grow()).Least(height: 64);
        if (open != null) words = new Press(open, words) { Label = Format.Join(", ", name, note), Padding = Pads(Out, 0), Margin = new(-Out, 0, -Out, 0) };
        return actions.All(a => a == null) ? words : new Beside(words, Row(14, actions)) { Gap = 20, Inset = 54, Under = 10, Least = 160 };
    }

    /// <summary>Группа строк через черту: заголовок и пояснение. Пусто — места не занимает</summary>
    public static FrameworkElement Group<T>(Func<IEnumerable<T>> list, Func<T, string> key, Func<T, UIElement> row, string? title = null, Func<string?>? note = null) => Column(0,
        title == null ? null : Head(title, 19).Margin(bottom: note == null ? 10 : 2),
        note == null ? null : Txt(() => note() ?? "", 13, color: Ink.Text3).Margin(bottom: 10),
        Each(list, key, x => Column(0, Hair(), row(x)))).ShowIf(() => list().Any());

    /// <summary>Ждём, ошибка или содержимое. В отличие от Loadable, `content` строится один раз: новый ответ меняет в нём только своё, и фокус остаётся на месте</summary>
    public static Grid Ready<T>(Loader<T> loader, Action retry, Func<UIElement> content) where T : class =>
        Live(() => loader.Value != null, here => here ? content() : Live(() => loader.Error is { } e ? FailView(e, retry) : LoadingView()));

    /// <summary>Прежний сервер такого раздела не знает: говорим об этом, а не «не найдено»</summary>
    public static async Task<T> OrOld<T>(this Task<T> work) {
        try { return await work; } catch (ApiError e) when (e.IsNotFound) { throw new ApiError.Offline(L("Сервер старше приложения и этого ещё не умеет")); }
    }

    /// <summary>Окно от имени приложения, а не той кнопки, что его открыла: карточка под ним может перестроиться</summary>
    public static void Apart(Action open) => new Owner().Do(open);

    /// <summary>Буфер обмена бывает занят другой программой</summary>
    public static bool Copy(Action<Windows.ApplicationModel.DataTransfer.DataPackage> fill) {
        try {
            var d = new Windows.ApplicationModel.DataTransfer.DataPackage();
            fill(d);
            Windows.ApplicationModel.DataTransfer.Clipboard.SetContent(d);
        } catch (Exception e) when (e is System.Runtime.InteropServices.COMException or UnauthorizedAccessException) { return false; }
        // Скопированное остаётся и после закрытия приложения; не вышло — остаётся, пока оно открыто
        try { Windows.ApplicationModel.DataTransfer.Clipboard.Flush(); } catch (System.Runtime.InteropServices.COMException) { }
        return true;
    }
}
