using DalyCinema.Ui;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Markup;
using Microsoft.UI.Xaml.XamlTypeInfo;

namespace DalyCinema;

static class Program {
    [STAThread]
    private static void Main(string[] args) {
        WinRT.ComWrappersSupport.InitializeComWrappers();
        var a = new Args(args);
        // Обе просьбы — от установщика: окна у них нет
        if (a["quit"] != null) { Single.Quit(); return; }
        if (a["goodbye"] != null) { Single.Goodbye(); return; }
        if (!Single.First()) return;
        Application.Start(start => {
            SynchronizationContext.SetSynchronizationContext(new DispatcherQueueSynchronizationContext(DispatcherQueue.GetForCurrentThread()));
            _ = new App(a);
        });
    }
}

/// <summary>`--имя значение` из командной строки; `--имя` без значения — просто есть</summary>
sealed class Args(string[] all) {
    public string? this[string name] => Array.IndexOf(all, "--" + name) is >= 0 and var i ? i + 1 < all.Length && !all[i + 1].StartsWith("--") ? all[i + 1] : "" : null;
    /// <summary>Адрес dalycinema://…, с которым приложение открыл браузер</summary>
    public string? Link => all.FirstOrDefault(a => a.StartsWith("dalycinema://", StringComparison.OrdinalIgnoreCase));
}

sealed partial class App : Application, IXamlMetadataProvider {
    public static App Now { get; private set; } = null!;
    private readonly XamlControlsXamlMetaDataProvider types = new();
    private readonly DispatcherQueue queue = DispatcherQueue.GetForCurrentThread();
    public Args Args { get; }
    public AppModel Model { get; private set; } = null!;
    public MainWindow Window { get; private set; } = null!;
    public Sheets Sheets { get; private set; } = null!;
    public Crashes Crashes { get; } = new();
    private Tray? tray;

    public App(Args args) {
        (Now, Args) = (this, args);
        RequestedTheme = ApplicationTheme.Dark;
        UnhandledException += (_, e) => { Crashes.Hear(e.Exception); Log(e.Exception); e.Handled = true; };
        TaskScheduler.UnobservedTaskException += (_, e) => { Crashes.Hear(e.Exception); Log(e.Exception); e.SetObserved(); };
        AppDomain.CurrentDomain.UnhandledException += (_, e) => { if (e.ExceptionObject is Exception x) { Crashes.Fall(x); Log(x); } };
    }
    public IXamlType GetXamlType(Type type) => types.GetXamlType(type);
    public IXamlType GetXamlType(string fullName) => types.GetXamlType(fullName);
    public XmlnsDefinition[] GetXmlnsDefinitions() => types.GetXmlnsDefinitions();

    /// <summary>Чуть позже, в потоке окна. Звать можно из любого потока</summary>
    public static void Later(Action work) => Now.queue.TryEnqueue(() => work());

    protected override void OnLaunched(LaunchActivatedEventArgs args) {
        // Не открылось — говорим и выходим: невидимый процесс мешал бы и новому запуску, и удалению
        try { Start(); } catch (Exception e) { Crashes.Fall(e); Log(e); if (Args["tray"] == null && Args["steps"] == null) MessageBox(IntPtr.Zero, e.Message, "DalyCinema", 0x10); Environment.Exit(1); }
    }
    [System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)] private static extern int MessageBox(IntPtr window, string text, string title, uint kind);
    private void Start() {
        Resources.MergedDictionaries.Add(new XamlControlsResources());
        Pulse.Later = work => queue.TryEnqueue(DispatcherQueuePriority.High, () => work());
        Sheets = new Sheets();
        Model = new AppModel();
        Owner.Failed = Model.Handle;
        // Запустила сама Windows: окна никто не просил
        var quiet = Args["tray"] != null;
        Window = new MainWindow(Model, Sheets, quiet);
        Window.Fill();
        if (quiet) Window.Rest(); else if (Args["steps"] != null) Window.Under(); else Window.Activate();
        _ = Pictures.Tidy();
        Model.Go(() => Model.Launch(Args["server"] is { Length: > 0 } s ? (s, Args["token"] is { Length: > 0 } t ? t : null) : null));
        Model.Agents.Follow();
        Model.Follow();
        Model.Updates.Follow();
        tray = new Tray(Model);
        Startup.Tidy();
        Model.Push.Begin();
        if (Args.Link is { } link) Model.Go(() => Model.Open(link));
        Single.Listen(c => Later(() => Asked(c)));
        // Без окна и без агента приложению делать нечего: ни при входе в Windows, ни когда последнего агента выключили на сайте
        // У проверки агента обычно нет, а прятать окно к часам ей надо
        if (Args["steps"] == null) _ = new Owner(null, () => Effect(() => !Model.Agents.On && !Window.Open, alone => { if (alone) { Startup.Set(false); Quit(); } }));
        Checks.Begin(this);
    }
    /// <summary>Приложение запустили ещё раз</summary>
    private void Asked(Single.Call c) {
        if (c.Quit) { Quit(); return; }
        if (c.Tray) return;
        Window.Summon();
        if (c.Link is { } link) Model.Go(() => Model.Open(link));
    }

    private bool leaving;
    /// <summary>Закрыться по-человечески: место просмотра уходит на сервер, агент прощается с ним, значок у часов пропадает</summary>
    public async void Quit() {
        if (leaving) return;
        leaving = true;
        Window.Vanish();
        tray?.Dispose();
        async Task Soft(Func<Task> work) { try { await work(); } catch (Exception e) { Log(e); } }
        // Сервер может и не ответить: дольше не ждём
        await Task.WhenAny(Task.WhenAll(Soft(async () => { await Soft(Model.ClosePlayer); await Model.Downloads.Quit(); }), Soft(Model.Agents.Quit)), Task.Delay(4000));
        // Всё сохранено. Application.Exit после полного экрана и маленького окна иногда падает внутри самой WinUI, и Windows показывала бы сбой
        Environment.Exit(0);
    }

    private static readonly Lock writing = new();
    /// <summary>Неожиданные ошибки — в %LOCALAPPDATA%\DalyCinema\errors.log, не больше мегабайта. Токенов и адресов в них нет</summary>
    public static void Log(Exception e) {
        System.Diagnostics.Debug.WriteLine(e);
        try { lock (writing) { var f = Path.Combine(Places.Home, "errors.log"); if (new FileInfo(f) is { Exists: true, Length: > 1 << 20 }) File.Delete(f); File.AppendAllText(f, $"{DateTime.Now:s} {Built.Version} {e}\n\n"); } } catch (IOException) { }
    }
}
