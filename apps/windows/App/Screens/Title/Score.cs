using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;
using static DalyCinema.Ui.TitleParts;

namespace DalyCinema.Ui;

/// <summary>Оценки: чужие строкой, своя — кнопкой и вопросом после титров</summary>
static class ScoreParts {
    /// <summary>Оценки служб одной мелкой строкой, в конце — друзья</summary>
    public static UIElement Line(TitleModel model, Func<TitleCard?> card) => Live(() => {
        // Прежний сервер отдельных оценок не присылает: остаётся общая с карточки
        var from = model.Value?.Rest.Ratings is { Count: > 0 } all ? all : card()?.Rating is { } r and > 0 ? [new ScoreFrom("", L("рейтинг"), r, 10)] : default(Lossy<ScoreFrom>);
        return (from, friends: model.Friends.Count > 0);
    }, k => k.from.Count == 0 && !k.friends ? null
        : Wrapped(12, 0, [.. k.from.Select(r => Box(Rich(Score.Text(r), " " + r.Name, lines: 1).Mid()).Least(height: 28)), Live(() => Friendly.OnTitle(model))]));

    /// <summary>Своя оценка: кнопка в ряду действий. `page` — от чьего имени жить окошку: ряд может построиться заново</summary>
    public static Press Button(TitleModel model, Func<TitleCard?> card, bool compact, Owner page) => RowAction(
        () => model.Score != null ? Ic.starFill : model.Liked > 0 ? Ic.likeFill : model.Liked < 0 ? Ic.dislikeFill : Ic.star,
        () => model.Score is { } n ? L("%@ из\u00A010", n) : Opinion(model),
        () => page.Do(() => Open(model, card()?.Title ?? "")), compact, () => Said(model), () => model.Score is { } n ? L("Ваша оценка: %@", n) : Opinion(model)).When(() => model.Value != null);
    private static string Opinion(TitleModel model) => model.Liked > 0 ? L("Нравится") : model.Liked < 0 ? L("Не\u00A0нравится") : L("Оценить");
    private static bool Said(TitleModel model) => model.Score != null || model.Liked != 0;

    private static Sheet Open(TitleModel model, string title) => Panel(title, s => {
        void Pick(int? n) { s.Close(); App.Now.Model.Go(() => model.SetScore(n)); }
        var body = Column(12, Scale(model.Score, n => Pick(n), focus: true), Said(model) ? TextButton(L("Убрать оценку"), () => Pick(null), Ic.close, quiet: true) : null);
        // Цифры с клавиатуры, ноль — десять
        body.KeyDown += (_, e) => {
            var n = e.Key is >= VirtualKey.Number0 and <= VirtualKey.Number9 ? e.Key - VirtualKey.Number0 : e.Key is >= VirtualKey.NumberPad0 and <= VirtualKey.NumberPad9 ? e.Key - VirtualKey.NumberPad0 : -1;
            if (n < 0) return;
            e.Handled = true;
            Pick(n == 0 ? 10 : n);
        };
        return body;
    }, width: 500);

    /// <summary>Шкала 1…10: одно нажатие — оценка. `focus` — клавиатура сразу стоит на ней</summary>
    public static UIElement Scale(int? score, Action<int> pick, bool focus = false) {
        var over = new State<int?>();
        int? Shown() => over.Value ?? score;
        var row = new Grid { ColumnSpacing = 4, TabFocusNavigation = KeyboardNavigationMode.Once, XYFocusKeyboardNavigation = XYFocusKeyboardNavigationMode.Enabled };
        for (var i = Score.Least; i <= Score.Most; i++) {
            var n = i;
            var digit = Txt($"{n}", 15, Weight.Semi, lines: 1, digits: true).Center().Mid();
            var p = new Press(() => pick(n), digit) { Lit = Lit.None, Radius = 8, MinHeight = 44, Label = $"{n}, {Score.Word(n)}" };
            p.PointerEntered += (_, _) => over.Value = n;
            p.PointerExited += (_, _) => { if (over.Value == n) over.Value = null; };
            // С клавиатуры выбор виден так же, как под курсором
            p.GotFocus += (_, _) => { if (p.FocusState == FocusState.Keyboard) over.Value = n; };
            p.LostFocus += (_, _) => { if (over.Value == n) over.Value = null; };
            if (focus && n == (score ?? 7)) p.Stand();
            AutomationProperties.SetItemStatus(p, n == score ? L("Выбрано") : "");
            p.Bind(x => { var at = Shown(); x.Fill = n == at ? Ink.Amber : at > n ? Ink.Fill3 : Ink.Fill2; digit.Foreground = n == at ? Ink.OnAmber : at > n ? Ink.Text1 : Ink.Text2; });
            row.ColumnDefinitions.Add(new() { Width = new(1, GridUnitType.Star) });
            Grid.SetColumn(p, n - 1);
            row.Children.Add(p);
        }
        return Column(8, Row(8, Txt(() => $"{Shown()}", 24, Weight.Semi, lines: 1, digits: true).ShowIf(() => Shown() != null).Mute(),
            Txt(() => Shown() is { } n ? Score.Word(n) : L("Выберите от\u00A01 до\u00A010"), 15, color: Ink.Text2, lines: 1).Mute()).Least(height: 34), row);
    }

    // После титров

    private const string Asked = "scoreAsked";
    /// <summary>Спросить ли «Как вам?»: один раз на тайтл и только на его странице — поверх видео ничего не всплывает</summary>
    public static State<bool> WhenFinished(TitleModel model) {
        var (app, place, asking) = (App.Now.Model, Here<Place>(), new State<bool>());
        // Та же страница бывает открыта и в другом разделе: спрашивает та, что перед человеком
        Effect(() => place.Shown && model.Value?.Card is { } c && app.Finished == c.Id && (c.Kind != Kind.Series || c.MyStatus == WatchStatus.Completed) ? c.Id : null, id => {
            if (id == null) return;
            app.Finished = null;
            var asked = (app.Prefs[Asked] ?? "").Split(',', StringSplitOptions.RemoveEmptyEntries);
            if (Said(model) || asked.Contains(id)) return;
            app.Prefs[Asked] = string.Join(',', asked.TakeLast(199).Append(id));
            asking.Value = true;
        });
        return asking;
    }
    /// <summary>«Досмотрели? Как вам?» — под кнопками страницы</summary>
    public static UIElement Ask(TitleModel model, State<bool> asking) => Live(() => asking.Value, on => !on ? null : Lane(Column(6,
        Row(8, Txt(L("Досмотрели? Как вам?"), 16, Weight.Semi).Grow(), TextButton(L("Не\u00A0сейчас"), () => asking.Value = false, quiet: true).Margin(right: 0)),
        Scale(null, n => { asking.Value = false; App.Now.Model.Go(() => model.SetScore(n)); })).Margin(bottom: 8), 480), fade: true);
}
