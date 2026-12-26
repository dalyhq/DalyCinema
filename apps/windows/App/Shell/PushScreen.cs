using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Уведомления на устройстве: включить, о чём и когда. То, о чём сообщать, — общее для всех устройств человека</summary>
static class PushScreen {
    private static AppModel app => App.Now.Model;

    public static UIElement Make() {
        var push = app.Push;
        var place = Here<Place>();
        Launch(() => place.Shown && App.Now.Window.Front, async (here, _) => { if (!here) return; push.Look(); await push.Load(); });
        return Screen(L("Уведомления"), () => Column(0,
            Toggle(L("Уведомления на\u00A0это устройство"), () => push.On, push.Turn),
            Live(() => FormNote(push.Denied ? L("Уведомления запрещены в\u00A0настройках системы. Разрешите их там и\u00A0включите ещё раз.") : L("Приходят, пока приложение запущено, даже свёрнутое."))),
            FormRow(L("Открыть настройки"), () => _ = Windows.System.Launcher.LaunchUriAsync(new("ms-settings:notifications")), arrow: false).ShowIf(() => push.Denied),
            FormRow(L("Проверить"), () => app.Go(push.Test), arrow: false).ShowIf(() => push.On),
            Live(() => push.On || push.Others.Count > 0, on => on ? Wishes() : null),
            Column(0, FormHead(L("Где ещё включены")), Each(() => push.Others, d => d.Id, d => FormRow(d.Name, () => app.Go(() => push.Remove(d)), sub: d.Error is { } e ? L("Не дошло: %@", e) : L("Было на связи %@", Format.Ago(d.LastSeenAt)), note: L("Убрать"), arrow: false))).ShowIf(() => push.Others.Count > 0)
        ), column: Metrics.Column);
    }

    private static UIElement Wishes() {
        static NotifySettings Now() => app.Settings?.Notify ?? new();
        static void Save(NotifySettings n) => app.Go(() => app.UpdateSettings(Wire.Body(("notify", Wire.Body(("off", (n.Off ?? []).ToArray()),
            ("quiet", n.Quiet is { } q ? Wire.Body(("from", q.From), ("to", q.To), ("zone", q.Zone ?? ""), ("offset", q.Offset ?? 0)) : null))))));
        static bool Quiet() => Now().Quiet != null;
        // Полчаса — достаточный шаг; время, поставленное на телефоне точнее, остаётся в списке
        static UIElement Clock(string name, Func<QuietHours, string> at, Func<QuietHours, string, QuietHours> set) => Live(() => Now().Quiet is not { } q ? null : NotifySettings.Minutes(at(q)) % 30 == 0 ? "" : at(q), odd => odd == null ? null :
            Pick(name, () => Now().Quiet is { } q ? at(q) : "", [.. Enumerable.Range(0, 48).Select(i => NotifySettings.Clock(i * 30)).Concat(odd.Length > 0 ? [odd] : []).Distinct().Order(StringComparer.Ordinal).Select(t => (t, t))], t => { if (Now().Quiet is { } q) Save(Now() with { Quiet = set(q, t) }); }));
        return Column(0,
            FormHead(L("О чём сообщать")),
            Live(() => app.Me, me => me == null ? null : Column(0, [.. DevicePush.Topics(me).Select(t => Toggle(t.Name, () => Now().Wants(t.Kinds), on => Save(Now().Set(t.Kinds, on))))])),
            FormNote(L("На\u00A0устройства. В\u00A0колокольчике останется всё.")),
            Toggle(L("Тихие часы"), Quiet, on => Save(Now() with { Quiet = on ? Hours("23:00", "08:00") : null })).Margin(top: 24),
            Clock(L("С"), q => q.From, (q, t) => Hours(t, q.To)),
            Clock(L("До"), q => q.To, (q, t) => Hours(q.From, t)),
            FormNote(L("Всё, что придёт за\u00A0это время, покажем после.")));
    }
    /// <summary>Сервер знает пояса по именам IANA, а Windows зовёт их по-своему</summary>
    private static QuietHours Hours(string from, string to) {
        var here = TimeZoneInfo.Local;
        var zone = here.HasIanaId ? here.Id : TimeZoneInfo.TryConvertWindowsIdToIanaId(here.Id, out var iana) ? iana : null;
        return new(from, to, zone, (int)here.GetUtcOffset(DateTimeOffset.UtcNow).TotalMinutes);
    }
}
