using System.Numerics;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Input;
using Windows.ApplicationModel.DataTransfer;

namespace DalyCinema.Ui;

/// <summary>Выключатель «Смотреть вместе» из аккаунта: на всех устройствах один</summary>
sealed class Remembered(string key, Func<TogetherSettings, bool> now) {
    private static readonly TogetherSettings usual = new();
    public bool On => now(App.Now.Model.Settings?.Together ?? usual);
    public void Flip() => App.Now.Model.Go(() => App.Now.Model.UpdateSettings(Wire.Body(("together", Wire.Body((key, !On))))));
    /// <summary>Сообщения поверх видео, чужие стикеры на кадре и их звук</summary>
    public static readonly Remembered Lines = new("chatOver", t => t.ChatOver), Stickers = new("stickers", t => t.Stickers), Loud = new("stickerSound", t => t.StickerSound);
}

/// <summary>Разговор комнаты: лента, быстрые реакции и поле. Занимает всё место, что дали</summary>
static class Chat {
    public static FrameworkElement Make(Together t) {
        t.Reading = true;
        OnGone(() => (t.Reading, t.TrayOpen) = (false, false));
        var g = new Grid { RowSpacing = 10, RowDefinitions = { new() { Height = new(1, GridUnitType.Star) }, new() { Height = GridLength.Auto }, new() { Height = GridLength.Auto } } };
        var (top, faces, field) = (Live(() => t.TrayOpen, open => open ? StickerTray.Make(t) : Log(t)), Faces(t), Write(t));
        Grid.SetRow(faces, 1); Grid.SetRow(field, 2);
        g.Children.Add(top); g.Children.Add(faces); g.Children.Add(field);
        return g;
    }

    public static bool Copy(string text) {
        // Буфер обмена бывает занят другой программой
        try { var d = new DataPackage(); d.SetText(text); Clipboard.SetContent(d); return true; } catch (Exception e) { App.Log(e); return false; }
    }

    private static UIElement Log(Together t) {
        var lines = Each(() => t.Chat.Select((m, n) => (m, first: RoomLine.Starts(t.Chat, n), top: n == 0)), x => x.m.Id, x => Line(t, x.m, x.first, x.top));
        var view = Scroll(new Border { Child = lines, Padding = new(0, 6, 0, 6) });
        // К ленте подходят по Tab один раз, дальше — стрелками
        view.TabFocusNavigation = KeyboardNavigationMode.Once; view.XYFocusKeyboardNavigation = XYFocusKeyboardNavigationMode.Enabled;
        // Новое прокручивает вниз, только если человек не листает назад
        var low = true;
        void Fall() { if (low) view.ChangeView(null, view.ScrollableHeight, null, true); }
        view.ViewChanged += (_, e) => { if (!e.IsIntermediate) low = view.VerticalOffset > view.ScrollableHeight - 24; };
        lines.SizeChanged += (_, _) => { if (low) App.Later(Fall); };
        view.SizeChanged += (_, _) => { if (low) App.Later(Fall); };
        return Box(view.Named(L("Чат")), Txt(L("Здесь можно переписываться, не\u00A0выходя из\u00A0фильма"), 14, color: Ink.Text3, middle: true).Max(300).Center().Mid().Margin(16, 0, 16, 0).ShowIf(() => t.Chat.Count == 0));
    }
    private static FrameworkElement Line(Together t, RoomLine m, bool first, bool top) {
        var mine = m.By == t.Me;
        var name = mine ? L("Вы") : m.Name;
        var time = m.At.ToLocalTime().ToString("t", Lang.Culture);
        var words = Txt(m.Text, 15);
        // Длинная ссылка без пробелов тоже должна перенестись
        words.TextWrapping = TextWrapping.Wrap;
        return new Press(null, Column(2, first ? Row(8, Txt(name, 13, Weight.Semi, Ink.Text2, 1).Max(220), Txt(time, 12, color: Ink.Text3, lines: 1, digits: true)) : null, words)) {
            Lit = Lit.None, Radius = 6, Padding = new(0, 1, 0, 1), Margin = new(0, first && !top ? 11 : 1, 0, 0), Label = $"{name}, {time}: {m.Text}",
            More = (e, at) => Menu(e, [new Item(L("Скопировать"), () => Copy(m.Text), Ic.copy), .. mine ? [] : Safety.Items(new Complaint(m.By, m.Name, t.Id, m.Text), () => t.Forget(m.By))], at),
        };
    }

    private static Grid Faces(Together t) {
        var g = new Grid();
        void Add(FrameworkElement e) { g.ColumnDefinitions.Add(new() { Width = new(1, GridUnitType.Star) }); Grid.SetColumn(e, g.Children.Count); g.Children.Add(e); }
        foreach (var e in RoomLine.Faces) Add(new Press(() => t.React(e), Txt(e, 22, lines: 1, middle: true).Center().Mid()) { Height = 44, Label = L("Ответить: %@", e) }.When(() => t.Linked));
        var mask = Sign(Ic.masks, 21).Center().Mid();
        Add(new Press(() => t.TrayOpen = !t.TrayOpen, mask) { Height = 44 }.Tip(L("Стикеры")).Bind(p => { p.On = t.Linked; mask.Color = t.TrayOpen ? Ink.Amber : Ink.Text1; p.Label = L("Стикеры"); AutomationProperties.SetItemStatus(p, t.TrayOpen ? L("Открыто") : ""); }));
        return g;
    }
    private static Flex Write(Together t) {
        var send = SignButton(Ic.sendUp, L("Отправить"), t.Write, 20, 44).When(() => t.Linked && t.Draft.Value.Trim().Length > 0);
        // Отправили — пишем дальше: поле остаётся под курсором
        return Row(4, Field(t.Draft, L("Сообщение"), limit: RoomLine.MaxText, done: t.Write).Grow(), send);
    }
}

/// <summary>Поверх видео: новые сообщения и реакции на несколько секунд</summary>
static class ChatOver {
    public static FrameworkElement Make(Together t) {
        var lines = Each(() => Remembered.Lines.On ? t.Latest : [], m => m.Id, m => {
            var text = Txt("", 14, lines: 3);
            text.TextWrapping = TextWrapping.Wrap;
            text.Inlines.Add(new Run { Text = m.Name + "  ", Foreground = Ink.Text2, FontWeight = Weight.Semi, FontFamily = Weight.Face(Weight.Semi) }); text.Inlines.Add(new Run { Text = m.Text });
            AutomationProperties.SetLiveSetting(text, AutomationLiveSetting.Polite);
            return PlayerScreen.Over(text, pad: Pads(12, 8)).Right().FadeIn(200);
        }, 6).Max(340).Right().Top();
        // Летящие лица стоят в четыре колонки: одинаковые реакции не слипаются
        var sky = new Grid { HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Bottom, Width = 220, Height = 220 };
        var flying = new Dictionary<int, UIElement>();
        Effect(() => {
            var now = t.Faces.ToList();
            foreach (var id in flying.Keys.Where(k => now.All(f => f.Id != k)).ToList()) { sky.Children.Remove(flying[id]); flying.Remove(id); }
            foreach (var f in now) if (!flying.ContainsKey(f.Id)) { var e = Fly(f); flying[f.Id] = e; sky.Children.Add(e); }
        });
        return Box(lines, sky.Mute());
    }
    private static FrameworkElement Fly(Together.Face f) {
        var e = Column(2, Txt(f.Emoji, 30, lines: 1, middle: true), PlayerScreen.Over(Txt(f.Name, 11, lines: 1), 0.55, 6, Pads(6, 1)).Center()).Right().Bottom().Margin(right: f.Id % 4 * 40);
        ElementCompositionPreview.SetIsTranslationEnabled(e, true);
        e.Loaded += (_, _) => {
            var v = ElementCompositionPreview.GetElementVisual(e);
            var c = v.Compositor;
            var fade = c.CreateScalarKeyFrameAnimation();
            fade.InsertKeyFrame(0, 1); fade.InsertKeyFrame(0.72f, 1); fade.InsertKeyFrame(1, 0); fade.Duration = TimeSpan.FromMilliseconds(2500);
            v.StartAnimation("Opacity", fade);
            if (Calm) return;
            var up = c.CreateVector3KeyFrameAnimation();
            up.InsertKeyFrame(0, Vector3.Zero); up.InsertKeyFrame(1, new(0, -120, 0)); up.Duration = fade.Duration;
            v.StartAnimation("Translation", up);
        };
        return e;
    }
}
