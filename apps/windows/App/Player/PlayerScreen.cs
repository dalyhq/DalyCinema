using System.Runtime.InteropServices;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;
using DispatcherQueueTimer = Microsoft.UI.Dispatching.DispatcherQueueTimer;

namespace DalyCinema.Ui;

static class PlayerScreen {
    public static UIElement Make(PlayerModel p) => new Stage(p);

    /// <summary>Поверх кадра: тёмная подложка под словами</summary>
    internal static Border Over(UIElement inside, double black = 0.74, double radius = 10, Thickness? pad = null) => Plate(inside, Ink.Of(Ink.Black(black)), radius, pad ?? Pads(14, 8));
    /// <summary>Тонкий светлый ползунок: громкость и размер стикера</summary>
    internal static Slider Slim(double from, double to, Func<double> value, Action<double> set, string label) {
        var s = new Slider { Minimum = from, Maximum = to, StepFrequency = (to - from) / 100, SmallChange = (to - from) / 20, LargeChange = (to - from) / 10, IsThumbToolTipEnabled = false, VerticalAlignment = VerticalAlignment.Center, MinWidth = 0 };
        foreach (var k in (string[])["SliderTrackValueFill", "SliderTrackValueFillPointerOver", "SliderTrackValueFillPressed", "SliderThumbBackground", "SliderThumbBackgroundPointerOver", "SliderThumbBackgroundPressed"]) s.Resources[k] = Ink.Text1;
        foreach (var k in (string[])["SliderTrackFill", "SliderTrackFillPointerOver", "SliderTrackFillPressed"]) s.Resources[k] = Ink.Fill3;
        foreach (var k in (string[])["SliderOuterThumbBackground", "SliderThumbBorderBrush"]) s.Resources[k] = Ink.Clear;
        s.Bind(x => { var v = value(); if (Math.Abs(x.Value - v) > 0.0001) x.Value = v; });
        s.ValueChanged += (_, e) => { if (Math.Abs(Quiet(value) - e.NewValue) > 0.0001) set(e.NewValue); };
        return s.Named(label);
    }
}

/// <summary>Кадр во всё окно, поверх — управление, сбоку — одна панель. Кнопки и курсор уходят сами</summary>
sealed partial class Stage : UserControl {
    private enum Side { Tracks, Episodes, Together, Settings }

    private readonly PlayerModel p;
    private static MainWindow window => App.Now.Window;
    private readonly State<bool> controls = new(true);
    private readonly State<Side?> side = new();
    private readonly State<int?> scrub = new();
    private readonly State<(double width, double height)> whole = new((1000, 700));
    /// <summary>Громкость меняют клавишами и колесом: число видно секунду, а кнопки не всплывают</summary>
    private readonly State<bool> level = new();
    private readonly MediaPlayerElement video = new() { AreTransportControlsEnabled = false, IsTabStop = false, IsHitTestVisible = false, AutoPlay = false };
    private readonly Grid frame = new();
    private readonly State<(double width, double height, double dots)> area = new((0, 0, 1));
    private FrameworkElement? overlay;
    private long awake = Environment.TickCount64, levelled;
    private Windows.Foundation.Point last;
    private bool blind, gone;
    /// <summary>По экрану ходят с клавиатуры: пробел и стрелки — кнопке под рамкой</summary>
    private bool walking;
    /// <summary>Клавиша зажата: повторы не должны щёлкать паузой</summary>
    private VirtualKey? held;

    private static bool Mini => window.Mini;
    private bool Failed => p.Phase is PlayerModel.Stage.Failed;
    /// <summary>Чат уже: фильму остаётся почти всё</summary>
    private double Aside => side.Value is null or Side.Settings || Mini ? 0
        : side.Value == Side.Together && p.Together != null ? Math.Min(360, whole.Value.width * 0.45) : Math.Min(whole.Value.width >= 1000 ? 680 : 400, whole.Value.width * 0.58);
    private double Free => whole.Value.width - Aside;
    /// <summary>Отступ под полосу окна; во весь экран её нет</summary>
    private static double Cap => window.Full ? 18 : Metrics.Cap + 6;
    /// <summary>Управление на экране</summary>
    private bool Shown => controls.Value && !Failed && !Mini && room.Value;
    private readonly State<bool> room, tight, wordy, wide;
    /// <summary>Сколько места словам о дорожках: ряд кнопок обязан поместиться</summary>
    private readonly State<double> words;

    public Stage(PlayerModel player) {
        p = player;
        (IsTabStop, UseSystemFocusVisuals) = (true, false);
        this.Named(L("Плеер"));
        (room, tight, wordy, wide) = (Memo(() => Free >= 320), Memo(() => Free < 660), Memo(() => Free >= 860), Memo(() => Free >= 900));
        words = Memo(() => Free < 900 ? 140.0 : Free < 1000 ? 190 : 250);

        Effect(() => video.SetMediaPlayer(p.Media));
        video.Bind(v => v.Stretch = p.Filled ? Stretch.UniformToFill : Stretch.Uniform);
        var hits = Plate(null, Ink.Clear);
        Listen(hits);
        Effect(() => p.Up.Fit(area.Value.width, area.Value.height, area.Value.dots, p.Natural, p.Filled));
        p.Up.Follow();
        foreach (var e in new UIElement?[] {
            video.Mute(), p.Up.View.Mute(),
            new Subtitles(() => p.IsPlaying ? p.Cues : [], () => Shown ? 128 : 0).Mute(),
            hits,
            Plate(null, Ink.Night).Also(b => { b.IsHitTestVisible = false; b.OpacityTransition = Smooth(200); }).Bind(b => b.Opacity = p.IsPlaying || Failed ? 0 : 0.35),
            overlay = Overlay(),
            Live(() => Mini && !Failed, on => on ? MiniControls() : null),
            Live(() => Failed || Mini ? null : Offers()),
            // Выше управления: пока стикер в руке, нажатие на кадр — это бросок
            Box(Live(() => p.Together, t => t == null ? null : new StickerLayer(p, t))).ShowIf(() => p.Together != null && !Failed && !Mini),
            Live(Waiting),
            Live(() => p.ShowStats && !Failed && !Mini, on => on ? Stats() : null),
            Live(() => Failed || Mini ? null : p.Together, t => t == null ? null : Box(
                RoomPanel.Note(t).Bind(e => e.Margin = new(16, Cap + 50, 16, 0)), ChatOver.Make(t).Bind(e => e.Margin = new(20, Cap + 50, 20, 110))).Also(g => g.IsHitTestVisible = false)),
            Live(Notice),
            Live(() => level.Value, on => on ? Level() : null),
            Live(() => side.Value == Side.Settings && !Failed && !Mini, on => on ? Card() : null),
            Live(() => (p.Phase as PlayerModel.Stage.Failed)?.Why, why => why == null ? null : Failure(why)),
        }) if (e != null) frame.Children.Add(e);

        var panel = new Border { Background = Ink.Night }.Bind(b => { b.Width = Aside; b.Visibility = Aside > 0 ? Visibility.Visible : Visibility.Collapsed; });
        panel.Child = Live(() => side.Value is null or Side.Settings || Failed || Mini ? null : side.Value, s => s is { } x ? Panel(x) : null, fade: true);
        Grid.SetColumn(panel, 1);
        Content = new Grid { Background = Ink.Night, ColumnDefinitions = { new() { Width = new(1, GridUnitType.Star) }, new() { Width = GridLength.Auto } }, Children = { frame, panel } };

        Follow();
    }
    private static DispatcherQueueTimer Clock() => Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread().CreateTimer();
    private static ScalarTransition? Smooth(int ms) => Calm ? null : new() { Duration = TimeSpan.FromMilliseconds(ms) };

    // Жизнь экрана

    private void Follow() {
        var w = window;
        var full = Quiet(() => w.Full);
        Func<VirtualKey, VirtualKeyModifiers, bool> keys = Pressed;
        w.Keys = keys;
        Loaded += (_, _) => { if (!gone) Focus(FocusState.Programmatic); };
        SizeChanged += (_, e) => whole.Value = (e.NewSize.Width, e.NewSize.Height);
        // Размер кадра — в точках экрана: их число меняется и вместе с окном, и с масштабом, и с монитором
        void Measure() { if (XamlRoot is { } x && frame.ActualWidth > 0) area.Value = (frame.ActualWidth, frame.ActualHeight, x.RasterizationScale); }
        Windows.Foundation.TypedEventHandler<XamlRoot, XamlRootChangedEventArgs> moved = (_, _) => Measure();
        frame.SizeChanged += (_, _) => Measure();
        XamlRoot? root = null;
        Loaded += (_, _) => { Measure(); if (root == null) (root = XamlRoot).Changed += moved; };
        // Движение мыши видят и те, кто его уже обработал: кнопки, списки
        AddHandler(PointerMovedEvent, new PointerEventHandler(Moved), true);
        AddHandler(PointerPressedEvent, new PointerEventHandler((_, _) => walking = false), true);
        AddHandler(KeyUpEvent, new KeyEventHandler((_, _) => held = null), true);
        GotFocus += (_, e) => { if (e.OriginalSource is Control { FocusState: FocusState.Keyboard }) walking = true; };
        frame.PointerWheelChanged += (_, e) => { var d = e.GetCurrentPoint(this).Properties; if (d.IsHorizontalMouseWheel || Mini) return; e.Handled = true; Louder(d.MouseWheelDelta / 120.0 * 0.05); };
        p.Closing += Detach;

        // Показывать и прятать хватает четырёх раз в секунду
        var t = Clock();
        t.Interval = TimeSpan.FromMilliseconds(250);
        t.Tick += (_, _) => Drowse();
        t.Start();
        Effect(() => (p.IsPlaying, scrub.Value == null, side.Value), _ => Wake(), first: false);
        // Дождались — ещё три секунды с начала, но сами кнопки из-за подгрузки не всплывают
        Effect(() => p.IsBuffering, _ => awake = Environment.TickCount64, first: false);
        Effect(() => w.Bars(controls.Value || Mini || Failed || Aside > 0));
        Effect(() => Awake.On = p.IsPlaying && !Failed);
        Effect(() => { if (Mini) side.Value = null; });
        // Комнату только что открыли: следующее дело — позвать остальных
        Effect(() => p.Together?.Room?.Id, id => { if (id != null && Quiet(() => p.Together?.IsHost) == true && !Mini) side.Value = Side.Together; });
        Effect(() => p.Together == null, alone => { if (alone && side.Value == Side.Together && p.Ready) side.Value = null; }, first: false);

        OnGone(() => {
            gone = true;
            t.Stop();
            if (root != null) root.Changed -= moved;
            Detach();
            p.Closing -= Detach;
            Blind(false);
            Awake.On = false;
            StickerStore.Hush();
            if (w.Keys == keys) w.Keys = null;
            w.Mini = false;
            // Открыли другое видео — экран остаётся каким был; закрыли плеер — окно прежнее
            if (App.Now.Model.Player == null) w.Full = full;
            w.Bars(true);
        });
    }
    /// <summary>Кадр отпускают до того, как проигрывателя не станет</summary>
    private void Detach() { p.Up.Close(); video.SetMediaPlayer(null); }

    private void Wake() { awake = Environment.TickCount64; controls.Value = true; Blind(false); }
    private void Drowse() {
        if (gone) return;
        if (level.Value && Environment.TickCount64 - levelled > 1200) level.Value = false;
        if (!controls.Value || Environment.TickCount64 - awake < 3000 || !p.IsPlaying || p.IsBuffering || scrub.Value != null || side.Value != null || App.Now.Sheets.Any) return;
        controls.Value = false;
        Blind(true);
        // Кнопок не видно — и клавиши не должны нажимать на них
        if (overlay != null && XamlRoot != null && FocusManager.GetFocusedElement(XamlRoot) is DependencyObject f && Sheets.Inside(f, overlay)) Focus(FocusState.Programmatic);
    }
    [DllImport("user32.dll")] private static extern int ShowCursor(bool show);
    /// <summary>Счётчик у системы общий: каждому «спрятать» нужно своё «показать»</summary>
    private void Blind(bool on) { if (blind == on) return; blind = on; ShowCursor(!on); }

    private void Moved(object s, PointerRoutedEventArgs e) {
        var at = e.GetCurrentPoint(this).Position;
        // Windows шлёт «движение» и под стоящим курсором
        if (Math.Abs(at.X - last.X) <= 2 && Math.Abs(at.Y - last.Y) <= 2) return;
        last = at;
        Wake();
    }
    private void Listen(Border hits) {
        DispatcherQueueTimer? once = null;
        hits.PointerPressed += (_, _) => Focus(FocusState.Pointer);
        hits.Tapped += (_, e) => {
            if (side.Value != null) { side.Value = null; return; }
            if (e.PointerDeviceType == PointerDeviceType.Touch) { if (controls.Value) controls.Value = false; else Wake(); return; }
            // Щелчок может оказаться половиной двойного
            once ??= Clock();
            once.Interval = TimeSpan.FromMilliseconds(230); once.IsRepeating = false;
            once.Tick -= Once; once.Tick += Once;
            once.Start();
        };
        void Once(DispatcherQueueTimer t, object x) { if (!gone) p.Toggle(); }
        hits.DoubleTapped += (_, e) => {
            once?.Stop();
            if (e.PointerDeviceType == PointerDeviceType.Touch) { p.Jump(e.GetPosition(hits).X < hits.ActualWidth / 2 ? -10 : 10); Wake(); } else if (Mini) window.Mini = false; else window.Full = !window.Full;
        };
    }

    // Клавиши

    private bool Pressed(VirtualKey key, VirtualKeyModifiers mods) {
        if (gone || XamlRoot == null || (mods & (VirtualKeyModifiers.Control | VirtualKeyModifiers.Menu)) != 0) return false;
        var on = FocusManager.GetFocusedElement(XamlRoot) as Control;
        var again = held == key;
        held = key;
        if (key == VirtualKey.Escape) {
            if (again) return true;
            if (on is TextBox) Focus(FocusState.Programmatic); else if (p.Together is { Hand: not null } t) t.Hand = null; else if (side.Value != null) { side.Value = null; Focus(FocusState.Programmatic); } else if (window.Mini) window.Mini = false; else if (window.Full) window.Full = false; else Shut();
            return true;
        }
        // До кнопки дошли по Tab: пробел нажимает её, а стрелки в списке и на ползунке — его
        var walked = walking && on != null && on != this;
        if (walked) Wake();
        var own = walked && (on is Slider || Aside > 0 && !Sheets.Inside(on, frame) || side.Value == Side.Settings);
        if (again && key is (VirtualKey.Space or VirtualKey.M or VirtualKey.F or VirtualKey.S or VirtualKey.N or VirtualKey.P)) return !(walked && key == VirtualKey.Space);
        switch (key) {
            case VirtualKey.Space when !walked: p.Toggle(); Wake(); return true;
            case VirtualKey.Left when !own: p.Jump(-10); Wake(); return true;
            case VirtualKey.Right when !own: p.Jump(10); Wake(); return true;
            case VirtualKey.Up when !own: Louder(0.1); return true;
            case VirtualKey.Down when !own: Louder(-0.1); return true;
            case VirtualKey.M: p.Mute(); Say(); return true;
            case VirtualKey.F: window.Full = !window.Full; return true;
            case VirtualKey.S: p.Skip(); return true;
            case VirtualKey.N: p.PlayNext(); return true;
            case VirtualKey.P: window.Mini = !window.Mini; return true;
            default: return false;
        }
    }
    private void Louder(double by) { p.Volume += by; Say(); }
    private void Say() { levelled = Environment.TickCount64; level.Value = true; }
    private void Shut() => p.App.Go(p.App.ClosePlayer);
    private void Turn(Side s) => side.Value = side.Value == s ? null : s;

    // Управление

    private static Border Fall(bool down, double black, double height) {
        var b = new LinearGradientBrush { StartPoint = new(0, down ? 0 : 1), EndPoint = new(0, down ? 1 : 0), GradientStops = { new() { Offset = 0, Color = Ink.Black(black) }, new() { Offset = 1, Color = Ink.Black(0) } } };
        return new Border { Background = b, Height = height, VerticalAlignment = down ? VerticalAlignment.Top : VerticalAlignment.Bottom, IsHitTestVisible = false };
    }
    private FrameworkElement Overlay() {
        var line = new Timeline(p, scrub, () => wide.Value);
        var g = Box(Fall(true, 0.75, 130), Fall(false, 0.88, 210), Top(), Rest(), Column(4, line, Buttons()).Bottom().Margin(28, 0, 28, 18).ShowIf(() => !p.FindingPeers && p.Session != null));
        g.OpacityTransition = Smooth(200);
        g.GotFocus += (_, _) => Wake();
        return g.Bind(x => { var on = Shown; x.Opacity = on ? 1 : 0; x.IsHitTestVisible = on; });
    }
    private FrameworkElement Top() {
        var (first, second) = (Txt("", 13, color: Ink.Text2, lines: 1), Txt("", 17, Weight.Semi, lines: 1));
        Effect(() => { var sub = p.Subtitle; first.Text = p.Title; second.Text = sub ?? p.Title; first.Visibility = sub == null ? Visibility.Collapsed : Visibility.Visible; });
        return Row(8, Icon(Ic.down, L("Закрыть плеер"), Shut), Column(1, first, second).Mid().Grow(), Icon(Ic.pip, L("Картинка в картинке"), () => window.Mini = true))
            .Top().Bind(r => r.Margin = new(18, Cap, window.Full || Aside > 0 ? 18 : 28, 0));
    }
    /// <summary>Поставили на паузу и отошли: что это было</summary>
    private FrameworkElement Rest() {
        var g = Box(Live(() => (p.Session?.Id, p.Title), k => k.Id == null || Quiet(() => p.Session) is not { } s ? null : Column(8,
            Txt(L("Вы смотрите"), 14, color: Ink.Text3), Txt(k.Title, 40 * Format.HeadingScale(k.Title), Weight.Bold, lines: 2), p.Subtitle is { } sub ? Txt(sub, 19, Weight.Medium, lines: 2) : null,
            (s.Episode?.Overview ?? s.Title.Overview) is { } o ? Txt(o, 15, color: Ink.Text2, lines: 4) : null).Max(540).Left())).Mid().Margin(72, 0, 40, 40);
        g.IsHitTestVisible = false;
        return g.ShowIf(() => !p.IsPlaying && p.Ready && scrub.Value == null && Aside == 0 && whole.Value.height >= 460);
    }

    private static Press Icon(string icon, string label, Action run, double size = 20, double side = 44) => SignButton(icon, label, run, size, side).Also(x => x.Radius = 10);
    private static Press Icon(Func<string> icon, Func<string> label, Action run, double size = 20, double side = 44) => SignButton(icon, label, run, null, size, side).Also(x => x.Radius = 10);
    /// <summary>Кнопка панели: значок и, если есть место, слово</summary>
    private Press Chip(Side which, Func<string> icon, Func<string?> text, Func<string> label, UIElement? mark = null) {
        var (sign, word) = (Sign(Quiet(icon), 20), Txt("", 14, lines: 1).Bind(w => w.MaxWidth = words.Value));
        var c = new Press(() => Turn(which), Box(Row(8, sign, word).Center().Mid().Margin(12, 0, 12, 0), mark)) { MinWidth = 44, Height = 44, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center };
        return c.Bind(x => {
            sign.Icon = icon(); word.Text = text() ?? ""; word.Visibility = word.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            x.Fill = side.Value == which ? Ink.Fill2 : null; x.Label = label(); x.Tip(label());
            AutomationProperties.SetItemStatus(x, side.Value == which ? L("Открыто") : "");
        });
    }
    private FrameworkElement Buttons() {
        bool Roomy() => wordy.Value && Aside == 0;
        var app = p.App;
        var dot = Plate(null, Ink.Amber, 4).Size(8, 8).Right().Top().Margin(top: 6, right: 6).ShowIf(() => p.Together?.Unread > 0);
        return Row(4,
            Icon(() => p.IsPlaying ? Ic.pause : Ic.play, () => p.IsPlaying ? L("Пауза") : L("Смотреть"), p.Toggle, 24, 50),
            Icon(Ic.back10, L("Назад на 10 секунд"), () => p.Jump(-10)).ShowIf(() => !tight.Value), Icon(Ic.forward10, L("Вперёд на 10 секунд"), () => p.Jump(10)).ShowIf(() => !tight.Value),
            Row(4, Icon(() => p.Volume == 0 ? Ic.mute : Ic.speaker, () => p.Volume == 0 ? L("Включить звук") : L("Выключить звук"), p.Mute), PlayerScreen.Slim(0, 1, () => p.Volume, v => p.Volume = v, L("Громкость")).Size(width: 88)).ShowIf(() => !tight.Value),
            Spring(),
            Icon(Ic.next, L("Следующая серия"), p.PlayNext).ShowIf(() => p.Session?.Next?.Available == true),
            Chip(Side.Episodes, () => Ic.episodes, () => Roomy() ? L("Серии") : null, () => L("Серии")).ShowIf(() => p.Session?.Episode != null),
            Chip(Side.Tracks, () => Ic.captions, () => Roomy() ? Tracks() : null, () => L("Озвучка и\u00A0субтитры")),
            Chip(Side.Together, () => p.Together == null ? Ic.people : Ic.chat, () => p.Together?.Room is { } r ? $"{r.People.Count}" : null, () => p.Together?.Room is { } r ? $"{L("Вместе")}, {Format.People(r.People.Count)}" : L("Вместе"), dot).ShowIf(() => app.Me != null),
            // Скорость на виду, только если она не обычная
            Chip(Side.Settings, () => p.Sleep == 0 ? Ic.gear : Ic.moon, () => Aside == 0 && p.Rate != 1 ? Format.Speed(p.Rate) : null, () => L("Настройки просмотра")),
            Icon(Ic.fit, L("Во весь экран"), () => window.Full = !window.Full).Bind(x => { var t = window.Full ? L("Выйти из полного экрана") : L("Во весь экран"); x.Label = t; x.Tip(t); }));
    }
    private string Tracks() {
        var a = p.Audio is { } x ? Format.AudioName(x) : L("Озвучка");
        return !wide.Value ? a : $"{a} · {(p.SubtitleTrack is { } s ? s.Forced ? L("надписи") : L("субтитры") : L("без субтитров"))}";
    }
    /// <summary>Маленькое окно поверх остальных: только самое нужное</summary>
    private FrameworkElement MiniControls() {
        var line = new Border { Background = Ink.Amber, Height = 3, HorizontalAlignment = HorizontalAlignment.Left }.Bind(b => b.Width = whole.Value.width * (p.DurationMs > 0 ? Math.Clamp((double)p.PositionMs / p.DurationMs, 0, 1) : 0));
        var g = Box(Plate(null, Ink.Of(Ink.Black(0.45))).Also(b => b.IsHitTestVisible = false),
            Row(14, Icon(Ic.back10, L("Назад на 10 секунд"), () => p.Jump(-10), 24), Icon(() => p.IsPlaying ? Ic.pause : Ic.play, () => p.IsPlaying ? L("Пауза") : L("Смотреть"), p.Toggle, 30, 56), Icon(Ic.forward10, L("Вперёд на 10 секунд"), () => p.Jump(10), 24)).Center().Mid(),
            Icon(Ic.pip, L("Вернуть в\u00A0окно"), () => window.Mini = false).Left().Bottom().Margin(8, 0, 0, 10), line.Bottom());
        g.OpacityTransition = Smooth(200);
        g.GotFocus += (_, _) => Wake();
        return g.Bind(x => { x.Opacity = controls.Value ? 1 : 0; x.IsHitTestVisible = controls.Value; });
    }

    // Поверх кадра

    private UIElement? Offers() {
        UIElement? inside = null;
        if (p.Offer is Playback.Offer.Skip { Marker: var m }) inside = controls.Value || p.OfferFresh ? new Press(p.Skip, Txt(Format.Skip(m.Type), 15, Weight.Medium, lines: 1).Mid()) { Fill = Ink.Of(Ink.Black(0.68)), Lit = Lit.Ring, Radius = 8, Height = 44, Padding = Pads(18, 0) } : null;
        else if (p.Offer is Playback.Offer.Next && p.Session?.Next is { } n) inside = NextUp(n);
        return inside == null ? null : new Border { Child = inside, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Bottom }.Bind(b => b.Margin = new(16, 0, 28, Shown ? 136 : 40)).FadeIn(200);
    }
    private UIElement NextUp(Episode n) => Plate(Row(14,
        Picture(n.Still, 140, radius: Metrics.Radius, veiled: () => Spoilers.Hides(n)).Size(140, 79),
        Column(8, Column(2, Txt(() => L("Следующая серия") + (p.NextLeftMs is { } ms ? L(" через %@\u00A0с", (ms + 999) / 1000) : ""), 13, color: Ink.Text2, lines: 1, digits: true), Txt(Format.Heading(Spoilers.Safe(n)), 16, Weight.Semi, lines: 1).Max(300)),
            Row(8, PlayButton(L("Смотреть"), p.PlayNext, Ic.play, compact: true), GhostButton(L("Титры"), () => p.CreditsDismissed = true, compact: true).Also(b => b.Label = L("Смотреть титры"))))),
        Ink.Of(Ink.Black(0.86)), 14, new(12), Ink.Line);

    private UIElement? Waiting() {
        if (Failed) return null;
        if (p.FindingPeers) return Column(12, Spin(36, Ink.Text1).Center(), Txt(L("Ищем участников…"), 16, Weight.Semi, middle: true), Txt(L("Раздача открывается до\u00A0минуты"), 13, color: Ink.Text2, middle: true), GhostButton(L("Отмена"), Shut, compact: true).Center().Margin(top: 4)).Center().Mid();
        return p.Phase is PlayerModel.Stage.Loading || p.IsBuffering ? Spin(44, Ink.Text1).Center().Mid().Named(L("Загрузка")).Also(s => s.IsHitTestVisible = false).FadeIn(300) : null;
    }
    private UIElement? Notice() {
        if (p.Notice is not { } n || Failed) return null;
        var text = Txt(n.Text, 14);
        AutomationProperties.SetLiveSetting(text, AutomationLiveSetting.Polite);
        return Plate(Row(14, text.Max(400), n.Action is { } a ? TextButton(a, () => p.Act(n)).Margin(right: -8) : null), Ink.Of(Ink.Black(0.9)), 10, Pads(16, 9), Ink.Line).Max(560).Center().Top().Bind(b => b.Margin = new(16, Mini ? Metrics.Cap : Cap + 46, 16, 0)).FadeIn(160);
    }
    private UIElement Level() => PlayerScreen.Over(Row(10, Sign(Ic.speaker, 18).Bind(s => s.Icon = p.Volume == 0 ? Ic.mute : Ic.speaker), Txt(() => p.Volume.ToString("P0", Lang.Culture), 14, Weight.Medium, digits: true, lines: 1))).Center().Top().Bind(b => b.Margin = new(0, Cap + 10, 0, 0)).Also(b => b.IsHitTestVisible = false);
    private UIElement Failure(string why) => Column(12, Txt(L("Видео не\u00A0открылось"), 19, Weight.Semi, middle: true), Txt(why, 14, color: Ink.Text2, lines: 5, middle: true),
        Row(10, GhostButton(L("Повторить"), p.Retry), GhostButton(L("Закрыть"), Shut)).Center().Margin(top: 6)).Max(460).Margin(20, 20, 20, 20).Center().Mid();
    /// <summary>Сведения поверх кадра: что играет, кто пережимает и хватает ли сети</summary>
    private UIElement Stats() {
        var beat = new State<int>();
        Launch(async ct => { while (!ct.IsCancellationRequested) { await Task.Delay(1000, ct); beat.Value++; } });
        return PlayerScreen.Over(Live(() => { _ = beat.Value; return Column(3, Quiet(() => p.Stats).Select(r => Row(12, Txt(r.name, 12, color: Ink.Text3, lines: 1).Size(width: 80), Txt(r.value, 12, lines: 1, digits: true)))); }), 0.78, 8, new(10)).Left().Top().Bind(b => b.Margin = new(28, Cap + 54, 28, 0)).Also(b => b.IsHitTestVisible = false);
    }

    // Панели

    private UIElement Panel(Side s) {
        var title = s switch { Side.Tracks => L("Озвучка и\u00A0субтитры"), Side.Episodes => L("Серии"), _ => L("Вместе") };
        var head = Row(8, Head(title, 19, lines: 1).Grow(), Icon(Ic.close, L("Закрыть панель"), () => { side.Value = null; Focus(FocusState.Programmatic); }, 16)).Bind(r => r.Margin = new(24, window.Full ? 14 : Metrics.Cap + 8, 12, 4));
        var body = s switch {
            Side.Tracks => Rolled(PlayerTracks.Make(p, () => Aside > 600)),
            Side.Episodes => new PlayerEpisodes(p).View,
            _ => Live(() => p.Together?.Room != null, inside => inside ? RoomPanel.Inside(p).Margin(20, 4, 20, 14) : Rolled(RoomPanel.Begin(p).Margin(top: 8))),
        };
        var g = new Grid { RowDefinitions = { new() { Height = GridLength.Auto }, new() { Height = new(1, GridUnitType.Star) } }, BorderBrush = Ink.Hair, BorderThickness = new(1, 0, 0, 0) };
        Grid.SetRow((FrameworkElement)body, 1);
        g.Children.Add(head); g.Children.Add(body);
        return g.Named(title);
    }
    internal static ScrollViewer Rolled(UIElement content) => Scroll(new Border { Child = content, Padding = new(24, 0, 24, 32) });
    /// <summary>Карточка над шестерёнкой: кадр остаётся целым. Закрывают щелчком мимо, шестерёнкой или Esc</summary>
    private UIElement Card() {
        var card = Plate(Scroll(new Border { Child = PlayerSettings.Make(p), Padding = new(6) }), Ink.Ink3, 14, line: Ink.Hair).Size(width: 320).Right().Bottom().Margin(16, 0, 28, 72).Bind(b => b.MaxHeight = Math.Max(160, whole.Value.height - Cap - 84)).FadeIn(140);
        card.PointerWheelChanged += (_, e) => e.Handled = true;
        card.Tapped += (_, e) => e.Handled = true;
        return card.Named(L("Настройки просмотра"));
    }
}
