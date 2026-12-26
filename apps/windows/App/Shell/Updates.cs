using System.ComponentModel;
using System.Diagnostics;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text.Json;
using Rules = DalyCinema.Core.Updates;

namespace DalyCinema;

/// <summary>
/// Обновление изнутри. Что новее и чему верить, решает Core; здесь — расписание, папка и запуск установщика.
/// О новой версии узнаём тихо, а ставится она только по нажатию
/// </summary>
sealed class Updates : Model {
    public enum Step { Found, Loading, Installing, Failed }
    private const string Key = "update";
    private static readonly string root = Path.Combine(Places.Home, "update");
    /// <summary>null — собрано у разработчика: предлагать ему выпуск незачем</summary>
    private static readonly AppRelease? mine = Built.Build > 0 ? AppRelease.Of(Built.Version, Built.Build) : null;
    private readonly AppModel app;

    /// <summary>Установщик новее нас; null — на экране ничего нет</summary>
    private AppFile? Found { get => Read(field); set => Write(ref field, value); }
    public string? Version => Found is { } f ? AppRelease.Named(f.File)?.Version : null;
    public Step Now { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Сколько скачано, 0…1</summary>
    public double Share { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Подписи нет или файл пришёл чужой: сами не ставим, ведём на страницу сервера</summary>
    public bool Outside { get => Read(field); private set => Write(ref field, value); }
    private bool Busy => Now is Step.Loading or Step.Installing;

    private UpdateMemo? memo;
    /// <summary>Своя на каждый запуск: недокачанное продолжаем, пока приложение не закрыли</summary>
    private string? folder;
    /// <summary>Скачано и проверено, но человек успел сесть смотреть. Открытым файл не подменить</summary>
    private FileStream? held;
    /// <summary>Установщик не справился и открыл нас снова</summary>
    private bool stale = App.Now.Args["stale"] != null;

    public Updates(AppModel app) {
        this.app = app;
        try { memo = app.Prefs[Key] is { } s ? Wire.Read<UpdateMemo>(s) : null; } catch (JsonException) { }
    }
    /// <summary>Пока человек вошёл — и когда окна нет, а работает один агент</summary>
    public void Follow() => _ = new Owner(null, () => Launch(() => app.Me == null ? null : app.Api?.Base.ToString(), async (server, ct) => {
        Drop();
        if (server == null || mine == null) return;
        if (memo?.Server == server) Show(memo.Found);
        if (stale && Found != null) Now = Step.Failed;
        stale = false;
        while (true) {
            if (folder == null) await Task.Run(Tidy, ct);
            if (!Busy && Rules.Due(memo, server, DateTimeOffset.UtcNow)) await Check(server, ct);
            await Task.Delay(TimeSpan.FromMinutes(10), ct);
        }
    }));

    /// <summary>Не ответил или ничего об этом не знает — молчим до следующего раза</summary>
    private async Task Check(string server, CancellationToken ct) {
        if (app.Api is not { } api || mine == null) return;
        Keep(new(server, DateTimeOffset.UtcNow, memo?.Server == server ? memo.Found : null));
        try {
            // Сервер сам спрашивает GitHub: первый ответ бывает небыстрым
            var all = await api.Get<AppsInfo>("/api/apps", timeout: Api.Patient, ct: ct);
            ct.ThrowIfCancellationRequested();
            Keep(memo! with { Found = Rules.Pick(all.Apps, mine, Rules.Key) });
            Show(memo.Found);
        } catch (ApiError) { }
    }
    private void Keep(UpdateMemo m) { memo = m; app.Prefs[Key] = System.Text.Encoding.UTF8.GetString(Wire.Write(m)); }
    private void Show(AppFile? f) {
        // Запомненное могло уже стать нами же
        f = f == null || mine == null ? null : Rules.Pick([f], mine, Rules.Key);
        if (f == Found) return;
        held?.Dispose(); held = null;
        if (!Busy) Now = Step.Found;
        (Found, Outside) = (f, f != null && !Rules.Signed(f, Rules.Key));
    }
    private void Drop() { stop?.Cancel(); held?.Dispose(); (stop, held, Found, Now, Share, Outside) = (null, null, null, Step.Found, 0, false); }

    private CancellationTokenSource? stop;
    /// <summary>Нажали «Обновить»</summary>
    public void Run() {
        if (Busy || Found == null) return;
        if (Outside) Ui.Kit.OpenPage(app.Api?.Resolve("/apps")?.AbsoluteUri); else app.Go(Work);
    }
    private async Task Work() {
        stop = new();
        var ct = stop.Token;
        try {
            if (held == null) {
                (Now, Share) = (Step.Loading, 0);
                // Пока человек собирался, могла выйти версия ещё новее, а прежнюю сервер убрал
                if (memo is { } m) await Check(m.Server, ct);
                if (Found == null || Outside) { Now = Step.Found; return; }
                held = await Take(ct);
            }
            // Пока качалось, сели смотреть или закрыли окно: само обновление не начинается, ждём второго нажатия
            if (app.Player != null || !App.Now.Window.Open) { Now = Step.Found; return; }
            Now = Step.Installing;
            using var p = Process.Start(new ProcessStartInfo(held.Name, $"--update {Environment.ProcessId}") { UseShellExecute = false, WorkingDirectory = folder! }) ?? throw new Win32Exception();
            // Запущенный файл держит сама Windows
            held.Dispose(); held = null;
            // Когда всё готово, установщик закроет нас сам. Вышел раньше — не справился
            await p.WaitForExitAsync(ct);
            Now = Step.Failed;
        } catch (OperationCanceledException) { throw; } catch (Exception e) when (!ct.IsCancellationRequested) {
            held?.Dispose(); held = null;
            Now = Step.Failed;
            if (e is SpoiledUpdateException) Outside = true;
            if (e is ApiError or DiskError) app.Handle(e); else App.Log(e);
        }
    }
    private async Task<FileStream> Take(CancellationToken ct) {
        if (app.Api is not { } api || Found is not { } f || mine == null) throw new OperationCanceledException();
        folder ??= await Task.Run(Private, ct);
        var file = await Rules.Take(api, f, mine, Rules.Key, folder, x => App.Later(() => { if (!ct.IsCancellationRequested) Share = Math.Max(Share, Math.Round(x, 2)); }), ct);
        // Вышли из аккаунта, пока мы сюда возвращались
        if (ct.IsCancellationRequested) { file.Dispose(); ct.ThrowIfCancellationRequested(); }
        return file;
    }

    /// <summary>Новая папка, куда пускают только самого человека: между проверкой и запуском файл никто не подменит</summary>
    private static string Private() {
        Tidy();
        var rules = new DirectorySecurity();
        rules.SetAccessRuleProtection(true, false);
        rules.AddAccessRule(new(WindowsIdentity.GetCurrent().User!, FileSystemRights.FullControl, InheritanceFlags.ContainerInherit | InheritanceFlags.ObjectInherit, PropagationFlags.None, AccessControlType.Allow));
        var dir = new DirectoryInfo(Path.Combine(root, Guid.NewGuid().ToString("N")));
        dir.Create(rules);
        return dir.FullName;
    }
    /// <summary>Прежние установщики. Последний мог ещё не закрыться: уберём в другой раз</summary>
    private static void Tidy() { try { if (Directory.Exists(root)) Directory.Delete(root, true); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { } }
}
