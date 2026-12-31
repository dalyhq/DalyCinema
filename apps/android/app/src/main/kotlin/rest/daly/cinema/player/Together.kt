package rest.daly.cinema.player

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlin.math.IEEErem
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.JumpWatch
import rest.daly.cinema.core.Keeper
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Reconnect
import rest.daly.cinema.core.Room
import rest.daly.cinema.core.RoomHear
import rest.daly.cinema.core.RoomLine
import rest.daly.cinema.core.RoomSay
import rest.daly.cinema.core.RoomState
import rest.daly.cinema.core.ServerClock
import rest.daly.cinema.core.ServerTime
import rest.daly.cinema.core.Socket
import rest.daly.cinema.core.Picture
import rest.daly.cinema.core.Sticker
import rest.daly.cinema.core.StickerThrow
import rest.daly.cinema.core.Throttle
import rest.daly.cinema.core.Wire
import rest.daly.cinema.ui.GifSearch
import rest.daly.cinema.ui.StickerStore

/**
 * Комната в плеере: связь, часы и общее место. Пока она есть, управление плеера идёт сюда.
 * Логика — apps/web/app/composables/useTogether.ts и WatchTogether.swift. `leading` — комнату создали здесь: место в ней задаём мы.
 */
class Together(val id: String, var leading: Boolean, private val player: PlayerModel, private val me: String?) {
    private companion object {
        const val TICK = 250L
        const val PING = 5000.0
        /** Столько тишины — и связь считаем оборванной: сама система замечает это не скоро */
        const val DEAD = 13_000.0
        /** Короткую подгрузку после перемотки не объявляем: из-за неё остановились бы все */
        const val NOT_READY = 400.0
    }
    private val api = player.api
    private val scope = player.scope

    var room by mutableStateOf<Room?>(null)
        private set
    var linked by mutableStateOf(false)
        private set
    /** Кого ждём */
    val waits: List<String> get() = room?.waits(me) ?: emptyList()
    val isHost: Boolean get() = room != null && room?.host?.id == me

    private val clock = ServerClock()
    private val keeper = Keeper()
    private val jumps = JumpWatch()
    private var socket: Socket? = null
    private var line: Job? = null
    /** Растёт с каждой попыткой связи: ответы прежних не в счёт */
    private var run = 0
    private var tries = 0
    private var heard = 0.0
    private var pinged = 0.0
    private var told: Boolean? = null
    private var doubtSince: Double? = null
    private val first = CompletableDeferred<Unit>()
    private var retry: Job? = null
    private var beat: Job? = null
    private var closed = false
    private val net = player.app.context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
    private val watch = object : ConnectivityManager.NetworkCallback() { override fun onAvailable(network: Network) { scope.launch { online() } } }

    private val local: Double get() = System.currentTimeMillis().toDouble()
    /** Место комнаты */
    val position: Double get() = room?.position(clock.now(local), player.durationMs.takeIf { it > 0 }?.toDouble() ?: Double.POSITIVE_INFINITY) ?: 0.0

    // Вход и выход

    /** Ждём первое состояние комнаты, но не вечно: фильм важнее */
    suspend fun join() {
        connect()
        beat = scope.launch { while (true) { pulse(); delay(TICK) } }
        runCatching { net.registerDefaultNetworkCallback(watch) }
        withTimeoutOrNull(5000) { first.await() }
    }
    fun leave() {
        if (closed) return
        closed = true
        run++
        first.complete(Unit)
        retry?.cancel(); beat?.cancel()
        runCatching { net.unregisterNetworkCallback(watch) }
        hangUp()
        linked = false
        room = null
        stuck = emptyList(); hand = null
    }
    /** Знаем и комнату, и который час на сервере — можно вставать на место */
    private fun arrived() { if (room != null && clock.known) first.complete(Unit) }

    // Связь

    private fun connect() {
        retry?.cancel()
        hangUp()
        val own = ++run
        heard = local
        told = null; doubtSince = null
        line = scope.launch {
            var opened = false
            try {
                api.socket("/api/rooms/$id/live") { s -> scope.launch { if (own == run) socket = s else s.close() } }.collect { text ->
                    if (own != run) return@collect
                    heard = local
                    if (!opened) { opened = true; greet(own) }
                    val m = try { Wire.json.decodeFromString<RoomHear>(text) } catch (_: IllegalArgumentException) { return@collect }
                    hear(m)
                }
            } catch (_: ApiError) {}
            if (own == run) lost()
        }
    }
    /** Часы сверяем сразу несколькими короткими вопросами */
    private fun greet(own: Int) = scope.launch { repeat(5) { if (own != run) return@launch; ping(); delay(150) } }
    private fun hear(m: RoomHear) {
        when (m) {
            is RoomHear.Pong -> { clock.pong(m.t, m.now.ms, local); arrived() }
            is RoomHear.Room -> { tries = 0; linked = true; take(m.room) }
            is RoomHear.Chat -> listen(m.messages)
            is RoomHear.React -> fly(m.by, m.emoji)
            is RoomHear.Sticker -> stick(m.thrown)
            is RoomHear.Hush -> { if (draft.isEmpty()) draft = m.text; player.tell(L("Слишком часто, подождите пару секунд")) }
            RoomHear.Unknown -> {}
        }
    }
    private fun hangUp() {
        socket?.close(); socket = null
        line?.cancel(); line = null
    }
    private fun lost() {
        if (closed) return
        run++
        socket?.close(); socket = null
        linked = false
        val wait = Reconnect.delayMs(tries++).toLong()
        retry?.cancel()
        retry = scope.launch { delay(wait); check() }
    }
    /** Комнату могли закрыть: спрашиваем, прежде чем стучаться снова */
    private suspend fun check() {
        try {
            val r: Room = api.get("/api/rooms/$id")
            if (closed || linked) return
            take(r)
            // Своя же работа: `connect` отменил бы её на полпути
            retry = null
            connect()
        } catch (e: ApiError) { if (e.isNotFound) { if (!closed) player.roomClosed() } else lost() }
    }
    private fun online() {
        if (closed || linked || tries == 0) return
        tries = 0
        retry?.cancel()
        retry = scope.launch { check() }
    }
    private fun say(m: RoomSay) { socket?.send(m.text) }
    private fun ping() { pinged = local; say(RoomSay.Ping(local)) }

    private fun take(r: Room) {
        val was = room
        if (was != null) r.joined(was).let { if (it.isNotEmpty()) player.tell(L("Теперь с\u00A0вами: %@", it.joinToString(", "))) }
        // С новой серией сервер ждёт всех заново: прежнее «на месте» больше не считается
        if (was != null && was.episode?.id != r.episode?.id) told = false
        room = r
        pace(r, was)
        arrived()
        val e = r.episode
        if (was != null && e != null && was.episode?.id != e.id) player.follow(e)
        tick()
    }

    // Разговор

    var chat by mutableStateOf<List<RoomLine>>(emptyList())
        private set
    /** Недописанное переживает закрытие панели */
    var draft by mutableStateOf("")
    /** На сколько убежали от комнаты вперёд, мс — для журнала передачи */
    var drift: Double? = null
        private set
    private var readingNow by mutableStateOf(false)
    /** Панель с чатом открыта: непрочитанного нет, и поверх видео ничего не показываем */
    var reading: Boolean get() = readingNow
        set(on) { readingNow = on; readAll(); if (on) latest = emptyList() }
    /** Последние сообщения поверх видео и реакции, пока летят */
    var latest by mutableStateOf<List<RoomLine>>(emptyList())
        private set
    var faces by mutableStateOf<List<Face>>(emptyList())
        private set
    private var seen by mutableStateOf("")
    private var talked = false
    private var flown = 0
    data class Face(val id: Int, val emoji: String, val name: String)

    val unread: Int get() = if (reading) 0 else chat.count { it.id > seen && it.by != me }
    fun isMine(m: RoomLine) = m.by == me
    /** Заблокировали: новое сервер уже не пришлёт, а прежнее убираем сами */
    fun drop(id: String) { chat = chat.filter { it.by != id }; latest = latest.filter { it.by != id }; stuck = stuck.filter { it.by != id } }
    fun write() {
        val text = draft.trim()
        if (!linked || text.isEmpty()) return
        draft = ""
        say(RoomSay.Chat(text))
    }
    fun react(emoji: String) = say(RoomSay.React(emoji))

    private fun readAll() { chat.lastOrNull()?.let { seen = it.id } }
    private fun listen(more: List<RoomLine>) {
        val was = chat.mapTo(HashSet()) { it.id }
        chat = RoomLine.adding(more, chat)
        // Разговор до нашего прихода — не новость
        val before = !talked
        talked = true
        if (before || reading) return readAll()
        val now = chat.filter { it.id !in was && it.by != me }.takeLast(3)
        if (now.isEmpty()) return
        latest = (latest + now).takeLast(3)
        val ids = now.mapTo(HashSet()) { it.id }
        scope.launch { delay(7000); latest = latest.filter { it.id !in ids } }
    }
    private fun fly(by: String, emoji: String) {
        val f = Face(++flown, emoji, room?.people?.firstOrNull { it.id == by }?.name ?: "")
        faces = (faces + f).takeLast(12)
        scope.launch { delay(2600); faces = faces - f }
    }

    // Стикеры

    var stuck by mutableStateOf<List<StickerThrow>>(emptyList())
        private set
    private var held by mutableStateOf<Sticker?>(null)
    /** Что держим в руке: на кадре виден предпросмотр, касание приклеит его туда */
    var hand: Sticker? get() = held
        set(s) { if (s?.id != held?.id) turn = null; held = s; sent = false }
    /** Видео крупнее: у каждого вида свой размер */
    private val sizes = mutableStateListOf(Sticker.startSize, Sticker.clipSize)
    private val kind get() = if (hand?.clipUrl == null) 0 else 1
    var handSize: Double get() = sizes[kind]
        set(v) { sizes[kind] = v.coerceIn(Sticker.sizes); sent = false }
    private var place by mutableStateOf(Picture.Point(0.5, 0.42))
    /** Куда прилетит, в долях картинки */
    var spot: Picture.Point get() = place
        set(v) { place = v; sent = false }
    private var angle by mutableStateOf<Double?>(null)
    /** null — человек не поворачивал: тогда мем чуть наклонится сам */
    var turn: Double? get() = angle
        set(v) { angle = v?.IEEErem(360.0); sent = false }
    /** Только что бросили: предпросмотр не закрывает прилетевшее, пока его снова не тронут */
    var sent by mutableStateOf(false)
        private set
    private var tray by mutableStateOf(false)
    /** Вместо ленты чата открыт выбор стикеров */
    var trayOpen: Boolean get() = tray
        set(on) { tray = on; if (!on) hand = null }
    private val throttle = Throttle()

    private fun stick(s: StickerThrow) {
        if (!player.stickers.on) return
        // Гифку сначала загружаем: пустое место никого не насмешит. Опоздала на весь срок — уже не к месту
        val since = local
        val film = s.sticker.clipUrl?.let { api.resolve(it) }?.toString()
        if (film != null) {
            scope.launch {
                val long = StickerStore.length(film)
                if (local - since >= Sticker.stick.inWholeMilliseconds) return@launch
                // Видео не открылось — останется немая картинка
                show(if (long == null) s.copy(sticker = s.sticker.copy(clipUrl = null)) else s.copy(life = minOf(Sticker.clipLong, long) + 300))
            }
            return
        }
        if (!s.sticker.foreign) return show(s)
        scope.launch { if (StickerStore.fetch(player.app, s.sticker) && local - since < Sticker.stick.inWholeMilliseconds) show(s) }
    }
    private fun show(s: StickerThrow) {
        stuck = (stuck + s).takeLast(10)
        if (player.stickerSound.on) scope.launch { StickerStore.play(player.app, s.sticker.soundUrl, player.volume) }
        scope.launch { delay(s.life); stuck = stuck.filter { it.id != s.id } }
    }
    fun hurl() {
        val s = hand ?: return
        if (!linked) return
        if (!throttle.allows(local)) return player.tell(L("Слишком часто, подождите пару секунд"))
        sent = true
        val at = RoomSay.Spot(spot.x, spot.y, handSize, turn?.let { Math.rint(it) })
        if (s.gif == null) return say(RoomSay.Sticker(s.id, at))
        say(RoomSay.Gif(s, at))
        scope.launch { GifSearch.shared(s, api) }
    }

    // Общее место

    /** Своё действие видно сразу, сервер его подтвердит */
    fun play() = command(RoomState.playing, position, RoomSay::Play)
    fun pause() = command(RoomState.paused, player.exactMs, RoomSay::Pause)
    fun seek(ms: Double) { place(ms); command(null, ms, RoomSay::Seek) }
    fun episode(id: String) { if (room?.episode?.id != id) say(RoomSay.Episode(id)) }

    /** Своя скорость, которую сервер ещё не подтвердил */
    private var askedRate: Pair<Double, Double>? = null
    fun changeRate(rate: Double) {
        val r = room ?: return
        askedRate = rate to local + 3000
        // Дальше место считается с новой скоростью, поэтому сначала закрепляем нынешнее
        room = r.copy(positionMs = position, at = ServerTime(clock.now(local)), rate = rate)
        player.pace(rate.toFloat())
        say(RoomSay.Rate(rate))
    }
    /** Скорость комнаты. Создатель приносит свою */
    private fun pace(r: Room, was: Room?) {
        if (leading) return
        askedRate?.let { (rate, until) -> if (rate == r.speed || local > until) askedRate = null }
        if (askedRate != null || player.rate == r.speed.toFloat()) return
        player.pace(r.speed.toFloat())
        if (was != null) r.people.firstOrNull { it.id == r.rateBy }?.let { player.tell(L("%@: скорость %@", it.name, Format.speed(player.rate))) }
    }

    /** Своя озвучка, которую сервер ещё не подтвердил: его прежний ответ её не отменяет */
    private var asked: Pair<String, Double>? = null
    /** Уже включённая здесь озвучка комнаты */
    private var tuned: Pair<Room.Sound, String>? = null
    fun voice(id: String) { asked = id to local + 3000; say(RoomSay.Audio(id)) }
    /** Озвучка общая: включаем такую же у себя. Нет похожей — остаётся своя */
    private fun tune(r: Room) {
        val want = r.audio ?: return
        val s = player.session ?: return
        asked?.let { (id, until) -> if (id == want.id || local > until) asked = null }
        if (asked != null || tuned == want to s.id) return
        val again = tuned?.first == want
        tuned = want to s.id
        val a = want.same(s.version.audio)?.takeIf { it.id != player.audioId } ?: return
        player.choose(a, quiet = true)
        if (!again) player.tell(L("%@: озвучка «%@»", want.by, a.studio ?: Format.tongue(a.lang, a.langName)))
    }

    private fun command(state: RoomState?, ms: Double, message: (Double) -> RoomSay) {
        val r = room ?: return
        room = r.copy(state = state ?: r.state, positionMs = ms, at = ServerTime(clock.now(local)))
        say(message(ms))
        tick()
    }
    private fun place(ms: Double) { player.place(ms.roundToInt(), quiet = true); keeper.moved(local) }

    private val settled: Boolean get() = room != null && player.phase == PlayerModel.Phase.Ready && player.session != null && player.session?.episode?.id == room?.episode?.id

    private fun pulse() {
        tick()
        tellReady()
        if (line == null || retry?.isActive == true) return
        if (local - heard > DEAD) { hangUp(); lost() } else if (local - pinged >= PING) ping()
    }

    private fun tick() {
        val r = room ?: return
        val p = player
        if (!settled) {
            jumps.reset()
            // Серию сменили, пока открывалась прежняя
            if (p.phase == PlayerModel.Phase.Ready) r.episode?.let(p::follow)
            return
        }
        val now = local
        if (leading) {
            // Комната только что создана: приводим её к своему месту
            if (!linked) return
            leading = false
            val mine = if (p.seeking) p.positionMs.toDouble() else p.exactMs
            command(null, mine, RoomSay::Seek)
            command(RoomState.playing, mine, RoomSay::Play)
            p.audioId?.let(::voice)
            if (p.rate != r.speed.toFloat()) changeRate(p.rate.toDouble())
            return
        }
        tune(r)
        if (p.seeking) return jumps.reset()
        val mine = p.exactMs
        if (outside(r, mine, now)) return

        // Дальше просим сами: прежние просьбы человека комната уже знает
        if (r.state == RoomState.playing && !p.halted) p.agree()

        val want = position
        // Последние полсекунды плеер не перематывает: там серия уже кончилась
        val last = if (p.durationMs > 0) (p.durationMs - 500).toDouble() else Double.POSITIVE_INFINITY
        if (r.state == RoomState.paused) {
            p.halt()
            if (abs(mine - minOf(want, last)) > 120) place(minOf(want, last))
            return
        }
        if (p.atEnd || want >= last) return
        if (p.halted) return p.run()
        if (!p.running || !clock.known) return
        drift = mine - want
        val step = keeper.next((mine - want) / r.speed, now)
        step.seek?.let { p.place((want + it * r.speed).roundToInt(), quiet = true) }
        p.chase(step.rate.toFloat())
    }

    /** Паузу, пуск и перемотку сделали мимо нас: звонок забрал звук, выдернули наушники */
    private fun outside(r: Room, mine: Double, now: Double): Boolean {
        val p = player
        // Своё действие плеер выполняет не мгновенно
        if (now - p.askedAt <= 700) { jumps.reset(); return false }
        if (jumps.jumped(mine, now, p.running, r.speed)) {
            keeper.moved(now)
            command(null, mine, RoomSay::Seek)
            return true
        }
        if (p.asked && p.halted && !p.atEnd && r.state == RoomState.playing) { p.agree(); pause(); return true }
        if (!p.asked && !p.halted && r.state == RoomState.paused) { p.agree(); play(); return true }
        return false
    }

    // Готовность

    private fun tellReady() {
        if (!linked) return
        val ready = settled && player.canRun
        if (ready == told) { doubtSince = null; return }
        if (!ready && told == true) {
            val since = doubtSince ?: local
            doubtSince = since
            if (local - since < NOT_READY) return
        }
        doubtSince = null
        told = ready
        say(RoomSay.Ready(ready))
    }
}
