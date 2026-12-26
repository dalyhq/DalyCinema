using System.Runtime.InteropServices.WindowsRuntime;
using System.Text.Json;
using DalyCinema.Ui;
using Microsoft.Windows.AppLifecycle;
using Microsoft.Windows.AppNotifications;
using Microsoft.Windows.AppNotifications.Builder;
using Windows.Graphics.Imaging;

namespace DalyCinema;

/// <summary>
/// Всплывающие уведомления Windows. Общего почтальона у своих серверов нет: пока приложение запущено — пусть и свёрнуто, — оно само раз в минуту спрашивает колокольчик.
/// Что и когда показывать, решает `Notify` из Core, одинаково с телефоном
/// </summary>
sealed class DevicePush(AppModel app) : Model {
    private const string Key = "push", Shown = "pushShown", Trial = "test", Group = "notices";
    private static readonly string dir = Path.Combine(Places.Cache, "push");
    private static AppNotificationManager? system;
    private static bool registered;

    /// <summary>Человек включил; Windows при этом могла и запретить</summary>
    private bool Wanted { get => Read(field); set => Write(ref field, value); } = app.Prefs.Flag(Key);
    public bool Allowed { get => Read(field); private set => Write(ref field, value); } = true;
    public bool On => Wanted && Allowed;
    /// <summary>Нажали «включить», а Windows не разрешает</summary>
    public bool Denied { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Остальные устройства человека: им пишет сам сервер</summary>
    public IReadOnlyList<PushDevice> Others { get => Read(field); private set => Write(ref field, value); } = [];
    /// <summary>Настройки, прочитанные без окна: тихие часы могли поменять с телефона</summary>
    private Me? fresh;

    /// <summary>О чём бывают вести, теми же группами, что на сайте: только то, что этому человеку приходит</summary>
    public sealed record Topic(string Name, params string[] Kinds);
    public static IReadOnlyList<Topic> Topics(Me me) => [.. new[] {
        new Topic(L("Новые серии"), "episode"),
        new(me.Has(f => f.Downloads) ? L("Фильм вышел в\u00A0хорошем качестве") : L("Фильм вышел"), "released"),
        me.Has(f => f.Requests) ? new(L("Мои заявки"), "available", "approved", "declined") : null,
        new(L("Приглашения в\u00A0комнату"), "invite"),
        new(L("Друзья и\u00A0их советы"), "friend", "advice"),
        me.CanApprove ? new(L("Чужие заявки"), "request") : null,
        me.Roles.Contains(Role.Admin) ? new(L("Неполадки сервера"), "problem") : null,
    }.OfType<Topic>()];

    /// <summary>При запуске, когда окно уже есть. Разрешения не спрашивает</summary>
    public void Begin() {
        if (Wanted) { Register(); Look(); Cold(); }
        _ = new Owner(null, () => Effect(() => App.Now.Window.Front, f => { if (f && Wanted) Look(); }, first: false));
        _ = new Owner(null, () => Launch(() => On && app.Me != null && !App.Now.Window.Front, async (alone, ct) => {
            // Пока окно видно, колокольчик спрашивает оно само
            if (!alone) { fresh = null; return; }
            while (true) {
                await Task.Delay(60_000, ct);
                if (app.Api is not { Token: not null } api) continue;
                try { fresh = await api.Get<Me>("/api/me", ct: ct); } catch (ApiError.Unauthorized e) { app.Handle(e); return; } catch (ApiError) { continue; }
                await app.Inbox.Refresh(app);
            }
        }));
    }
    /// <summary>Без записи в реестре уведомлений у приложения нет. Проверке (`--steps`) они ни к чему</summary>
    private static void Register() {
        if (registered || App.Now.Args["steps"] != null) return;
        try {
            if (!AppNotificationManager.IsSupported()) return;
            if (system == null) {
                system = AppNotificationManager.Default;
                // Подписываются до Register: иначе нажатие запустило бы второй экземпляр
                system.NotificationInvoked += (_, e) => Pressed(e);
            }
            system.Register("DalyCinema", new Uri(Path.Combine(AppContext.BaseDirectory, "Assets", "DalyCinema.ico")));
            registered = true;
        } catch (Exception e) { App.Log(e); }
    }
    /// <summary>Приложение запустилось от нажатия на уведомление</summary>
    private static void Cold() {
        if (!registered) return;
        try { if (AppInstance.GetCurrent().GetActivatedEventArgs() is { Kind: ExtendedActivationKind.AppNotification, Data: AppNotificationActivatedEventArgs e }) Pressed(e); } catch (Exception e) { App.Log(e); }
    }
    /// <summary>Разрешение меняют и в параметрах Windows</summary>
    public void Look() {
        if (App.Now.Args["steps"] != null) return;
        try { Allowed = registered && system?.Setting is AppNotificationSetting.Enabled; } catch (Exception e) { App.Log(e); Allowed = false; }
        if (Allowed) Denied = false;
    }
    public void Turn(bool on) {
        if (!on) { Off(); return; }
        Register(); Look();
        Denied = !Allowed;
        if (Denied) return;
        Wanted = true;
        app.Prefs[Key] = "1"; app.Prefs[Shown] = null;
        // Старое непрочитанное новостью не считаем: запоминаем, на чём начали
        app.Go(() => app.Inbox.Refresh(app));
    }
    private void Off() {
        (Wanted, Denied, fresh) = (false, false, null);
        app.Prefs[Key] = null; app.Prefs[Shown] = null;
        if (!registered) return;
        registered = false;
        app.Go(async () => { try { await system!.RemoveAllAsync(); if (!registered) system.Unregister(); } catch (Exception e) when (e is not OperationCanceledException) { App.Log(e); } });
        try { Directory.Delete(dir, true); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }
    /// <summary>Вышли из аккаунта</summary>
    public void Forget() { Others = []; Off(); }

    public async Task Load() {
        if (app.Api is not { } api) return;
        // Старый сервер такого не знает
        try { Others = [.. (await api.Get<PushState>("/api/me/push")).Devices.Where(d => !d.Current)]; } catch (ApiError.Unauthorized e) { app.Handle(e); } catch (ApiError) { }
    }
    public async Task Remove(PushDevice d) { try { if (app.Api is { } api) await api.Call("DELETE", $"/api/me/push/{d.Id}"); await Load(); } catch (ApiError e) { app.Handle(e); } }

    /// <summary>Свежий ответ колокольчика: о новом говорим, прочитанное убираем. Что пришло, пока человек сидит в этом окне, он видит и так</summary>
    public void Seen(IEnumerable<Notice> all) {
        if (!On || (fresh ?? app.Me) is not { } me || app.Api is not { } api) return;
        var (list, now) = (all.ToList(), DateTimeOffset.UtcNow);
        var unread = list.Where(n => !n.Read).ToList();
        HashSet<string>? before = null;
        try { if (app.Prefs[Shown] is { } s) before = JsonSerializer.Deserialize<HashSet<string>>(s); } catch (JsonException) { }
        var here = App.Now.Window.Active;
        IReadOnlyList<Notice> say = before == null || here ? [] : Notify.Fresh(list, me, before, now);
        // Помним только непрочитанное: список не растёт. Отложенное тихими часами показанным не считается
        var calm = before != null && !here && me.Settings.Notify?.Quiet?.Covers(now) == true;
        app.Prefs[Shown] = JsonSerializer.Serialize(unread.Select(n => n.Trace).Where(t => !calm || before!.Contains(t)));
        app.Go(async () => {
            await Tidy(unread.Select(n => n.Id).ToHashSet());
            // Пачка новостей звучит один раз
            for (var i = 0; i < say.Count; i++) { var n = say[i]; Post(n.Id, n.Title, n.Text, n.Kind.Raw(), n.Href, await Image(api, n), n.At, i > 0, n.Kind == NoticeKind.Invite); }
        });
    }
    /// <summary>Прочитанное здесь или на сайте уходит и из центра уведомлений</summary>
    private static async Task Tidy(IReadOnlySet<string> unread) {
        if (!registered) return;
        try { foreach (var n in await system!.GetAllAsync()) if (n.Group == Group && n.Tag != Trial && !unread.Contains(n.Tag)) await system.RemoveByTagAndGroupAsync(n.Tag, Group); } catch (Exception e) { App.Log(e); }
        try { if (Directory.Exists(dir)) foreach (var f in Directory.GetFiles(dir)) if (!unread.Contains(Path.GetFileNameWithoutExtension(f))) File.Delete(f); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }
    /// <summary>«Проверить»: сервер отвечает, а Windows показывает</summary>
    public async Task Test() {
        if (app.Api is not { } api) return;
        try { await api.Get<NoticeList>("/api/notifications"); } catch (ApiError e) { app.Handle(e); return; }
        Post(Trial, L("Уведомления"), L("Всё работает: новости с\u00A0сервера появятся здесь"), "", "", null, DateTimeOffset.Now, false, false);
    }
    private void Post(string id, string title, string text, string kind, string href, Uri? image, DateTimeOffset at, bool mute, bool urgent) {
        if (!registered) return;
        try {
            var b = new AppNotificationBuilder().AddArgument("id", id).AddArgument("kind", kind).AddArgument("href", href).AddText(title).AddText(text).SetTimeStamp(at).SetTag(id).SetGroup(Group);
            if (image != null) b.SetAppLogoOverride(image);
            if (mute) b.MuteAudio();
            var n = b.BuildNotification();
            // Приглашение ждать не любит
            if (urgent) n.Priority = AppNotificationPriority.High;
            system!.Show(n);
        } catch (Exception e) { App.Log(e); Look(); }
    }
    /// <summary>Картинку Windows берёт только с диска и webp не понимает: перекладываем в квадратный PNG</summary>
    private static async Task<Uri?> Image(Api api, Notice n) {
        try {
            if (api.Image(n.Image, 320) is not { } url || Uri.TryCreate(n.Id, UriKind.Absolute, out _) || n.Id.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0 || await Pictures.Data(url) is not { } data) return null;
            using var from = new MemoryStream(data);
            var d = await BitmapDecoder.CreateAsync(from.AsRandomAccessStream());
            var side = Math.Min(d.PixelWidth, d.PixelHeight);
            // У постера важнее верх
            var cut = new BitmapTransform { ScaledWidth = d.PixelWidth, ScaledHeight = d.PixelHeight, Bounds = new() { X = (d.PixelWidth - side) / 2, Y = (d.PixelHeight - side) / 4, Width = side, Height = side } };
            var px = await d.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, cut, ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
            Directory.CreateDirectory(dir);
            var file = Path.Combine(dir, n.Id + ".png");
            using (var to = File.Create(file)) {
                var e = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, to.AsRandomAccessStream());
                e.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, side, side, 96, 96, px.DetachPixelData());
                await e.FlushAsync();
            }
            return new Uri(file);
        } catch (Exception e) when (e is not OperationCanceledException) { return null; }
    }

    /// <summary>Из чужого потока: Windows сообщает о нажатии, когда ей удобно</summary>
    private static void Pressed(AppNotificationActivatedEventArgs e) {
        string? id = null, kind = null, href = null;
        try { e.Arguments.TryGetValue("id", out id); e.Arguments.TryGetValue("kind", out kind); e.Arguments.TryGetValue("href", out href); } catch (Exception x) { App.Log(x); }
        App.Later(() => App.Now.Model.Push.Tapped(id, kind, href));
    }
    private (string? id, DateTime at) last;
    /// <summary>Нажали уведомление: своё место в приложении или колокольчик, если открывать нечего</summary>
    private void Tapped(string? id, string? kind, string? href) {
        App.Now.Window.Summon();
        // При запуске от нажатия Windows сообщает о нём дважды
        if (id == null || id == Trial || last.id == id && DateTime.UtcNow - last.at < TimeSpan.FromSeconds(10)) return;
        last = (id, DateTime.UtcNow);
        var what = Enum.GetValues<NoticeKind>().Where(k => k.Raw() == kind).DefaultIfEmpty(NoticeKind.Unknown).First();
        app.Go(async () => {
            for (var i = 0; i < 100 && app.Me == null && app.Now is AppModel.Phase.Launching; i++) await Task.Delay(100);
            if (app.Me == null) return;
            if (app.Player != null) await app.ClosePlayer();
            if ((app.RouteOf(href ?? "", what) ?? (what == NoticeKind.Invite ? null : new Route.Notices())) is { } to) app.Jump = to;
            // Не дошло — останется в колокольчике непрочитанным
            try { if (app.Api is { } api) await api.Call("POST", "/api/notifications/read", Wire.Body(("ids", new[] { id }))); } catch (ApiError) { }
            await app.Inbox.Refresh(app);
        });
    }
}
