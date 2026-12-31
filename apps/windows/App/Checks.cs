using System.Runtime.InteropServices.WindowsRuntime;
using DalyCinema.Ui;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;

namespace DalyCinema;

/// <summary>
/// Проверка без мыши: `DalyCinema.exe --server http://… --token mock --steps "wait:2 tab:movies shot:movies tap:Каталог size:900x700 shot:narrow" --out C:\shots`.
/// Снимок делает само приложение, поэтому видео и меню на нём не видно. Работает только с `--steps`.
/// </summary>
static class Checks {
    public static async void Begin(App app) {
        if (app.Args["steps"] is not { Length: > 0 } steps) return;
        var dir = app.Args["out"] is { Length: > 0 } o ? o : Path.Combine(Places.Home, "shots");
        Directory.CreateDirectory(dir);
        var log = new StreamWriter(Path.Combine(dir, "log.txt")) { AutoFlush = true };
        for (var i = 0; i < 100 && app.Model.Now is AppModel.Phase.Launching; i++) await Task.Delay(100);
        await Task.Delay(1200);
        foreach (var step in steps.Split(' ', StringSplitOptions.RemoveEmptyEntries)) {
            // Пробел внутри шага — подчёркивание
            var (name, arg) = step.Split(':', 2) is [var a, var b] ? (a, b.Replace('_', ' ')) : (step, "");
            try { log.WriteLine($"{step}: {await Do(app, name, arg, dir)}"); } catch (Exception e) { log.WriteLine($"{step}: ОШИБКА {e}"); }
        }
        log.Dispose();
        // Тем же путём, что и человек: выход при открытом плеере — тоже проверка
        app.Quit();
    }
    private static async Task<string> Do(App app, string name, string arg, string dir) {
        switch (name) {
            case "wait": await Task.Delay(TimeSpan.FromSeconds(double.Parse(arg, System.Globalization.CultureInfo.InvariantCulture))); return "ждали";
            case "size": var s = arg.Split('x'); var d = app.Window.Dots; app.Window.AppWindow.ResizeClient(new((int)(int.Parse(s[0]) * d), (int)(int.Parse(s[1]) * d))); await Task.Delay(500); return "размер";
            case "tab": app.Window.Root.Go(Enum.Parse<Tab>(arg, true)); await Task.Delay(900); return "раздел";
            case "open": var q = arg.Split('/', 3); app.Window.Root.Open(Parse(q)); await Task.Delay(1500); return "экран";
            // Год, карточка по счёту; сами карточки не листаются
            case "recap": var r = arg.Split('/'); RecapScreen.Open(new RecapAsk(int.Parse(r[0]), r.Length > 1 ? int.Parse(r[1]) : 0, true)); await Task.Delay(2500); return "итоги";
            // Ссылка, как из браузера: `link:play/saito?t=95`
            case "link": await app.Model.Open("dalycinema://" + arg); await Task.Delay(1500); return "ссылка";
            case "back": app.Window.Root.Back(); await Task.Delay(500); return "назад";
            case "lang": app.Model.Speak(arg == "auto" ? null : arg); await Task.Delay(1500); return Lang.Code;
            case "tap": var t = Find(app.Window.Content, e => Named(e).Contains(arg, StringComparison.CurrentCultureIgnoreCase)) ?? throw new($"нет «{arg}»"); Tap(t); await Task.Delay(700); return Named(t);
            case "hit": return Hit(app.Window, Find(app.Window.Content, e => Named(e).Contains(arg, StringComparison.CurrentCultureIgnoreCase)) as FrameworkElement ?? throw new($"нет «{arg}»"));
            // Навели курсор — кнопка должна остаться той же самой: перестроилась — нажатие мышью в неё не попадёт
            case "steady": {
                var (bad, all) = (new List<string>(), All(app.Window.Content).OfType<Press>().ToList());
                foreach (var x in all) {
                    if (x.XamlRoot == null || !x.IsLoaded) continue;
                    x.Hover(true); await Task.Delay(30);
                    if (!x.IsLoaded) bad.Add(Named(x) is { Length: > 0 } n ? n : string.Join(" ", All(x).OfType<TextBlock>().Select(t => t.Text)));
                    x.Hover(false); await Task.Delay(10);
                }
                return bad.Count == 0 ? $"кнопок {all.Count}, все на месте" : throw new($"под курсором перестроились {bad.Count} из {all.Count}: {string.Join(", ", bad)}");
            }
            case "slide": var to = arg.Split('/'); (Find(app.Window.Content, e => e is Slider && Named(e).Contains(to[0], StringComparison.CurrentCultureIgnoreCase)) as Slider ?? throw new($"нет «{to[0]}»")).Value = double.Parse(to[1], System.Globalization.CultureInfo.InvariantCulture); await Task.Delay(500); return to[1];
            case "type": var box = Find(app.Window.Content, e => e is TextBox) as TextBox ?? throw new("нет поля"); box.Text = arg; await Task.Delay(1500); return "написано";
            // Дошла бы мышь до каждой кнопки, которую видно на экране
            case "reach": return Reach(app, app.Window.Content);
            // Развернуть карточку, как от курсора: `glance:Название/Кнопка` — ещё и нажать в ней
            case "glance": {
                var (title, button) = arg.Split('/', 2) is [var a1, var b1] ? (a1, b1) : (arg, null);
                var face = await GlanceHover.Try(title);
                var o = face.IsHitTestVisible ? Reach(app, face) : throw new("не пускает мышь");
                if (button == null) return o;
                Tap(Find(face, e => e is Press && Named(e).Contains(button, StringComparison.CurrentCultureIgnoreCase)) ?? throw new($"нет «{button}»")); await Task.Delay(1200);
                return $"{o}; нажата «{button}»; теперь в карточке: {string.Join(", ", All(face).OfType<Press>().Where(x => x.IsLoaded).Select(Named))}";
            }
            // Меню живут в отдельных окнах: на снимке их нет, а в дереве — отдельно от экрана
            case "menu": {
                var open = VisualTreeHelper.GetOpenPopupsForXamlRoot(app.Window.Content.XamlRoot).Where(x => x.Child != null).SelectMany(x => All(x.Child)).ToList();
                if (open.Count == 0) throw new("меню не открыто");
                if (arg.Length > 0) { Tap(open.FirstOrDefault(e => e is Control && Named(e).Contains(arg, StringComparison.CurrentCultureIgnoreCase)) ?? open.FirstOrDefault(e => Named(e).Contains(arg, StringComparison.CurrentCultureIgnoreCase)) ?? throw new($"нет «{arg}»")); await Task.Delay(1000); return $"выбрано «{arg}»"; }
                return string.Join(" | ", open.OfType<TextBlock>().Select(t => t.Text).Where(t => t.Length > 0).Distinct());
            }
            // Закрыли к часам, позвали обратно и сколько занято памяти: `tray wait:20 mem summon mem`
            case "tray": app.Window.Vanish(); await Task.Delay(300); return "у часов";
            case "summon": var from = Environment.TickCount64; app.Window.Summon(); await Task.Delay(1); return $"окно показано, {Environment.TickCount64 - from} мс";
            case "mem": return Memory();
            case "typed": return $"в поле «{(Find(app.Window.Content, e => e is TextBox) as TextBox ?? throw new("нет поля")).Text}»";
            case "scroll": var v = Find(app.Window.Content, e => e is ScrollViewer { ScrollableHeight: > 0 }) as ScrollViewer ?? throw new("нечего крутить"); v.ChangeView(null, v.VerticalOffset + double.Parse(arg), null, true); await Task.Delay(700); return $"{v.VerticalOffset}";
            // Почему элемент не там или не того размера: он и все, кто вокруг
            case "chain": { var o = new System.Text.StringBuilder(); for (var x = Find(app.Window.Content, e => Named(e).Contains(arg, StringComparison.CurrentCultureIgnoreCase)); x != null; x = VisualTreeHelper.GetParent(x)) if (x is FrameworkElement f) o.Append($"\n  {f.GetType().Name} {f.Visibility} {f.ActualWidth:0}×{f.ActualHeight:0} хочет {f.DesiredSize.Width:0}×{f.DesiredSize.Height:0}"); return o.ToString(); }
            case "tree": return "\n" + string.Join("\n", All(app.Window.Content).Select(e => (Named(e), e)).Where(x => x.Item1.Length > 0).Select(x => $"  {x.e.GetType().Name} «{x.Item1}»"));
            // Сети улучшения картинки на этой видеокарте: сверка с эталоном и время. Аргумент — папка с tools/upscale/samples
            case "nets": return await Task.Run(() => Nets(arg));
            case "shot": await Shot(app.Window.Content, Path.Combine(dir, arg + ".png")); return "снято";
            case "grab": await Grab(app.Window, Path.Combine(dir, arg + ".png")); return "снято";
            default: throw new($"не знаю шага {name}");
        }
    }
    /// <summary>Первое число — то, что показывает диспетчер задач</summary>
    private static string Memory() {
        var c = new Counters { Size = (uint)System.Runtime.InteropServices.Marshal.SizeOf<Counters>() };
        if (!K32GetProcessMemoryInfo(-1, ref c, c.Size)) throw new System.ComponentModel.Win32Exception();
        static string M(ulong n) => $"{n / 1048576.0:0.0}";
        return $"своё в памяти {M(c.Own)} МБ, вместе с общим {M(c.Set)}, выделено {M(c.Private)}; .NET: живое {M((ulong)GC.GetTotalMemory(false))}, куча {M((ulong)GC.GetGCMemoryInfo().TotalCommittedBytes)}";
    }
    private struct Counters { public uint Size, Faults; public nuint PeakSet, Set, PeakPaged, Paged, PeakFixed, Fixed, Commit, PeakCommit, Private, Own; public ulong Shared; }
    [System.Runtime.InteropServices.DllImport("kernel32.dll", SetLastError = true)] private static extern bool K32GetProcessMemoryInfo(nint process, ref Counters c, uint size);
    private static string Nets(string samples) {
        var o = new System.Text.StringBuilder();
        using var gpu = new Gpu();
        var small = File.ReadAllBytes(Path.Combine(samples, "in.rgb"));
        foreach (var name in (string[])["light", "fine", "fine-clean", "max", "max-clean"]) {
            var sample = File.ReadAllBytes(Path.Combine(samples, name + ".rgb"));
            o.Append($"\n  {name}: расхождение");
            // Обе точности: своя у этой видеокарты и та, с которой будут считать остальные
            foreach (var half in (bool[])[false, true]) {
                using var g = new Gpu { Half = half };
                var off = Painter.Try(g, name, small, 64, 48, 128, 96).rgb.Zip(sample, (a, b) => Math.Abs(a - b)).Max();
                o.Append($" {off}{(off > 3 ? " — ОШИБКА" : "")}{(half ? " из 255" : ",")}");
            }
            foreach (var (w, h, w2, h2) in ((int, int, int, int)[])[(1280, 720, 2560, 1440), (1920, 1080, 2560, 1440), (1920, 1080, 3840, 2160)]) {
                var big = new byte[w * h * 3];
                for (var i = 0; i < big.Length; i++) big[i] = small[(i / 3 / w % 48 * 64 + i / 3 % w % 64) * 3 + i % 3];
                var (_, ms, bytes) = Painter.Try(gpu, name, big, w, h, w2, h2, 60);
                o.Append($"; {h}p → {h2}p {ms:0.0} мс, слои {bytes >> 20} МБ");
            }
        }
        return o.ToString();
    }
    private static Route Parse(string[] q) => q[0] switch {
        "title" => new Route.Title(q[1]), "person" => new Route.Person(q[1], q.ElementAtOrDefault(2) ?? ""), "collection" => new Route.Collection(q[1], q.ElementAtOrDefault(2) ?? ""), "saga" => new Route.Saga(q[1], q.ElementAtOrDefault(2) ?? ""),
        "plugin" => new Route.Plugin(q[1], q.ElementAtOrDefault(2) ?? "", ""), "account" => new Route.Account(q[1], q.ElementAtOrDefault(2) ?? ""), "friend" => new Route.Friend(q[1], q.ElementAtOrDefault(2) ?? ""), "explore" => new Route.Explore(q[1], q.ElementAtOrDefault(2) ?? "", Scope.All),
        "part" => new Route.Part(Enum.Parse<SettingsPart>(q[1], true)), "agent" => new Route.Agent(q.ElementAtOrDefault(1) == "shared"),
        _ => (Route)Activator.CreateInstance(typeof(Route).GetNestedType(q[0], System.Reflection.BindingFlags.Public | System.Reflection.BindingFlags.IgnoreCase) ?? throw new($"нет экрана {q[0]}"))!,
    };
    public static async Task Shot(UIElement what, string file) {
        var r = new RenderTargetBitmap();
        await r.RenderAsync(what);
        var px = await r.GetPixelsAsync();
        await Save(px.ToArray(), r.PixelWidth, r.PixelHeight, BitmapAlphaMode.Premultiplied, file);
    }
    private static async Task Save(byte[] px, int w, int h, BitmapAlphaMode alpha, string file) {
        using var f = File.Create(file);
        using var s = f.AsRandomAccessStream();
        var e = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, s);
        e.SetPixelData(BitmapPixelFormat.Bgra8, alpha, (uint)w, (uint)h, 96, 96, px);
        await e.FlushAsync();
    }
    /// <summary>Снимок окна средствами Windows: видны видео и меню внутри окна. Чужие окна в кадр не попадают</summary>
    private static async Task Grab(Window window, string file) {
        var h = WinRT.Interop.WindowNative.GetWindowHandle(window);
        GetClientRect(h, out var r);
        var (w, t) = (r.Right, r.Bottom);
        var (screen, head) = (GetDC(IntPtr.Zero), new Header { Size = 40, Width = w, Height = -t, Planes = 1, Bits = 32 });
        var dc = CreateCompatibleDC(screen);
        var map = CreateDIBSection(dc, ref head, 0, out var bits, IntPtr.Zero, 0);
        var was = SelectObject(dc, map);
        // 1 — без рамки, 2 — вместе с тем, что рисует видеокарта
        PrintWindow(h, dc, 3);
        var px = new byte[w * t * 4];
        System.Runtime.InteropServices.Marshal.Copy(bits, px, 0, px.Length);
        SelectObject(dc, was); DeleteObject(map); DeleteDC(dc); ReleaseDC(IntPtr.Zero, screen);
        await Save(px, w, t, BitmapAlphaMode.Ignore, file);
    }
    private struct Rect4 { public int Left, Top, Right, Bottom; }
    private struct Header { public uint Size; public int Width, Height; public ushort Planes, Bits; public uint Compression, Image; public int X, Y; public uint Used, Important; }
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr window, out Rect4 rect);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern IntPtr GetDC(IntPtr window);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr window, IntPtr dc);
    [System.Runtime.InteropServices.DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [System.Runtime.InteropServices.DllImport("gdi32.dll")] private static extern IntPtr CreateDIBSection(IntPtr dc, ref Header head, uint usage, out IntPtr bits, IntPtr section, uint offset);
    [System.Runtime.InteropServices.DllImport("gdi32.dll")] private static extern IntPtr SelectObject(IntPtr dc, IntPtr what);
    [System.Runtime.InteropServices.DllImport("gdi32.dll")] private static extern bool DeleteObject(IntPtr what);
    [System.Runtime.InteropServices.DllImport("gdi32.dll")] private static extern bool DeleteDC(IntPtr dc);

    private static string Named(DependencyObject e) => e is not UIElement u ? "" : AutomationProperties.GetName(u) is { Length: > 0 } n ? n : u is TextBlock t ? t.Text : "";
    private static IEnumerable<DependencyObject> All(DependencyObject e) {
        if (e is UIElement { Visibility: Visibility.Collapsed }) yield break;
        yield return e;
        for (var i = 0; i < VisualTreeHelper.GetChildrenCount(e); i++) foreach (var x in All(VisualTreeHelper.GetChild(e, i))) yield return x;
    }
    /// <summary>Последнее подходящее: окна лежат поверх экрана и стоят позже</summary>
    private static DependencyObject? Find(DependencyObject from, Func<DependencyObject, bool> what) { var all = All(from).Where(what).ToList(); return all.FirstOrDefault(e => e is Control) ?? all.FirstOrDefault(); }
    private static string Reach(App app, UIElement where) {
        var (root, all, bad) = ((FrameworkElement)app.Window.Content, 0, new List<string>());
        foreach (var x in All(where).OfType<Press>().Where(x => x.IsEnabled && x.ActualWidth > 0)) {
            var at = x.TransformToVisual(root).TransformPoint(new(x.ActualWidth / 2, x.ActualHeight / 2));
            if (at.X < 0 || at.Y < 0 || at.X > root.ActualWidth || at.Y > root.ActualHeight) continue;
            all++;
            var under = VisualTreeHelper.FindElementsInHostCoordinates(at, root).ToList();
            if (under.OfType<Press>().FirstOrDefault() != x) bad.Add($"«{Named(x)}» {at.X:0},{at.Y:0}: {string.Join(" < ", under.Take(5).Select(e => $"{e.GetType().Name} «{Named(e)}»"))}");
        }
        return bad.Count == 0 ? $"мышь попадает во все кнопки: {all}" : throw new($"мышь не попадает в {bad.Count} из {all}:\n    {string.Join("\n    ", bad)}");
    }
    /// <summary>Дошла бы сюда мышь: `tap` нажимает в обход её. Кто лежит под курсором и чьим считает это место сама Windows</summary>
    private static string Hit(Window window, FrameworkElement e) {
        var at = e.TransformToVisual(window.Content).TransformPoint(new(e.ActualWidth / 2, e.ActualHeight / 2));
        var under = VisualTreeHelper.FindElementsInHostCoordinates(at, window.Content).Select(x => $"{x.GetType().Name} «{Named(x)}»").Take(8);
        var h = WinRT.Interop.WindowNative.GetWindowHandle(window);
        var d = window.Content.XamlRoot.RasterizationScale;
        var p = new Point { X = (int)(at.X * d), Y = (int)(at.Y * d) };
        ClientToScreen(h, ref p);
        var o = new System.Text.StringBuilder($"{e.ActualWidth:0}×{e.ActualHeight:0} в {at.X:0},{at.Y:0}; масштаб {d}; под курсором: {string.Join(" < ", under)}");
        void Ask(IntPtr w) { var name = new System.Text.StringBuilder(200); GetClassName(w, name, 200); GetWindowRect(w, out var r); o.Append($"\n    {name} {r.Left},{r.Top}–{r.Right},{r.Bottom} видно={IsWindowVisible(w)} включено={IsWindowEnabled(w)} место={SendMessage(w, 0x84, IntPtr.Zero, (IntPtr)((p.Y << 16) | (p.X & 0xFFFF)))}"); }
        Ask(h);
        EnumChildWindows(h, (w, _) => { Ask(w); return true; }, IntPtr.Zero);
        o.Append($"\n    сверху на экране: "); Ask(WindowFromPoint(p));
        return o.ToString();
    }
    private struct Point { public int X, Y; }
    private struct Area { public int Left, Top, Right, Bottom; }
    private delegate bool Each(IntPtr w, IntPtr _);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool ClientToScreen(IntPtr w, ref Point p);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr w, out Area r);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr w);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool IsWindowEnabled(IntPtr w);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern IntPtr WindowFromPoint(Point p);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr w, Each f, IntPtr x);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern IntPtr SendMessage(IntPtr w, uint m, IntPtr a, IntPtr b);
    [System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)] private static extern int GetClassName(IntPtr w, System.Text.StringBuilder name, int max);
    private static void Tap(DependencyObject e) {
        for (var x = e; x != null; x = VisualTreeHelper.GetParent(x)) if (x is Control c && FrameworkElementAutomationPeer.CreatePeerForElement(c) is { } p) {
            if (p.GetPattern(PatternInterface.Invoke) is IInvokeProvider i) { i.Invoke(); return; }
            if (p.GetPattern(PatternInterface.Toggle) is IToggleProvider t) { t.Toggle(); return; }
        }
        throw new("не нажимается");
    }
}
