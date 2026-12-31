using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace DalyCinema.Ui;

/// <summary>Окно: чёрное до самых краёв, сверху — только кнопки Windows. Помнит размер и место</summary>
sealed partial class MainWindow : Window {
    private readonly AppModel app;
    private readonly Sheets sheets;
    private readonly State<bool> full = new();
    /// <summary>Во весь экран</summary>
    public bool Full { get => full.Value; set { if (full.Value == value) return; (full.Value, mini.Value) = (value, false); Present(); } }
    /// <summary>Маленькое окно поверх остальных — «картинка в картинке»</summary>
    public bool Mini { get => mini.Value; set { if (mini.Value == value) return; (mini.Value, full.Value) = (value, false); Present(); } }
    private readonly State<bool> mini = new();
    /// <summary>Виды окна заводятся по одному на всю жизнь: обычное помнит, что было развёрнуто, а выброшенные системе роняли приложение при выходе</summary>
    private AppWindowPresenter usual = null!, whole = null!, small = null!;
    private void Present() { AppWindow.SetPresenter(Full ? whole ??= FullScreenPresenter.Create() : Mini ? small ??= CompactOverlayPresenter.Create() : usual); Bars(bars); }
    private bool bars = true;
    /// <summary>Полоса сверху и кнопки Windows. Во весь экран полосы нет: она только загораживала бы кадр от мыши</summary>
    public void Bars(bool on) {
        bars = on;
        Strip.Visibility = on && !Full ? Visibility.Visible : Visibility.Collapsed;
        AppWindow.TitleBar.ButtonForegroundColor = on ? Ink.Text1.Color : Microsoft.UI.Colors.Transparent;
        AppWindow.TitleBar.ButtonInactiveForegroundColor = on ? Ink.Text3.Color : Microsoft.UI.Colors.Transparent;
    }
    /// <summary>Окно перед человеком: свёрнутое и закрытое сервер не спрашивает</summary>
    public bool Front => front.Value;
    private readonly State<bool> front = new(true);
    /// <summary>Окно не спрятано к часам; свёрнутое — тоже открытое</summary>
    public bool Open => open.Value;
    private readonly State<bool> open = new(true);
    /// <summary>Человек работает именно в этом окне: оно поверх других</summary>
    public bool Active { get; private set; }
    private long left;
    public Root Root { get; private set; } = null!;
    /// <summary>Полоса, за которую двигают окно; плеер прячет её вместе со своими кнопками</summary>
    public Border Strip { get; } = new() { Height = Metrics.Cap, VerticalAlignment = VerticalAlignment.Top, Background = Ink.Clear };
    /// <summary>Кому первому отдать нажатую клавишу: плеер забирает пробел, стрелки и Esc. true — клавиша обработана</summary>
    public Func<VirtualKey, VirtualKeyModifiers, bool>? Keys { get; set; }

    /// <summary>`quiet` — окна пока не показывают, только значок у часов</summary>
    public MainWindow(AppModel app, Sheets sheets, bool quiet = false) {
        (this.app, this.sheets) = (app, sheets);
        front.Value = open.Value = !quiet;
        Title = "DalyCinema";
        usual = AppWindow.Presenter;
        ExtendsContentIntoTitleBar = true;
        var bar = AppWindow.TitleBar;
        bar.ButtonBackgroundColor = bar.ButtonInactiveBackgroundColor = Microsoft.UI.Colors.Transparent;
        bar.ButtonForegroundColor = Ink.Text1.Color; bar.ButtonInactiveForegroundColor = Ink.Text3.Color; bar.ButtonHoverBackgroundColor = Ink.Fill2.Color; bar.ButtonHoverForegroundColor = Ink.Text1.Color; bar.ButtonPressedBackgroundColor = Ink.Fill3.Color; bar.ButtonPressedForegroundColor = Ink.Text1.Color;
        if (File.Exists(Path.Combine(AppContext.BaseDirectory, "Assets", "DalyCinema.ico"))) AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "DalyCinema.ico"));
        Restore(quiet);
    }
    /// <summary>Содержимое — отдельным шагом: экраны сразу спрашивают App.Now.Window, а внутри конструктора его ещё нет</summary>
    public void Fill() {
        Root = new Root(app, sheets);
        if (Open) Root.Build();
        var view = Box(Root.View, sheets.View, Root.Toast, Strip);
        view.Background = Ink.Night;
        Content = view;
        // Окно унесли на экран с другим масштабом
        view.Loaded += (_, _) => view.XamlRoot.Changed += (_, _) => Least();
        SetTitleBar(Strip);

        view.KeyboardAcceleratorPlacementMode = KeyboardAcceleratorPlacementMode.Hidden;
        view.PreviewKeyDown += (_, e) => e.Handled = Pressed(e.Key);
        // Боковая кнопка мыши — «назад», как в браузере
        view.PointerPressed += (_, e) => { if (e.GetCurrentPoint(view).Properties.IsXButton1Pressed) e.Handled = Root.Back(); };
        VisibilityChanged += (_, e) => front.Value = e.Visible;
        Activated += (_, e) => {
            var on = e.WindowActivationState != WindowActivationState.Deactivated;
            if (on == Active) return;
            Active = on;
            if (!on) left = Environment.TickCount64; else if (left > 0 && Environment.TickCount64 - left >= 60_000) app.Returned();
        };
        AppWindow.Closing += (_, e) => {
            Keep();
            e.Cancel = true;
            // Пока включён домашний агент, приложение остаётся значком у часов. Кино без окна не продолжается
            if (!app.Agents.On) { App.Now.Quit(); return; }
            app.Go(app.ClosePlayer);
            Vanish();
        };
    }
    public void Vanish() { AppWindow.Hide(); front.Value = open.Value = Active = false; left = Environment.TickCount64; Rest(); }
    private CancellationTokenSource? rest;
    /// <summary>Окно убрали к часам: немного ждём — вдруг сразу позовут обратно — и отдаём память. Экраны остаются как были</summary>
    public async void Rest() {
        rest?.Cancel();
        var ct = (rest = new()).Token;
        try {
            await Task.Delay(5000, ct);
            // Плеер ещё прощается с сервером
            while (app.Player != null) await Task.Delay(1000, ct);
            Slim.Down();
        } catch (OperationCanceledException) { }
    }
    /// <summary>Показать окно, где бы оно ни было: из-под других, свёрнутое или спрятанное к часам</summary>
    public void Summon() { rest?.Cancel(); Root.Build(); if (App.Now.Args["steps"] != null) { Under(); return; } AppWindow.Show(); if (widen) { widen = false; (AppWindow.Presenter as OverlappedPresenter)?.Maximize(); } if (AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized } p) p.Restore(); front.Value = open.Value = true; Activate(); SetForegroundWindow(WinRT.Interop.WindowNative.GetWindowHandle(this)); }
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr window);
    /// <summary>Проверка не отбирает у человека клавиатуру и встаёт под его окна</summary>
    public void Under() {
        // Без Activate содержимое не появляется вовсе, поэтому ввод сразу возвращаем тому, у кого он был
        var (me, was) = (WinRT.Interop.WindowNative.GetWindowHandle(this), GetForegroundWindow());
        SetWindowPos(me, 1, 0, 0, 0, 0, 0x13);
        Activate();
        SetWindowPos(me, 1, 0, 0, 0, 0, 0x13);
        if (was != 0 && was != me) SetForegroundWindow(was);
        front.Value = open.Value = true;
    }
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int w, int h, uint how);

    private bool Pressed(VirtualKey key) {
        static bool Down(VirtualKey k) => Microsoft.UI.Input.InputKeyboardSource.GetKeyStateForCurrentThread(k).HasFlag(Windows.UI.Core.CoreVirtualKeyStates.Down);
        var mods = (Down(VirtualKey.Control) ? VirtualKeyModifiers.Control : 0) | (Down(VirtualKey.Shift) ? VirtualKeyModifiers.Shift : 0) | (Down(VirtualKey.Menu) ? VirtualKeyModifiers.Menu : 0);
        // Пока пишут, буквы, пробел и стрелки — это текст
        var typing = FocusManager.GetFocusedElement(Content.XamlRoot) is TextBox or PasswordBox or RichEditBox;
        if (GlanceHover.Pressed(key)) return true;
        if (key == VirtualKey.Escape && sheets.Back()) return true;
        if (!sheets.Any && (!typing || key == VirtualKey.Escape) && Keys?.Invoke(key, mods) == true) return true;
        switch (key) {
            case VirtualKey.F11: Full = !Full; return true;
            case VirtualKey.Escape when Full: Full = false; return true;
            case VirtualKey.Left when mods == VirtualKeyModifiers.Menu && !sheets.Any: return Root.Back();
            case VirtualKey.GoBack: return Root.Back();
            case VirtualKey.F when mods == VirtualKeyModifiers.Control && !sheets.Any && app.Me != null && app.Player == null: Root.Go(Tab.Search); Root.Stack?.Home(); SearchScreen.Type(); return true;
            default: return false;
        }
    }

    /// <summary>Развернуть спрятанное окно — значит показать его: ждём, пока попросят</summary>
    private bool widen;
    private void Restore(bool quiet) {
        var p = (OverlappedPresenter)AppWindow.Presenter;
        Least();
        var area = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        if (app.Prefs["window"]?.Split(',').Select(s => int.TryParse(s, out var n) ? n : 0).ToArray() is [var x, var y, var w, var h, var max] && w > 0 && DisplayArea.GetFromRect(new(x, y, w, h), DisplayAreaFallback.None) != null) {
            AppWindow.MoveAndResize(new RectInt32(x, y, w, h));
            if (max == 1) { if (quiet) widen = true; else p.Maximize(); }
        } else {
            var (w0, h0) = (Math.Min(area.Width, area.Width * 4 / 5), Math.Min(area.Height, area.Height * 5 / 6));
            AppWindow.MoveAndResize(new RectInt32(area.X + (area.Width - w0) / 2, area.Y + (area.Height - h0) / 2, w0, h0));
        }
    }
    /// <summary>Наименьший размер окна. Система считает его в точках экрана, а не в наших: на масштабе 150 % их в полтора раза больше</summary>
    private void Least() {
        if (AppWindow.Presenter is not OverlappedPresenter p || Mini) return;
        (p.PreferredMinimumWidth, p.PreferredMinimumHeight) = ((int)(560 * Dots), (int)(480 * Dots));
    }
    /// <summary>Точек экрана в одной нашей. До первого кадра XamlRoot ещё молчит</summary>
    public double Dots => GetDpiForWindow(WinRT.Interop.WindowNative.GetWindowHandle(this)) / 96.0;
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr window);
    private void Keep() {
        if (AppWindow.Presenter is not OverlappedPresenter p || p.State == OverlappedPresenterState.Minimized) return;
        var max = p.State == OverlappedPresenterState.Maximized;
        // Развёрнутое помнит и свой обычный размер
        var was = app.Prefs["window"]?.Split(',');
        app.Prefs["window"] = max && was is { Length: 5 } ? string.Join(',', [.. was[..4], "1"]) : $"{AppWindow.Position.X},{AppWindow.Position.Y},{AppWindow.Size.Width},{AppWindow.Size.Height},{(max ? 1 : 0)}";
    }
}
