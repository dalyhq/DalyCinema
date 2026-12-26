using System.Text.Json.Nodes;

namespace DalyCinema.Core;

/// <summary>
/// Как видео идёт на самом деле — для журнала передачи на сервере. Копит с прошлого `Take`, время — в миллисекундах.
/// Поля — FlowHealth в apps/web/app/api/types.ts. Чего система не знает, о том молчим.
/// </summary>
public sealed class Health(double from) {
    /// <summary>Счётчики системы с начала видео</summary>
    public sealed record Counted(int Dropped = 0, double? NetBps = null, string? Error = null);

    private double since = from, playedMs, stallMs;
    private int stalls, seeks;
    private double? playAt, stallAt;
    private bool begun, stalled;
    private Counted was = new();

    /// <summary>waiting — ждём данные, а не паузу</summary>
    public void State(bool playing, bool waiting, double now) {
        Close(now);
        if (playing) { begun = true; playAt = now; }
        if (waiting && begun) { if (!stalled) stalls++; stallAt = now; }
        stalled = waiting && begun;
    }
    /// <summary>Новое видео: счётчики системы и начальная загрузка — заново</summary>
    public void Fresh(double now) { Close(now); begun = stalled = false; was = new(); }
    /// <summary>После перемотки подгрузка — обычное дело, а не беда</summary>
    public void Seek(double now) { if (begun) seeks++; Close(now); begun = stalled = false; }
    private void Close(double now) {
        playedMs += now - playAt ?? 0;
        stallMs += now - stallAt ?? 0;
        playAt = stallAt = null;
    }

    public JsonObject Take(double now, Counted c, int aheadMs, double rate, double? driftMs, bool hidden) {
        var (playing, waiting) = (playAt != null, stallAt != null);
        Close(now);
        static long? Whole(double? x) => x is { } n && double.IsFinite(n) ? (long)Math.Floor(n + 0.5) : null;
        var o = Wire.Filled(("ms", (long)(now - since)), ("playedMs", (long)playedMs), ("dropped", c.Dropped >= was.Dropped ? c.Dropped - was.Dropped : c.Dropped), ("aheadMs", Math.Max(0, aheadMs)),
            ("stalls", stalls), ("stallMs", (long)stallMs), ("seeks", seeks), ("rate", rate), ("hidden", hidden), ("netBps", c.NetBps > 0 ? Whole(c.NetBps) : null), ("driftMs", Whole(driftMs)), ("error", c.Error == was.Error ? null : c.Error));
        (was, since, playedMs, stallMs, stalls, seeks) = (c, now, 0, 0, 0, 0);
        if (playing) playAt = now;
        if (waiting) stallAt = now;
        return o;
    }
}
