namespace DalyCinema.Core;

// Уведомления на устройстве: что из колокольчика показать. Сервер приложению сам не пишет, оно спрашивает

public static class Notify {
    /// <summary>Больше за раз не показываем: остальное ждёт в колокольчике</summary>
    public const int AtOnce = 8;

    /// <summary>Сейчас тихие часы: 23:00–08:00 переходит через полночь, одинаковые концы — никогда</summary>
    public static bool Covers(this QuietHours q, Date now) {
        var there = q.Zone != null && TimeZoneInfo.TryFindSystemTimeZoneById(q.Zone, out var zone) ? TimeZoneInfo.ConvertTime(now, zone) : q.Offset is { } min && Math.Abs(min) <= 14 * 60 ? now.ToOffset(TimeSpan.FromMinutes(min)) : now.ToLocalTime();
        var (t, a, b) = (there.Hour * 60 + there.Minute, NotifySettings.Minutes(q.From), NotifySettings.Minutes(q.To));
        return a <= b ? t >= a && t < b : t >= a || t < b;
    }

    /// <summary>Модуль выключили, а новости о прежнем остались. Место на диске касается любого сервера</summary>
    public static bool Fits(Notice n, Me me) => n.Kind switch {
        NoticeKind.Request or NoticeKind.Approved or NoticeKind.Declined => me.Has(f => f.Requests),
        NoticeKind.Problem => me.Has(f => f.Downloads) || n.Href is "/admin/system" or "/settings/plugins",
        _ => true,
    };
    /// <summary>Непрочитанное, о чём ещё не говорили и о чём человек хочет знать; старое — первым</summary>
    public static IReadOnlyList<Notice> Fresh(IEnumerable<Notice> all, Me me, IReadOnlySet<string> shown, Date now) {
        var wishes = me.Settings.Notify ?? new();
        // Отложенное тихими часами показанным не считается и придёт после них
        return wishes.Quiet?.Covers(now) == true ? [] : [.. all.Where(n => !n.Read && !shown.Contains(n.Trace) && Fits(n, me) && wishes.Wants(n.Kind.Raw())).OrderBy(n => n.At).TakeLast(AtOnce)];
    }
}
