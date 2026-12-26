using System.Text;
using Microsoft.UI.Xaml;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;

namespace DalyCinema.Ui;

/// <summary>Вход на сайт плагина: пароль с кодом, cookie, ключ или страница самого сайта. Введённое живёт только в памяти: ни на диск, ни в журнал пароли и ключи не попадают</summary>
static class PluginSignInForm {
    public static FrameworkElement Make(MyPlugin p, IReadOnlyList<PluginLogin> ways, Action<MyPlugin> done) => new Form(p, ways, done).View();

    private sealed class Form(MyPlugin p, IReadOnlyList<PluginLogin> ways, Action<MyPlugin> done) {
        private readonly AppModel app = App.Now.Model;
        private readonly string path = $"/api/me/plugins/{p.Id}";
        private readonly State<string> kind = new((ways.FirstOrDefault(w => w.Kind == p.Account.Way) ?? ways[0]).Kind);
        private readonly State<string> login = new(p.Account.Login ?? ""), secret = new(""), code = new(""), agent = new(p.Account.UserAgent ?? "");
        /// <summary>Сайт просит одноразовый код: его слова</summary>
        private readonly State<string?> ask = new();
        private readonly State<CookieTaken?> taken = new();
        private readonly State<string?> problem = new();
        private readonly State<bool> busy = new();
        /// <summary>Открыли сайт и ждём, пока человек там войдёт</summary>
        private readonly State<bool> visiting = new();
        private readonly State<PluginOAuthStart?> device = new();
        private CancellationTokenSource? going;
        private bool gone;

        private PluginLogin Way => ways.First(w => w.Kind == kind.Value);
        private string Site => Way.Label ?? p.Name;
        private bool Ready => kind.Value switch {
            "password" => login.Value.Length > 0 && secret.Value.Length > 0 && (ask.Value == null || code.Value.Trim().Length > 0),
            "token" => secret.Value.Trim().Length > 0,
            _ => taken.Value != null,
        };
        private void Choose(string k) { if (kind.Value == k) return; going?.Cancel(); kind.Value = k; problem.Value = null; ask.Value = null; code.Value = ""; secret.Value = ""; }

        /// <summary>Ушли с экрана или передумали — работа бросается молча</summary>
        private void Run(Func<Api, CancellationToken, Task<MyPlugin?>> work) {
            if (busy.Value || app.Api is not { } api) return;
            (busy.Value, problem.Value) = (true, null);
            var stop = going = new CancellationTokenSource();
            app.Go(async () => {
                try {
                    var next = await work(api, stop.Token);
                    if (next != null && !gone) done(next);
                } catch (Exception) when (stop.IsCancellationRequested) { } catch (ApiError.Server e) when (e.Code == "plugin_code") { code.Value = ""; ask.Value = e.Message; } catch (ApiError e) when (e is not ApiError.Unauthorized) { problem.Value = e.Message; } finally { busy.Value = false; }
            });
        }
        private void Enter() {
            if (!Ready) return;
            Run(async (api, ct) => await api.Send<MyPlugin>("PUT", $"{path}/account", kind.Value switch {
                "password" => Wire.Filled(("way", "password"), ("userAgent", agent.Value.Trim()), ("login", login.Value), ("password", secret.Value), ("code", ask.Value == null ? null : code.Value.Trim())),
                "token" => Wire.Body(("way", "token"), ("userAgent", agent.Value.Trim()), ("token", secret.Value.Trim())),
                _ => Wire.Filled(("way", "cookie"), ("userAgent", agent.Value.Trim()), ("cookies", taken.Value!.Line), ("site", taken.Value.Host), ("endsAt", taken.Value.Until?.UtcDateTime.ToString("yyyy-MM-dd'T'HH:mm:ss.fff'Z'", System.Globalization.CultureInfo.InvariantCulture))),
            }, Api.Patient, ct));
        }

        private void ViaSite() => Run(async (api, ct) => {
            async Task<bool> Finish(string state) => (await api.Send<PluginFinished>("POST", $"{path}/oauth/finish", Wire.Body(("state", state)), Api.Patient, ct)).Done;
            var start = await api.Send<PluginOAuthStart>("POST", $"{path}/oauth", Wire.Body(("app", true)), Api.Patient, ct);
            if (start.UserCode != null) {
                device.Value = start;
                try {
                    // Код ещё жив, даже если моргнула сеть
                    while (true) { try { if (await Finish(start.State)) break; } catch (ApiError.Offline) when (!ct.IsCancellationRequested) { } await Task.Delay(Math.Max(1000, start.IntervalMs ?? 5000), ct); }
                } finally { device.Value = null; }
            } else if (await Visit(start.Url, ct) is not { } state || !await Finish(state)) { problem.Value = L("Не\u00A0получилось"); return null; }
            App.Now.Window.Summon();
            return (await api.Get<Lossy<MyPlugin>>("/api/me/plugins", ct: ct)).FirstOrDefault(x => x.Id == p.Id);
        });
        /// <summary>Чужой сайт в браузере: назад по ссылке приходит только одноразовый `state` — ни кода, ни токена в нём нет</summary>
        private async Task<string?> Visit(string url, CancellationToken ct) {
            if (PluginParts.SafeLink(url) is not { } u) return null;
            var back = new TaskCompletionSource<string?>();
            app.Site = back;
            visiting.Value = true;
            OpenPage(u.AbsoluteUri);
            try { return await back.Task.WaitAsync(ct); } finally { visiting.Value = false; if (app.Site == back) app.Site = null; }
        }

        private void Read(string text) {
            problem.Value = null;
            IReadOnlyList<string> hosts = Way.Hosts is { Count: > 0 } own ? own : p.Hosts;
            try { taken.Value = Cookies.Take(Cookies.Read(text), hosts); } catch (CookieError e) {
                taken.Value = null;
                problem.Value = e.Problem switch {
                    CookieProblem.Alien => L("Здесь cookie других сайтов, а\u00A0нужны для\u00A0%@", hosts.FirstOrDefault()?.Replace("*.", "") ?? ""),
                    CookieProblem.Stale => L("Срок этих cookie вышел. Войдите на\u00A0сайт в\u00A0браузере и\u00A0выгрузите их заново"),
                    _ => L("Здесь нет cookie. Нужна выгрузка из\u00A0браузера или строка «имя=значение»"),
                };
            }
        }
        private void Read(StorageFile f) => app.Go(async () => {
            var data = await Files.Read(f, 5 << 20);
            if (data == null) problem.Value = L("Файл не\u00A0прочитался. Выгрузка cookie не\u00A0бывает больше 5\u00A0МБ"); else Read(Encoding.UTF8.GetString(data));
        });
        private void Paste() => app.Go(async () => {
            string text;
            // Буфер обмена бывает занят другим приложением
            try { var c = Clipboard.GetContent(); text = c.Contains(StandardDataFormats.Text) ? await c.GetTextAsync() : ""; } catch (Exception) { text = ""; }
            Read(text);
        });

        public FrameworkElement View() {
            OnGone(() => { gone = true; going?.Cancel(); });
            return Column(16,
                ways.Count < 2 ? null : Wrapped(6, 6, ways.Select(w => Chip(() => Name(w.Kind), () => Choose(w.Kind), () => kind.Value == w.Kind))),
                Live(() => kind.Value, k => k switch {
                    "password" => Column(14, Rows.Labeled(Way.Label ?? L("Имя на\u00A0сайте"), login), Rows.Labeled(L("Пароль"), secret, secret: true, done: Enter),
                        // Осталось ввести только код: курсор сразу в нём
                        Live(() => ask.Value != null, on => on ? Column(6, Rows.Labeled(L("Одноразовый код"), code, done: Enter, focus: true), Txt(() => ask.Value ?? "", 13, color: Ink.Text3)) : null)),
                    "token" => Rows.Labeled(Way.Label ?? L("Ключ"), secret, secret: true, done: Enter),
                    "cookie" => CookieFields(),
                    _ => null,
                }),
                Live(() => Way.Note, note => note == null ? null : Txt(note, 13, color: Ink.Text3)),
                Live(() => device.Value, d => d == null ? null : Code(d)),
                Live(() => problem.Value is { } w ? Problem(w) : null),
                Live(() => (kind.Value == "oauth", waits: visiting.Value, code: device.Value != null, asked: ask.Value != null), k => k switch {
                    (true, _, _, _) when p.NoOauth == true => Txt(L("Администратор ещё не\u00A0настроил вход через этот сайт."), 15, color: Ink.Text3),
                    (true, true, _, _) => Expect(),
                    (true, _, true, _) => null,
                    (true, _, _, _) => PlayButton(L("Войти через %@", Site), ViaSite).Wait(() => busy.Value),
                    _ => PlayButton(k.asked ? L("Подтвердить") : L("Подключить"), Enter).Wait(() => busy.Value).When(() => busy.Value || Ready),
                }));
        }
        private static string Name(string kind) => kind switch { "password" => L("Пароль"), "cookie" => "Cookie", "token" => L("Ключ"), _ => L("Через сайт") };

        private Flex CookieFields() => Column(14,
            Live(() => taken.Value is { } t ? Row(16, Column(2, Txt(t.Host is { } h ? L("Взяли %@ для\u00A0%@", t.Names.Count, h) : L("Взяли %@", t.Names.Count), 15), t.Until is { } until ? Txt(L("Действуют до\u00A0%@", Format.Day(DateOnly.FromDateTime(until.LocalDateTime))), 13, color: Ink.Text3) : null).Grow(), TextButton(L("Убрать"), () => taken.Value = null, quiet: true)) : null),
            Column(8, Wrapped(8, 8, GhostButton(L("Выбрать файл…"), () => app.Go(async () => { if (await Files.Pick("*") is { } f && !gone) Read(f); }), Ic.file, compact: true), GhostButton(L("Вставить"), Paste, compact: true)),
                Txt(L("cookies.txt, JSON, таблица. Лишнее не\u00A0уйдёт."), 13, color: Ink.Text3)),
            Rows.Labeled("User-Agent", agent, L("Тот же браузер, откуда cookie"), done: Enter)).Also(c => c.Background = Ink.Clear).Drops(Read, "Cookie");

        private Flex Expect() => Row(12, Spin(18), Txt(L("Ждём, пока вы подтвердите вход…"), 15, color: Ink.Text2).Grow(), TextButton(L("Отмена"), () => going?.Cancel(), quiet: true)).Least(height: 46);
        /// <summary>Сайт просит ввести код у себя</summary>
        private Flex Code(PluginOAuthStart d) {
            var (page, full) = (PluginParts.SafeLink(d.Url), PluginParts.SafeLink(d.UrlComplete ?? d.Url));
            return Column(10, Txt(L("Откройте сайт и\u00A0введите там этот код"), 15, color: Ink.Text2),
                Txt(d.UserCode ?? "", 30, Weight.Bold, digits: true).Also(t => t.IsTextSelectionEnabled = true),
                page == null ? null : Txt(page.Host + page.AbsolutePath, 15, color: Ink.Text2),
                full == null ? null : GhostButton(L("Открыть %@", Site), () => OpenPage(full.AbsoluteUri), Ic.external, compact: true),
                Expect());
        }
    }
}
