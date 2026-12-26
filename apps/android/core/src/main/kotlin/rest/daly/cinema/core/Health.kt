package rest.daly.cinema.core

import kotlin.math.roundToLong
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject

/**
 * Как видео идёт на самом деле — для журнала передачи на сервере. Копит с прошлого `take`, время — в миллисекундах.
 * Поля — FlowHealth в apps/web/app/api/types.ts. Чего система не знает, о том молчим.
 */
class Health(private var from: Double) {
    /** Счётчики системы с начала видео */
    data class Counted(val dropped: Int = 0, val netBps: Double? = null, val error: String? = null)

    private var playedMs = 0.0
    private var stallMs = 0.0
    private var stalls = 0
    private var seeks = 0
    private var playAt: Double? = null
    private var stallAt: Double? = null
    private var begun = false
    private var stalled = false
    private var was = Counted()

    /** waiting — ждём данные, а не паузу */
    fun state(playing: Boolean, waiting: Boolean, now: Double) {
        close(now)
        if (playing) { begun = true; playAt = now }
        if (waiting && begun) { if (!stalled) stalls++; stallAt = now }
        stalled = waiting && begun
    }
    /** Новое видео: счётчики системы и начальная загрузка — заново */
    fun fresh(now: Double) { close(now); begun = false; stalled = false; was = Counted() }
    /** После перемотки подгрузка — обычное дело, а не беда */
    fun seek(now: Double) { if (begun) seeks++; close(now); begun = false; stalled = false }
    private fun close(now: Double) {
        playAt?.let { playedMs += now - it }
        stallAt?.let { stallMs += now - it }
        playAt = null
        stallAt = null
    }

    fun take(now: Double, c: Counted, aheadMs: Int, rate: Float, driftMs: Double?, hidden: Boolean): JsonObject {
        val playing = playAt != null; val waiting = stallAt != null
        close(now)
        val o = body(
            "ms" to (now - from).toLong(), "playedMs" to playedMs.toLong(), "dropped" to if (c.dropped >= was.dropped) c.dropped - was.dropped else c.dropped, "aheadMs" to maxOf(0, aheadMs),
            "stalls" to stalls, "stallMs" to stallMs.toLong(), "seeks" to seeks, "rate" to rate, "hidden" to hidden,
            "netBps" to c.netBps?.takeIf { it.isFinite() && it > 0 }?.roundToLong(), "driftMs" to driftMs?.takeIf { it.isFinite() }?.roundToLong(), "error" to c.error?.takeIf { it != was.error },
        )
        was = c
        from = now
        playedMs = 0.0; stallMs = 0.0; stalls = 0; seeks = 0
        if (playing) playAt = now
        if (waiting) stallAt = now
        return JsonObject(o.filterValues { it !is JsonNull })
    }
}
