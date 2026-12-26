package rest.daly.cinema.core

import java.util.concurrent.atomic.AtomicLong
import kotlin.math.pow
import kotlin.random.Random
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.channelFlow
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.jsonObject

// Одни настройки на всех устройствах: docs/decisions.md, «Настройки общие для всех устройств»

@Serializable data class PlayerSettings(val rememberSpeed: Boolean = false, /** Последняя выбранная: действует при rememberSpeed */ val speed: Double? = null)
@Serializable data class UpscaleSettings(val mode: Enhance = Enhance.off, val clean: Boolean = false)
@Serializable data class TogetherSettings(val stickers: Boolean = true, val stickerSound: Boolean = true, /** Последние слова чата поверх видео */ val chatOver: Boolean = true)

/** Скорость, с которой начинать просмотр */
val UserSettings.startSpeed: Float get() = player?.takeIf { it.rememberSpeed }?.speed?.toFloat()?.coerceIn(0.25f, 4f) ?: 1f

/** Те же настройки с тронутыми полями: части сливаются, списки и значения заменяются — как на сервере */
fun UserSettings.with(patch: JsonObject): UserSettings {
    val all = Wire.json.encodeToJsonElement(this).jsonObject.toMutableMap()
    for ((k, v) in patch) all[k] = if (v is JsonObject) JsonObject((all[k] as? JsonObject).orEmpty() + v) else v
    return Wire.json.decodeFromJsonElement(JsonObject(all.filterValues { it !is JsonNull }))
}
/** Пришедшее с сервера. О чём старый сервер молчит, то держим сами */
fun UserSettings.heard(s: UserSettings): UserSettings = s.copy(player = s.player ?: player, upscale = s.upscale ?: upscale, together = s.together ?: together)

/** В открытом плеере: общее правило поменялось, а своё правило тайтла остаётся в силе */
fun SkipSettings.follow(was: SkipSettings, now: SkipSettings): SkipSettings {
    fun one(k: (SkipSettings) -> SkipMode) = if (k(this) == k(was)) k(now) else k(this)
    return SkipSettings(one { it.recap }, one { it.opening }, one { it.ending }, one { it.credits })
}

/** Перемена без полей, которые тронули снова: у каждого поля в очереди остаётся последнее значение */
private fun JsonObject.without(newer: JsonObject): JsonObject = JsonObject(buildMap {
    for ((k, v) in this@without) {
        val n = newer[k]
        if (n == null) put(k, v) else if (v is JsonObject && n is JsonObject) v.without(n).takeIf { it.isNotEmpty() }?.let { put(k, it) }
    }
})

/**
 * Настройки и перемены, о которых сервер ещё не знает. Выбор виден сразу, отказ сервера его возвращает,
 * а без связи он ждёт в очереди — до перезапуска приложения. Уходят перемены по одной, в том порядке, в каком их сделали.
 */
class OwnSettings(private var saved: UserSettings) {
    private val due = mutableListOf<JsonObject>()
    /** Первая из очереди сейчас в пути */
    private var sending = false
    private var late: UserSettings? = null
    val now: UserSettings get() = due.fold(saved) { s, b -> s.with(b) }

    fun change(b: JsonObject) {
        val gone = if (sending) 1 else 0
        val rest = due.drop(gone).map { it.without(b) }.filter { it.isNotEmpty() }
        while (due.size > gone) due.removeAt(due.lastIndex)
        due += rest; due += b
    }
    /** Что отправить следующим; null — всё отправлено */
    fun next(): JsonObject? = due.firstOrNull()?.also { sending = true }
    /** Ответ сервера; null — отказал. true — тем временем поменяли и на другом устройстве: настройки пора перечитать */
    fun done(answer: UserSettings?): Boolean {
        val b = due.removeAt(0)
        sending = false
        if (answer != null) saved = saved.with(b).heard(answer)
        if (due.isNotEmpty()) return false
        val s = late ?: return false
        late = null
        return saved.heard(s) != saved
    }
    /** Не дошло: выбор остаётся и ждёт связи */
    fun lost() { sending = false }
    /** Пока наше в пути, присланное могло о нём не знать. Что ещё не отправлено, ложится поверх */
    fun hear(s: UserSettings) { if (sending) late = s else { saved = saved.heard(s); late = null } }
}

/** Что сервер говорит приложению, пока оно открыто */
@Serializable(Change.Raw::class) sealed interface Change {
    /** Приходят целиком, в том числе после нашей же перемены */
    data class Settings(val settings: UserSettings) : Change
    /** У тайтла поменяли озвучку или другой выбор */
    data class Title(val id: String) : Change
    /** Вход отозвали или закрыли доступ */
    data class Access(val code: String, val message: String) : Change
    /** Связь появилась: без неё могло поменяться что угодно */
    data object Back : Change
    /** Сервер новее приложения */
    data object Unknown : Change

    object Raw : Reader<Change>("Change", { o ->
        when (o.must<String>("type")) {
            "settings" -> Settings(o.must("settings"))
            "title" -> Title(o.must("titleId"))
            "access" -> Access(o.maybe("code") ?: "", o.maybe("message") ?: "")
            else -> Unknown
        }
    })
}

/** Живая связь `/api/me/changes`: после обрыва возвращается сама. Одна на вход: слушать её можно заново сколько угодно раз */
class ChangeLink(private val api: Api) {
    companion object {
        const val LONGEST = 600_000L
        /** Пауза перед новой попыткой: 2 с, 4, 8… до 10 минут; разброс — чтобы после сбоя не вернулись все разом */
        fun delayMs(n: Int, random: Double = Random.nextDouble()): Long = minOf(LONGEST.toDouble(), 2000 * 2.0.pow(minOf(n, 20)) * (0.75 + random / 2)).toLong()
        private val now get() = System.nanoTime() / 1_000_000
    }
    /** Старый сервер о такой связи не знает: до этого времени не спрашиваем, даже если приложение открывали снова */
    private var quiet: Long? = null
    private var woken = CompletableDeferred<Unit>()
    /** Сеть вернулась: не ждём конца паузы */
    fun wake() { woken.complete(Unit) }

    fun news(): Flow<Change> = channelFlow {
        var tries = 0
        var first = true
        while (true) {
            quiet?.let { until -> if (first) send(Change.Back); first = false; delay(until - now) }
            quiet = null
            val opened = AtomicLong()
            var status = 0
            try {
                api.socket("/api/me/changes") { opened.set(now); trySend(Change.Back) }.collect { text ->
                    try { send(Wire.json.decodeFromString<Change>(text)) } catch (_: IllegalArgumentException) {}
                }
            } catch (e: ApiError.Server) { status = e.status } catch (_: ApiError) {}
            // Без связи тоже перечитываем, но один раз: пока приложение спало, всё могло поменяться
            if (first && opened.get() == 0L) send(Change.Back)
            first = false
            // На незнакомый адрес старый сервер отвечает отказом или страницей сайта
            if (status == 404 || status in 200..399) { quiet = now + LONGEST; continue }
            // Связь держалась — прежние неудачи забыты
            if (opened.get() != 0L && now - opened.get() > 30_000) tries = 0
            woken = CompletableDeferred()
            if (withTimeoutOrNull(delayMs(tries++)) { woken.await() } != null) tries = 0
        }
    }
}
