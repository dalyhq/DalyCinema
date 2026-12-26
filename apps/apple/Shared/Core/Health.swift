import Foundation

/// Как видео идёт на самом деле — для журнала передачи на сервере. Копит с прошлого `take`.
/// Поля — FlowHealth в apps/web/app/api/types.ts. Кадров на экране система не отдаёт: о них молчим.
struct Health {
    private var from: Double
    private var playedMs = 0.0, stallMs = 0.0
    private var stalls = 0, seeks = 0
    private var playAt: Double?, stallAt: Double?
    private var begun = false
    private var was = Counted()

    /// Счётчики системы с начала видео
    struct Counted: Equatable { var dropped = 0; var netBps: Double?; var error: String? }

    init(_ now: Double) { from = now }

    /// waiting — ждём данные, а не паузу
    mutating func state(playing: Bool, waiting: Bool, _ now: Double) {
        close(now)
        if playing { begun = true; playAt = now }
        if waiting, begun { if !stalled { stalls += 1 }; stallAt = now }
        stalled = waiting && begun
    }
    private var stalled = false
    /// Новое видео: счётчики системы и начальная загрузка — заново
    mutating func fresh(_ now: Double) { close(now); begun = false; stalled = false; was = Counted() }
    /// После перемотки подгрузка — обычное дело, а не беда
    mutating func seek(_ now: Double) { if begun { seeks += 1 }; close(now); begun = false; stalled = false }
    private mutating func close(_ now: Double) {
        if let p = playAt { playedMs += now - p; playAt = nil }
        if let s = stallAt { stallMs += now - s; stallAt = nil }
    }

    mutating func take(_ now: Double, _ c: Counted, aheadMs: Int, rate: Float, driftMs: Double?, hidden: Bool) -> JSONBody.Value {
        let (p, s) = (playAt != nil, stallAt != nil)
        close(now)
        let dropped = c.dropped >= was.dropped ? c.dropped - was.dropped : c.dropped
        var o: [String: JSONBody.Value] = [
            "ms": .int(Int(now - from)), "playedMs": .int(Int(playedMs)), "dropped": .int(dropped), "aheadMs": .int(max(0, aheadMs)),
            "stalls": .int(stalls), "stallMs": .int(Int(stallMs)), "seeks": .int(seeks), "rate": .double(Double(rate)), "hidden": .bool(hidden),
        ]
        if let n = c.netBps, n.isFinite, n > 0 { o["netBps"] = .double(n.rounded()) }
        if let d = driftMs, d.isFinite { o["driftMs"] = .double(d.rounded()) }
        if let e = c.error, e != was.error { o["error"] = .string(e) }
        was = c
        from = now
        (playedMs, stallMs, stalls, seeks) = (0, 0, 0, 0)
        if p { playAt = now }
        if s { stallAt = now }
        return .object(o)
    }
}
