using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

static partial class Kit {
    /// <summary>Страница в браузере человека: там уже есть его вход. Открываются только обычные адреса</summary>
    public static void OpenPage(string? url) { if (App.Now.Args["steps"] == null && Uri.TryCreate(url, UriKind.Absolute, out var u) && u.Scheme is "http" or "https") _ = Windows.System.Launcher.LaunchUriAsync(u); }
    /// <summary>Место в другом приложении, а если его здесь нет — та же страница в браузере</summary>
    public static void OpenApp(Uri? app, Uri? page) {
        if (app == null) OpenPage(page?.AbsoluteUri);
        else if (App.Now.Args["steps"] == null) _ = Windows.System.Launcher.LaunchUriAsync(app, new Windows.System.LauncherOptions { FallbackUri = page });
    }
    public const string ProjectPolicy = "https://cinema.daly.rest/privacy";

    public static Canvas QrCode(string text, double size) {
        var c = new Canvas { Width = size, Height = size };
        if (Qr.Matrix(text) is not { } m) return c;
        var n = size / (m.Length + 4);
        c.Children.Add(Plate(null, Ink.Snow, 10).Size(size, size));
        var d = new System.Text.StringBuilder();
        for (var y = 0; y < m.Length; y++) for (var x = 0; x < m.Length; x++) if (m[y][x]) d.Append($"M{x} {y}h1v1h-1Z");
        c.Children.Add(new Microsoft.UI.Xaml.Shapes.Path { Data = Shape(d.ToString()), Fill = Ink.Night, RenderTransform = new Microsoft.UI.Xaml.Media.CompositeTransform { ScaleX = n, ScaleY = n, TranslateX = n * 2, TranslateY = n * 2 } });
        return c;
    }
}

/// <summary>Всё до главной: адрес сервера, вход по коду, ожидание роли</summary>
static class Gate {
    private static AppModel app => App.Now.Model;

    // Скачанное — обычный экран со своей шапкой, а не окошко посередине. Причина молчания сервера меняется, а он стоит на месте
    public static UIElement Make() => Live(() => app.Now is AppModel.Phase.Offline && app.Downloads.Any, alone => alone ? DownloadsScreen.Alone() : Live(() => app.Now switch {
        AppModel.Phase.Server p => Middle(ServerForm(p.Error)),
        AppModel.Phase.Login p => Middle(Login(p.Methods, p.Error)),
        AppModel.Phase.Offline p => Offline(p.Why),
        AppModel.Phase.Waiting p => Stuck(Ic.hourglass, L("Ждём доступа"), L("%@, вы вошли. Осталось, чтобы администратор сервера выдал вам роль зрителя.", p.Me.Name), L("Проверить"), app.LoadMe),
        _ => Glyph(72).Center().Mid(),
    }));
    private static ScrollViewer Middle(FrameworkElement e) => Scroll(e.Center().Mid().Margin(24, Metrics.Cap + 24, 24, 24));

    private static UIElement Offline(string why) {
        // Сервер вернулся — человек уже внутри, нажимать ничего не нужно
        Launch(async ct => { while (true) { await Task.Delay(5000, ct); await app.Launch(); } });
        var silent = L("Сервер не отвечает");
        return Stuck(Ic.offline, silent, why == silent ? app.ServerHost : $"{app.ServerHost}\n{why}", L("Повторить"), () => app.Launch());
    }
    private static UIElement Stuck(string icon, string title, string text, string action, Func<Task> run) =>
        Column(4, MessageView(icon, title, text, action, () => app.Go(run)), TextButton(L("Другой сервер"), () => app.Go(app.ChangeServer), quiet: true).Center()).Center().Mid();

    private static FrameworkElement ServerForm(string? error) {
        var address = app.Address; var busy = new State<bool>();
        void Run(Func<Task> work) { if (busy.Value) return; busy.Value = true; app.Go(async () => { try { await work(); } finally { busy.Value = false; } }); }
        void Go() { if (!string.IsNullOrWhiteSpace(address.Value)) Run(() => app.Connect(address.Value)); }
        return Column(16, Logo(20).Margin(bottom: 14), Heading(L("Где ваш кинозал?"), 30), Txt(L("Введите адрес своего сервера DalyCinema."), 15, color: Ink.Text2),
            Field(address, L("Введите адрес своего сервера DalyCinema."), "cinema.example.com", 300, plain: true, done: Go, focus: true),
            error == null ? null : Row(8, Sign(Ic.alert, 18), Txt(error, 14).Grow()),
            PlayButton(L("Подключиться"), Go).Wide().Wait(() => busy.Value).When(() => busy.Value || !string.IsNullOrWhiteSpace(address.Value)),
            Wrapped(34, 4, Built.Demo.Length == 0 ? null : TextButton(L("Попробовать демо"), () => Run(app.TryDemo)).When(() => !busy.Value), TextButton(L("Политика конфиденциальности"), () => OpenPage(Kit.ProjectPolicy), quiet: true)).Margin(left: 10)).Size(400);
    }

    private static FrameworkElement Login(AuthMethods methods, string? error) {
        var code = new State<DeviceStart?>(); var problem = new State<string?>(error); var waiting = new State<bool>(); var attempt = new State<int>(); var guest = new State<bool>();
        void Page(DeviceStart c) => OpenPage(app.Api?.Resolve(c.VerifyUrl)?.AbsoluteUri);
        Launch(() => attempt.Value, async (n, ct) => {
            if (n == 0 || app.Api is not { } api) return;
            problem.Value = null;
            void Expired() { code.Value = null; problem.Value = L("Код устарел. Попробуйте ещё раз"); }
            try {
                var c = await api.Send<DeviceStart>("POST", "/api/auth/device/start", Wire.Body(("name", AppModel.DeviceName), ("platform", AppModel.Platform)), ct: ct);
                code.Value = c;
                waiting.Value = true;
                Page(c);
                var until = DateTime.UtcNow.AddMilliseconds(c.ExpiresInMs);
                while (DateTime.UtcNow < until) {
                    await Task.Delay(Math.Max(1000, c.IntervalMs), ct);
                    DevicePoll r;
                    // Моргнула сеть — код ещё жив
                    try { r = await api.Send<DevicePoll>("POST", "/api/auth/device/poll", Wire.Body(("deviceCode", c.DeviceCode)), ct: ct); } catch (ApiError.Offline) { continue; }
                    if (r is not { Status: "ok", Token: { } token }) continue;
                    // Браузер стоит поверх: возвращаем человека в приложение
                    App.Now.Window.Summon();
                    app.Go(() => app.SignedIn(token));
                    return;
                }
                Expired();
            } catch (ApiError e) { if (e.IsNotFound) Expired(); else problem.Value = e.Message; } finally { waiting.Value = false; }
        });
        void Demo() { if (guest.Value) return; guest.Value = true; problem.Value = null; app.Go(async () => { try { await app.Enter("demo"); } catch (ApiError e) { problem.Value = e.Message; } finally { guest.Value = false; } }); }
        return Column(14, Glyph(84).Center(), Heading(methods.ServerName, 30).Also(t => t.TextAlignment = TextAlignment.Center), Txt(app.ServerHost, 15, color: Ink.Text3, middle: true),
            new Grid { Height = 40 },
            Live(() => waiting.Value && code.Value is { } c ? Column(8, Txt(L("Подтвердите вход на сайте. Код должен совпасть:"), 14, color: Ink.Text2, middle: true), Txt(c.UserCode, 32, Weight.Bold, middle: true, digits: true).Also(t => t.IsTextSelectionEnabled = true)) : null),
            Live(() => problem.Value is { } p ? Txt(p, 14, middle: true) : null),
            Live(() => PlayButton(waiting.Value ? L("Открыть сайт ещё раз") : methods.Oidc is { } way ? L("Войти через %@", way.Name) : L("Войти"), () => { if (waiting.Value && code.Value is { } c) Page(c); else attempt.Value++; }).Wide()),
            Column(0, methods.Local == true ? TextButton(L("По\u00A0имени и\u00A0паролю"), () => ByName(), quiet: true).Center() : null, methods.Demo == true ? TextButton(L("Попробовать демо"), Demo, quiet: true).Center() : null,
                TextButton(L("Другой сервер"), () => app.Go(app.ChangeServer), quiet: true).Center())).Size(380);
    }

    /// <summary>Вход по имени и паролю: для своих учётных записей сервера, без сайта и без провайдера</summary>
    private static void ByName() => Panel(L("Вход"), s => {
        var name = new State<string>(""); var password = new State<string>(""); var problem = new State<string?>(); var busy = new State<bool>();
        bool Ready() => !string.IsNullOrWhiteSpace(name.Value) && password.Value.Length > 0;
        void Go() {
            if (!Ready() || busy.Value) return;
            busy.Value = true; problem.Value = null;
            app.Go(async () => { try { await app.Enter("local", ("login", name.Value.Trim()), ("password", password.Value)); s.Close(); } catch (ApiError e) { problem.Value = e.Message; } finally { busy.Value = false; } });
        }
        return Column(12, Field(name, L("Имя"), plain: true, focus: true), Field(password, L("Пароль"), limit: 300, secret: true, done: Go), Live(() => problem.Value is { } p ? Txt(p, 14) : null),
            PlayButton(L("Войти"), Go).Wide().Wait(() => busy.Value).When(Ready));
    }, 400);
}
