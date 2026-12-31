using System.Runtime.InteropServices;
using DalyCinema.Ui;

namespace DalyCinema;

/// <summary>Значок у часов, пока включён хоть один агент: нажатие открывает окно, правая кнопка — меню. Невидимое окно ловит нажатия и перезапуск проводника</summary>
sealed class Tray : IDisposable {
    private const int Message = 0x8001;
    private readonly AppModel app;
    private readonly Proc proc;
    private readonly uint reborn = RegisterWindowMessage("TaskbarCreated");
    private readonly IntPtr window;
    private readonly Owner owner;
    private IntPtr icon;
    private bool wanted, shown;
    private string tip = "";

    public Tray(AppModel app) {
        this.app = app;
        proc = Heard;
        var look = new Class { Size = Marshal.SizeOf<Class>(), Proc = Marshal.GetFunctionPointerForDelegate(proc), Instance = GetModuleHandle(null), Name = "DalyCinemaTray" };
        RegisterClassEx(ref look);
        window = CreateWindowEx(0, look.Name, "DalyCinema", 0, 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, look.Instance, IntPtr.Zero);
        owner = new Owner(null, () => Effect(() => { _ = app.Language; var s = Overall(app.Agents); return (app.Agents.On, s is AgentStatus.Online, s.IsTrouble, $"DalyCinema: {AgentText.Status(s).ToLower()}"); }, k => Show(k.Item1, k.Item2, k.Item3, k.Item4)));
    }
    /// <summary>Значок один на всех: беда любого видна, иначе хватает того, кто на связи</summary>
    private static AgentStatus Overall(Agents all) {
        var on = all.Running.Select(a => a.Status).Concat(all.Home.Holds ? [all.Home.Status] : []).ToList();
        return on.FirstOrDefault(s => s.IsTrouble) ?? on.FirstOrDefault(s => s is AgentStatus.Online) ?? on.FirstOrDefault() ?? new AgentStatus.Off();
    }

    private void Show(bool on, bool alive, bool trouble, string words) {
        (wanted, tip) = (on, words);
        if (!on) { Hide(); return; }
        var was = icon;
        var size = Math.Max(16, GetSystemMetricsForDpi(49, GetDpiForSystem()));
        var data = TrayIcon.Draw(size, 0xF7A43A, alive, trouble);
        icon = CreateIconFromResourceEx(data, data.Length, true, 0x00030000, size, size, 0);
        Tell(shown ? 1 : 0);
        if (was != IntPtr.Zero) DestroyIcon(was);
    }
    private async void Tell(int what) {
        // При входе в Windows часов ещё может не быть: пробуем, пока не появятся
        for (var i = 0; wanted && i < 30; i++) {
            var d = Data();
            if (Shell_NotifyIcon(what, ref d)) { if (what == 0) { shown = true; d.Version = 4; Shell_NotifyIcon(4, ref d); } return; }
            if (what == 1) { what = 0; continue; }
            await Task.Delay(2000);
            if (shown) return;
        }
    }
    private void Hide() { if (!shown) return; shown = false; var d = Data(); Shell_NotifyIcon(2, ref d); }
    // MESSAGE | ICON | TIP | SHOWTIP
    private Icon Data() => new() { Size = Marshal.SizeOf<Icon>(), Window = window, Id = 1, Flags = 0x87, Callback = Message, Picture = icon, Tip = tip.Length > 127 ? tip[..127] : tip, Info = "", Title = "" };

    private IntPtr Heard(IntPtr w, uint m, IntPtr a, IntPtr b) {
        // Ошибка, вышедшая отсюда в Windows, закрыла бы приложение
        try {
            if (m == reborn && reborn != 0) { shown = false; if (wanted) Tell(0); }
            else if (m == Message) switch ((int)(b.ToInt64() & 0xFFFF)) {
                case 0x400 or 0x401: App.Later(App.Now.Window.Summon); break;
                case 0x7B: Choose((short)(a.ToInt64() & 0xFFFF), (short)(a.ToInt64() >> 16 & 0xFFFF)); break;
            }
        } catch (Exception e) { App.Log(e); }
        return DefWindowProc(w, m, a, b);
    }
    /// <summary>Меню Windows, а не своё: своё без открытого окна показать негде</summary>
    private void Choose(int x, int y) {
        var runs = new List<Action?>();
        var menu = CreatePopupMenu();
        void Line(string? text, Action? run = null) { runs.Add(run); AppendMenu(menu, text == null ? 0x800u : run == null ? 0x3u : 0, (nuint)runs.Count, text); }
        var on = app.Agents.Running;
        foreach (var a in on) Line($"{AgentText.Title(a.Kind)}: {AgentText.Status(a.Status).ToLower()}");
        var home = app.Agents.Home;
        if (home.Holds) Line($"{HomeText.Title}: {AgentText.Status(home.Status).ToLower()}");
        Line(null);
        Line(L("Открыть DalyCinema"), App.Now.Window.Summon);
        // Отказали — приостанавливать нечего, что делать, сказано в настройках
        var alive = on.Where(a => !a.Status.IsTrouble).ToList();
        var here = home.Holds && !home.Status.IsTrouble;
        void Pause(bool on) { alive.ForEach(a => a.Pause(on)); if (here) home.Pause(on); }
        if (alive.Any(a => a.Status is not AgentStatus.Paused) || here && home.Status is not AgentStatus.Paused) Line(L("Приостановить"), () => Pause(true));
        else if (alive.Count > 0 || here) Line(L("Продолжить"), () => Pause(false));
        Line(null);
        Line(L("Завершить DalyCinema"), App.Now.Quit);
        // Иначе меню не закроется от нажатия мимо
        SetForegroundWindow(window);
        var picked = TrackPopupMenuEx(menu, 0x100 | 0x80 | 0x2 | (uint)(GetSystemMetrics(40) != 0 ? 0x8 : 0), x, y, window, IntPtr.Zero);
        PostMessage(window, 0, 0, 0);
        DestroyMenu(menu);
        if (picked > 0 && picked <= runs.Count && runs[picked - 1] is { } run) App.Later(run);
    }
    public void Dispose() { owner.Dispose(); wanted = false; Hide(); if (icon != IntPtr.Zero) DestroyIcon(icon); icon = IntPtr.Zero; DestroyWindow(window); }

    private delegate IntPtr Proc(IntPtr window, uint message, IntPtr a, IntPtr b);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct Class { public int Size; public uint Style; public IntPtr Proc; public int More, Extra; public IntPtr Instance, Icon, Cursor, Back; public string? Menu; public string Name; public IntPtr Small; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct Icon {
        public int Size; public IntPtr Window; public int Id, Flags, Callback; public IntPtr Picture;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string Tip;
        public int State, Mask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string Info;
        public int Version;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string Title;
        public int Kind; public Guid Item; public IntPtr Balloon;
    }
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, EntryPoint = "Shell_NotifyIconW")] private static extern bool Shell_NotifyIcon(int what, ref Icon data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "RegisterClassExW")] private static extern ushort RegisterClassEx(ref Class look);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "CreateWindowExW")] private static extern IntPtr CreateWindowEx(int ex, string name, string title, int style, int x, int y, int w, int h, IntPtr parent, IntPtr menu, IntPtr instance, IntPtr more);
    [DllImport("user32.dll", EntryPoint = "DefWindowProcW")] private static extern IntPtr DefWindowProc(IntPtr window, uint message, IntPtr a, IntPtr b);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "RegisterWindowMessageW")] private static extern uint RegisterWindowMessage(string name);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, EntryPoint = "GetModuleHandleW")] private static extern IntPtr GetModuleHandle(string? name);
    [DllImport("user32.dll")] private static extern IntPtr CreateIconFromResourceEx(byte[] data, int size, bool icon, int version, int w, int h, int flags);
    [DllImport("user32.dll")] private static extern bool DestroyIcon(IntPtr icon);
    [DllImport("user32.dll")] private static extern bool DestroyWindow(IntPtr window);
    [DllImport("user32.dll")] private static extern uint GetDpiForSystem();
    [DllImport("user32.dll")] private static extern int GetSystemMetricsForDpi(int what, uint dpi);
    [DllImport("user32.dll")] private static extern int GetSystemMetrics(int what);
    [DllImport("user32.dll")] private static extern IntPtr CreatePopupMenu();
    [DllImport("user32.dll")] private static extern bool DestroyMenu(IntPtr menu);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "AppendMenuW")] private static extern bool AppendMenu(IntPtr menu, uint flags, nuint id, string? text);
    [DllImport("user32.dll")] private static extern int TrackPopupMenuEx(IntPtr menu, uint flags, int x, int y, IntPtr window, IntPtr limits);
    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll", EntryPoint = "PostMessageW")] private static extern bool PostMessage(IntPtr window, uint message, nint a, nint b);
}
