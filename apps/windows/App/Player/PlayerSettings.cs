using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

/// <summary>Шестерёнка плеера: то, что меняют редко. Строка говорит, что выбрано сейчас, варианты — на шаг глубже</summary>
static class PlayerSettings {
    private enum Page { Picture, Better, Speed, Sleep }
    private static string Name(Page g) => g switch { Page.Picture => L("Качество"), Page.Better => L("Улучшение"), Page.Speed => L("Скорость"), _ => L("Таймер сна") };
    private static string Speed(double r) => r == 1 ? L("Обычная") : Format.Speed(r);

    public static UIElement Make(PlayerModel p) {
        var page = new State<Page?>();
        Page? left = null;
        return Live(() => page.Value, now => {
            var was = left;
            left = now;
            return now is { } g ? Options(p, g, () => page.Value = null) : List(p, page, was);
        }, fade: true);
    }

    private static UIElement List(PlayerModel p, State<Page?> page, Page? from) {
        UIElement Line(Page g, Func<string> value) {
            var (name, note) = (Name(g), Txt(value, 14, color: Ink.Text3, lines: 1, digits: true).Max(170));
            var b = Rowed(() => page.Value = g, Row(8, Txt(name, 14, Weight.Medium, lines: 1).Grow(), note, Sign(Ic.right, 12, Ink.Text4)));
            // Вернулись с шага — клавиатура стоит там же, где была
            if (from == g) Land(b);
            return b.Bind(x => x.Label = $"{name}, {value()}");
        }
        return Column(0,
            Line(Page.Picture, () => p.Pictures.FirstOrDefault(c => c.On)?.Name ?? "").ShowIf(() => p.Pictures.Count > 0),
            Line(Page.Better, () => p.Up.Choice.Name()).ShowIf(() => p.Up.Fits),
            Line(Page.Speed, () => Speed(p.Rate)),
            Line(Page.Sleep, () => p.SleepLeftMs is { } ms ? Format.Clock(ms) : PlayerModel.SleepName(p.Sleep)).ShowIf(() => p.Together == null),
            Switch(L("Заполнить экран"), () => p.Filled, on => p.Filled = on), Switch(L("Статистика"), () => p.ShowStats, on => p.ShowStats = on));
    }
    private static UIElement Options(PlayerModel p, Page g, Action back) {
        var head = Rowed(back, Row(10, Sign(Ic.left, 14), Txt(Name(g), 14, Weight.Semi, lines: 1)), L("Назад к\u00A0настройкам"));
        Land(head);
        return Column(0, head, g switch {
            Page.Picture => Live(() => Column(0, [
                .. p.Pictures.Where(c => !c.Squeezed).Select(c => Option(c.Name, () => c.Meta, () => c.On, c.Pick)),
                p.Pictures.Any(c => c.Squeezed) ? Note(L("Для\u00A0слабой сети")) : null,
                .. p.Pictures.Where(c => c.Squeezed).Select(c => Option(c.Name, null, () => c.On, c.Pick))])),
            Page.Better => Column(0, [
                Note("").Bind(t => t.Text = p.Up.Why ?? L("Дорисовывает кадр на\u00A0этом устройстве. Тратит больше заряда")),
                .. Enum.GetValues<Upscale>().Select(u => Option(u.Name(), () => u == Upscale.Auto ? p.Up.Choice == u ? p.Up.Now.Sign() : null : u.Sign(), () => p.Up.Choice == u, () => p.Up.Pick(u))),
                Switch(L("Убирать шум и\u00A0размытие"), () => p.Up.Clean, on => p.Up.Pick(on), L("Для\u00A0старых и\u00A0сильно сжатых серий")).ShowIf(() => p.Up.Choice is Upscale.Auto or Upscale.Fine or Upscale.Max)]),
            Page.Speed => Column(0, [Note(L("В\u00A0комнате скорость общая")).ShowIf(() => p.Together?.Room != null), .. PlayerModel.Speeds.Select(r => Option(Speed(r), null, () => p.Rate == r, () => p.SetRate(r)))]),
            _ => Column(0, PlayerModel.Sleeps.Where(t => t != PlayerModel.SleepEnd || p.Session?.Episode != null).Select(t => Option(PlayerModel.SleepName(t), null, () => p.Sleep == t, () => p.SetSleep(t)))),
        });
    }
    /// <summary>Содержимое карточки сменилось: без этого фокус с пропавшей строки ушёл бы неизвестно куда</summary>
    private static void Land(Press b) => b.Loaded += (_, _) => b.Focus(FocusState.Programmatic);

    private static Press Rowed(Action run, UIElement inside, string? label = null) => new(run, inside is FrameworkElement f ? f.Mid() : inside) { MinHeight = 44, Radius = 8, Padding = Pads(12, 4), Label = label };
    private static UIElement Switch(string name, Func<bool> on, Action<bool> set, string? sub = null) {
        var word = Txt(name, 14, Weight.Medium, lines: 1);
        var t = new Tick(Row(8, (sub == null ? word : (FrameworkElement)Column(1, word, Txt(sub, 12, color: Ink.Text3))).Grow(), Knob(on)).Mid()) { MinHeight = 44, CornerRadius = new(8), Padding = Pads(12, 4) };
        // Включённым его делает само состояние, а не нажатие
        t.Click += (_, _) => { var want = !Quiet(on); set(want); t.IsChecked = want; };
        return t.Named(name).Bind(x => x.IsChecked = on());
    }
    private static Press Option(string name, Func<string?>? meta, Func<bool> on, Action pick) {
        var word = Txt(name, 14, Weight.Medium, lines: 1);
        var mark = Sign(Ic.check, 14, Ink.Amber);
        return Rowed(pick, Row(10, mark, word.Grow(), meta == null ? null : Txt(() => meta() ?? "", 13, color: Ink.Text3, lines: 1).Max(150).ShowIf(() => !string.IsNullOrEmpty(meta()))))
            .Bind(x => { var now = on(); x.Label = Format.Join(", ", name, meta?.Invoke()); mark.Opacity = now ? 1 : 0; word.Foreground = now ? Ink.Text1 : Ink.Text2; AutomationProperties.SetItemStatus(x, now ? L("Выбрано") : ""); });
    }
    private static TextBlock Note(string text) => Txt(text, 12, color: Ink.Text3).Margin(12, 10, 12, 4);
}
