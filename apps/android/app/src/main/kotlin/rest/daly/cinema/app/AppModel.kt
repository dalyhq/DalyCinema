package rest.daly.cinema.app

import android.app.Application
import android.content.SharedPreferences
import android.icu.text.PluralRules
import android.icu.text.RelativeDateTimeFormatter
import android.icu.util.ULocale
import android.os.Build
import android.provider.Settings
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.core.content.edit
import androidx.core.os.LocaleListCompat
import java.net.URI
import java.time.temporal.ChronoUnit
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import rest.daly.cinema.BuildConfig
import rest.daly.cinema.core.*
import rest.daly.cinema.player.PlayerModel
import rest.daly.cinema.player.capsNow
import rest.daly.cinema.ui.GlanceAsk
import rest.daly.cinema.ui.GlanceItem

val LocalApp = staticCompositionLocalOf<AppModel> { error("нет AppModel") }

/** Состояние приложения: сервер, вход, человек, что сейчас играет. Одно на процесс */
class AppModel(val context: Application, private val crashes: Crashes) {
    sealed interface Phase {
        data object Launching : Phase
        data class Server(val error: String?) : Phase
        data class Login(val methods: AuthMethods, val error: String?) : Phase
        data class Waiting(val me: Me) : Phase
        data class Offline(val why: String) : Phase
        data class Ready(val me: Me) : Phase
    }
    /** Работа, которую не прерывает уход с экрана */
    val scope: CoroutineScope = MainScope()
    val prefs: SharedPreferences = context.getSharedPreferences("app", 0)
    private val vault = Vault(context)

    var phase by mutableStateOf<Phase>(Phase.Launching)
        private set
    var api by mutableStateOf<Api?>(null)
        private set
    var player by mutableStateOf<PlayerModel?>(null)
        private set
    /** Плеер свёрнут в «картинку в картинке» или закрыт: экран плеера не показан */
    var playerVisible by mutableStateOf(false)
    /** Шлем: кадр сейчас в кинозале, и окно его не держит */
    var hall by mutableStateOf(false)
    /** Растёт, когда просмотр или отметки изменили главную и страницы тайтлов */
    var revision by mutableIntStateOf(0)
        private set
    var toast by mutableStateOf<Toast?>(null)
        private set
    val front = Front(context)
    val inbox = Inbox()
    val shelves = OwnShelves()
    val downloads = Downloads(this)
    val push = DevicePush(this)
    val updates = AppUpdate(this)
    /** Перемены с других устройств: пока приложение на экране и человек вошёл */
    private var link: Pair<Api, ChangeLink>? = null
    private var listening: Job? = null
    private var own: OwnSettings? = null
    private val turn = Mutex()
    /** Куда ведёт нажатое уведомление; забирает главная */
    var jump by mutableStateOf<Route?>(null)
    /** Чужой сайт, открытый ради входа плагина, возвращает сюда одноразовый `state`: dalycinema://plugins?oauth=<state> */
    var site: CompletableDeferred<String?>? = null
    /** «В подборку»: открыто для этого тайтла */
    var collecting by mutableStateOf<TitleCard?>(null)
    /** «Напомнить, что было» */
    var recalling by mutableStateOf<RecallAsk?>(null)
    /** «Итоги года»: открыты за этот год */
    var recapping by mutableStateOf<RecapAsk?>(null)
    /** Посмотрели или закрыли: приглашение уходит с главной сразу, не дожидаясь сервера */
    val recapped = mutableStateListOf<Int>()
    /** Только что досмотренный тайтл: его страница один раз спросит, понравилось ли */
    var finished by mutableStateOf<String?>(null)
    /** «Посоветовать другу» */
    var advising by mutableStateOf<TitleCard?>(null)
    /** Быстрый просмотр карточки: долгое нажатие */
    var glancing by mutableStateOf<GlanceAsk?>(null)
    /** Что искать, когда откроется «Поиск» */
    var query by mutableStateOf("")
    /** «Без спойлеров»: серии, которые человек открыл сам. До перезапуска */
    val revealed = mutableStateListOf<String>()

    data class Toast(val text: String, val id: UUID = UUID.randomUUID())

    val me: Me? get() = (phase as? Phase.Ready)?.me
    /** Без сети — те, что были в последний раз */
    val settings: UserSettings? get() = me?.settings ?: downloads.owner?.settings
    val serverHost: String get() = api?.base?.let { if (it.port == okhttp3.HttpUrl.defaultPort(it.scheme)) it.host else "${it.host}:${it.port}" } ?: ""

    fun go(work: suspend CoroutineScope.() -> Unit): Job = scope.launch(block = work)

    suspend fun seenRecap(year: Int) {
        if (year !in recapped) recapped += year
        // Не дошло — сервер позовёт ещё раз, говорить об этом незачем
        try { api?.call("PUT", "/api/recap/$year/seen") } catch (e: ApiError.Unauthorized) { handle(e) } catch (_: ApiError) {}
    }

    // Язык

    /** Язык приложения. Сменился — всё на экране строится заново */
    var lang by mutableStateOf("ru")
        private set
    private val words = object : Lang.Source {
        override val all by lazy { (context.assets.list("words").orEmpty().map { it.removeSuffix(".json") } + "ru").distinct().sorted() }
        override fun read(code: String) = context.assets.open("words/$code.json").bufferedReader().use { it.readText() }
    }
    val langs: List<String> get() = words.all
    /** Выбор в настройках приложения; null — само */
    val chosenLang: String? get() = prefs.getString("language", null)
    fun speak(code: String?) { prefs.edit { putString("language", code) }; settle() }
    private fun settle(server: String? = null) {
        if (server != null) prefs.edit { putString("serverLanguage", server) }
        val knows = LocaleListCompat.getAdjustedDefault().let { l -> List(l.size()) { l[it]!!.toLanguageTag() } }
        val code = Lang.pick(words.all, chosenLang, prefs.getString("serverLanguage", null), knows)
        if (code == Lang.code && code == lang) return
        Lang.use(code, words)
        lang = code
        revision++
    }
    init {
        val rules = HashMap<String, PluralRules>()
        Plural.rule = { code, n -> rules.getOrPut(code) { PluralRules.forLocale(ULocale.forLanguageTag(code)) }.select(n.toDouble()) }
        Format.relative = { n, unit ->
            val u = when (unit) { ChronoUnit.MINUTES -> RelativeDateTimeFormatter.RelativeUnit.MINUTES; ChronoUnit.HOURS -> RelativeDateTimeFormatter.RelativeUnit.HOURS; else -> RelativeDateTimeFormatter.RelativeUnit.DAYS }
            val f = RelativeDateTimeFormatter.getInstance(ULocale.forLanguageTag(Lang.code))
            // «Вчера» вместо «1 день назад»
            if (n == 1 && unit == ChronoUnit.DAYS) f.format(RelativeDateTimeFormatter.Direction.LAST, RelativeDateTimeFormatter.AbsoluteUnit.DAY) else f.format(n.toDouble(), RelativeDateTimeFormatter.Direction.LAST, u)
        }
        settle()
    }

    // Подключение

    /** `debug` — сервер и токен для проверок: `adb shell am start … -e server http://10.0.2.2:4650 -e token mock` */
    suspend fun launch(debug: Pair<String, String?>? = null) {
        if (debug != null && BuildConfig.DEBUG) {
            val now = Api(debug.first.toHttpUrlOrNull() ?: return, debug.second)
            api = now
            // Как после настоящего входа: следующий запуск — уже без подсказок, и работа без экрана тоже
            prefs.edit { putString("server", now.base.toString()) }
            vault.write(debug.second, now.base.toString())
            return if (debug.second == null) showLogin() else loadMe()
        }
        // «Повторить» зовёт сюда же
        if (!(phase is Phase.Launching && api == null || phase is Phase.Offline)) return
        val base = prefs.getString("server", null)?.toHttpUrlOrNull()
        if (base == null) { phase = Phase.Server(null); return }
        api = Api(base, vault.read(base.toString()))
        if (api?.token == null) showLogin() else loadMe()
    }

    /** Сервер и вход, записанные на устройстве: для работы, которую система запускает без экрана */
    fun stored(): Api? = prefs.getString("server", null)?.toHttpUrlOrNull()?.let { url -> vault.read(url.toString())?.let { Api(url, it) } }

    suspend fun connect(input: String) { reach(input)?.let { phase = Phase.Login(it, null) } }
    private suspend fun reach(input: String): AuthMethods? {
        val list = Api.candidates(input)
        if (list.isEmpty()) { phase = Phase.Server(L("Похоже, в адресе опечатка")); return null }
        var last: String? = null
        for (url in list) try {
            val client = Api(url)
            val methods: AuthMethods = client.first("/api/auth/methods")
            api = client
            settle(methods.language)
            prefs.edit { putString("server", url.toString()) }
            return methods
        } catch (_: ApiError.BadResponse) { last = L("По этому адресу отвечает не DalyCinema") } catch (e: ApiError) { last = last ?: e.words }
        phase = Phase.Server(last)
        return null
    }

    @Serializable private class Entered(val token: String)
    /** Демо с экрана подключения: сервер вшит в сборку, и сразу гость на нём */
    suspend fun tryDemo() {
        val methods = reach(BuildConfig.DEMO_SERVER) ?: return
        if (methods.demo != true) { phase = Phase.Login(methods, null); return }
        try { enter("demo") } catch (e: ApiError) { phase = Phase.Login(methods, e.words) }
    }
    /** Вход без сайта: гостем (`demo`) или по имени и паролю (`local`) */
    suspend fun enter(way: String, who: JsonObject = body()) {
        val api = api ?: return
        signedIn(api.send<Entered>("POST", "/api/auth/$way", JsonObject(body("name" to deviceName, "platform" to platform) + who)).token)
    }
    /** Вход по QR-коду с сайта: и адрес, и ключ уже в нём. Возвращает, что пошло не так */
    suspend fun enter(pass: DevicePass): String? {
        val client = Api(Api.candidates(pass.server).firstOrNull() ?: return L("Похоже, в адресе опечатка"))
        return try {
            val methods: AuthMethods = client.first("/api/auth/methods")
            val token = client.send<Entered>("POST", "/api/auth/device/accept", body("key" to pass.key, "name" to deviceName, "platform" to platform)).token
            settle(methods.language)
            api = client
            prefs.edit { putString("server", client.base.toString()) }
            signedIn(token)
            null
        } catch (_: ApiError.BadResponse) { L("По этому адресу отвечает не DalyCinema") } catch (e: ApiError) { if (e.isNotFound) L("Код уже использован или устарел. Посмотрите на\u00A0новый.") else e.words }
    }
    val platform: String get() = if (rest.daly.cinema.ui.Metrics.quest) "quest" else if (rest.daly.cinema.ui.Metrics.tv) "androidtv" else "android"
    /** «Pixel 9» — как человек назвал устройство сам, иначе модель */
    val deviceName: String get() = Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() } ?: "${Build.MANUFACTURER.replaceFirstChar(Char::uppercase)} ${Build.MODEL}"

    suspend fun showLogin(error: String? = null) {
        val api = api
        if (api == null) { phase = Phase.Server(null); return }
        phase = try { Phase.Login(Api(api.base).first("/api/auth/methods"), error) } catch (e: ApiError) { Phase.Offline(e.words) }
    }
    suspend fun signedIn(token: String) {
        val now = api ?: return
        vault.write(token, now.base.toString())
        api = now.with(token = token)
        loadMe()
    }
    suspend fun loadMe() {
        val now = api ?: return
        downloads.prepare()
        // Сеть есть, а сервер молчит: скачанное не ждёт, пока истечёт весь срок
        val hurry = scope.launch { delay(4000); if (phase is Phase.Launching && downloads.owner != null) phase = Phase.Offline(L("Сервер не отвечает")) }
        try {
            val me: Me = now.first("/api/me")
            api = now.with(features = me.features)
            settle(me.language)
            // Выбранное без сети ложится поверх и уйдёт, как только откроется связь
            val kept = own?.takeIf { (this.me ?: downloads.owner)?.id == me.id }?.also { it.hear(me.settings) } ?: OwnSettings(me.settings)
            own = kept
            val fresh = me.copy(settings = kept.now)
            phase = if (me.watches) Phase.Ready(fresh) else Phase.Waiting(fresh)
            downloads.connected(fresh)
            listen(front.on)
            scope.launch { crashes.send(this@AppModel) }
        } catch (_: ApiError.Unauthorized) { forgetToken(); showLogin() } catch (e: ApiError) { phase = Phase.Offline(e.words) } finally { hurry.cancel() }
    }

    suspend fun signOut() {
        closePlayer()
        try { api?.call("POST", "/api/auth/logout") } catch (_: ApiError) {}
        leave()
    }
    /** На устройстве не остаётся ни входа, ни скачанного */
    private suspend fun leave(note: String? = null) { downloads.wipe(); forgetToken(); showLogin(note) }
    suspend fun deleteAccount() {
        closePlayer()
        try { api?.call("DELETE", "/api/me") } catch (e: ApiError) { return handle(e) }
        leave(L("Аккаунт удалён вместе со\u00A0всеми данными"))
    }
    suspend fun changeServer() {
        closePlayer()
        downloads.wipe()
        forgetToken()
        prefs.edit { remove("server") }
        api = null
        phase = Phase.Server(null)
    }
    private fun forgetToken() {
        listen(false); link = null; own = null
        push.forget()
        updates.forget()
        downloads.halt()
        api?.let { vault.write(null, it.base.toString()); api = Api(it.base) }
        turns.clear(); adopted.clear(); listed.clear(); waits.clear(); rates.clear()
        rooms = emptyList()
        recapping = null; recapped.clear()
        inbox.clear(); shelves.clear()
    }

    /** Ссылка `dalycinema://…` из другого приложения: место в нашем или приглашение */
    suspend fun open(link: String) {
        if (link.startsWith("dalycinema://plugins")) { site?.complete(android.net.Uri.parse(link).getQueryParameter("oauth")); return }
        // Приложение могло запуститься от этого нажатия
        repeat(50) { if (me == null && phase is Phase.Launching) delay(100) }
        val place = AppLink.parse(link)
        if (me == null) return say(if (place != null) L("Войдите, а\u00A0потом откройте ссылку ещё раз") else L("Войдите, а\u00A0потом откройте приглашение ещё раз"))
        val elsewhere = AppLink.elsewhere(link, api?.base)
        when (place) {
            is AppLink.Play -> return run { if (has(place.id, elsewhere)) play(PlaybackRequest(titleId = place.id, episodeId = place.episode), at = place.at) }
            is AppLink.Title -> return run { if (has(place.id, elsewhere)) { closePlayer(); jump = Route.Title(place.id) } }
            null -> {}
        }
        when (val i = Invite.parse(link, api?.base)) {
            is Invite.Found.Room -> join(i.id, elsewhere)
            Invite.Found.OtherServer -> say(L("Это приглашение на\u00A0другой сервер"))
            null -> {}
        }
    }

    /** Адрес в ссылке не наш: свой сервер под другим именем тайтл знает, чужой — нет */
    private suspend fun has(title: String, elsewhere: Boolean): Boolean {
        if (!elsewhere) return true
        try { api?.call("GET", "/api/titles/$title"); return true } catch (e: ApiError) { if (e.isNotFound) say(L("Эта ссылка на\u00A0другой сервер")) else handle(e) }
        return false
    }

    /** 401 посреди работы: вход отозвали на сайте */
    fun handle(e: Throwable) {
        if (e is CancellationException) return
        if (e is ApiError.Unauthorized) shut() else say(e.words)
    }
    private fun shut(why: String = L("Вход на этом устройстве отозван")) { forgetToken(); go { closePlayer(); showLogin(why) } }
    fun say(text: String) {
        val t = Toast(text)
        toast = t
        go { delay(3500); if (toast == t) toast = null }
    }
    /** Данные поменялись: открытые страницы обновятся */
    fun touch() { revision++ }

    // Настройки и действия с тайтлами

    /** Выбор виден сразу и действует на всех устройствах. Шлём только тронутые поля; без связи они ждут её, а отказ сервера возвращает прежнее */
    fun updateSettings(b: JsonObject) {
        // Скачанное смотрят и не дождавшись сервера
        val o = own ?: settings?.let(::OwnSettings)?.also { own = it } ?: return
        o.change(b)
        show(o)
        go { push(o) }
    }
    /** По одной: ответ на раннюю перемену не должен прийти после поздней */
    private suspend fun push(o: OwnSettings) {
        var missed = false
        turn.withLock {
            while (o === own) {
                val api = api ?: return
                val b = o.next() ?: break
                val answer: UserSettings? = try { api.send("PATCH", "/api/me/settings", b) } catch (e: ApiError) {
                    if (e.isUnreached) return o.lost()
                    if (o === own) handle(e)
                    null
                }
                missed = o.done(answer)
                show(o)
            }
        }
        if (missed && o === own) reread()
    }
    private fun show(o: OwnSettings) {
        if (o !== own) return
        val me = me
        val next = (me ?: downloads.owner)?.takeIf { it.settings != o.now }?.copy(settings = o.now) ?: return
        if (me != null) phase = Phase.Ready(next)
        downloads.keep(next)
    }

    init { front.listen(::listen) }
    private fun listen(on: Boolean) {
        listening?.cancel()
        val api = api?.takeIf { on && me != null } ?: return
        val l = link?.takeIf { it.first === api }?.second ?: ChangeLink(api).also { link = api to it }
        listening = go { l.news().collect(::hear) }
    }
    /** Сеть вернулась */
    fun online() { link?.second?.wake(); own?.let { go { push(it) } } }
    private suspend fun hear(c: Change) {
        when (c) {
            is Change.Settings -> own?.let { it.hear(c.settings); show(it) }
            is Change.Title -> turns[c.id] = (turns[c.id] ?: 0) + 1
            is Change.Access -> shut(c.message.takeIf { it.isNotBlank() && c.code != "session_closed" } ?: L("Вход на этом устройстве отозван"))
            // Сначала наше, иначе перечитанное его затрёт. Уход с экрана отправку не обрывает
            Change.Back -> { own?.let { go { push(it) }.join() }; reread() }
            Change.Unknown -> {}
        }
    }
    /** Пока связи не было, могли поменять и настройки, и права */
    private suspend fun reread() {
        val now = api ?: return
        val next: Me = try { now.get("/api/me") } catch (e: ApiError) { if (e is ApiError.Unauthorized) handle(e); return }
        val o = own?.takeIf { me != null && api === now } ?: return
        o.hear(next.settings)
        val fresh = next.copy(settings = o.now)
        if (fresh == me) return
        phase = if (fresh.watches) Phase.Ready(fresh) else Phase.Waiting(fresh)
        downloads.keep(fresh)
    }
    /** Сколько раз у тайтла меняли озвучку или другой выбор: открытая страница обновится */
    val turns = mutableStateMapOf<String, Int>()
    /** Возвращает новое состояние; при ошибке — прежнее */
    suspend fun setInList(id: String, on: Boolean): Boolean = try {
        api?.call(if (on) "PUT" else "DELETE", "/api/titles/$id/list")
        listed[id] = on
        say(if (on) L("Добавлено в «Мой список»") else L("Убрано из «Моего списка»"))
        revision++
        on
    } catch (e: ApiError) { handle(e); !on }
    suspend fun rate(id: String, value: Int): Boolean = try { api?.call("PUT", "/api/titles/$id/rating", body("value" to value)); rates[id] = value; true } catch (e: ApiError) { handle(e); false }
    /** Поставленные отсюда: карточки на полках о них ещё не знают */
    private val rates = mutableStateMapOf<String, Int>()
    fun liked(id: String?, known: Int?): Boolean = (id?.let { rates[it] } ?: known) == 1
    suspend fun toggleLike(item: GlanceItem, now: Boolean) {
        try {
            if (rate(item.wide?.let { adopt(it) } ?: item.card.id, if (now) 0 else 1)) say(if (now) L("Больше не в понравившихся") else L("Запомнили: вам нравится"))
        } catch (e: ApiError) { handle(e) }
    }
    suspend fun score(id: String, n: Int?): Boolean = try {
        api?.call("PUT", "/api/titles/$id/score", body("score" to n))
        val liked = Score.liked(n)
        if (liked != 0) say(if (liked > 0) L("Будем советовать больше похожего") else L("Будем советовать такое реже"))
        true
    } catch (e: ApiError) { handle(e); false }
    suspend fun setWatched(id: String, on: Boolean, season: Int? = null, episodeId: String? = null) {
        val b = listOfNotNull("watched" to on, season?.let { "season" to it }, episodeId?.let { "episodeId" to it })
        try { api?.call("PUT", "/api/titles/$id/watched", body(*b.toTypedArray())); revision++ } catch (e: ApiError) { handle(e) }
    }
    suspend fun hideFromContinue(id: String) { try { api?.call("DELETE", "/api/continue/$id"); revision++ } catch (e: ApiError) { handle(e) } }

    // Всё кино

    /** Заведённые отсюда: ответ витрины о них ещё не знает */
    private val adopted = mutableStateMapOf<String, String>()
    private val adopting = HashMap<String, Deferred<String>>()
    /** В «Моём списке»; о тайтлах витрины сервер этого не говорит */
    private val listed = mutableStateMapOf<String, Boolean>()
    /** О каких фильмах просили сказать только что */
    val waits = mutableStateMapOf<String, Boolean>()

    enum class Answer { more, less, hide }
    /** Ответ на совет: полки пересчитываются сразу */
    suspend fun answer(d: DiscoverItem, value: Answer) {
        val id = titleId(d)
        try {
            api?.call("PUT", "/api/feedback", if (id != null) body("value" to value.name, "titleId" to id) else body("value" to value.name, "external" to mapOf("source" to d.provider, "id" to d.id, "kind" to d.kind.name)))
            say(when (value) { Answer.more -> L("Будем советовать больше похожего"); Answer.less -> L("Будем советовать такое реже"); Answer.hide -> L("Больше не покажем") })
            revision++
        } catch (e: ApiError) { if (e.isNotFound) say(L("Сервер старше приложения и этого ещё не умеет")) else handle(e) }
    }
    fun titleId(d: DiscoverItem): String? = d.titleId ?: adopted[d.key]
    fun inList(d: DiscoverItem): Boolean = titleId(d)?.let { listed[it] } ?: false
    fun inList(c: TitleCard): Boolean = listed[c.id] ?: c.inList

    /** Заводит тайтл с описанием и сезонами. Идёт несколько секунд и не прерывается, если со страницы ушли */
    suspend fun adopt(d: DiscoverItem): String {
        titleId(d)?.let { return it }
        val api = api ?: throw CancellationException()
        val work = adopting.getOrPut(d.key) {
            // Ошибку получит тот, кто ждёт: общая работа приложения от неё не останавливается
            CoroutineScope(scope.coroutineContext + kotlinx.coroutines.SupervisorJob()).async {
                try {
                    api.send<DiscoveredTitle>("POST", "/api/discover", body("provider" to d.provider, "id" to d.id, "kind" to d.kind.name, "anime" to d.anime), timeout = Api.PATIENT).id.also { adopted[d.key] = it }
                } finally { adopting.remove(d.key) }
            }
        }
        return work.await()
    }
    suspend fun toggleList(d: DiscoverItem) { try { setInList(adopt(d), !inList(d)) } catch (e: ApiError) { handle(e) } }

    // Плеер

    /** at — с этого места, а не с того, что помнит сервер */
    fun play(request: PlaybackRequest, room: Pair<String, Boolean>? = null, at: Int? = null) {
        val api = api ?: return
        val old = player
        val p = PlayerModel(this, api, request)
        player = p
        Steps.screen("player")
        playerVisible = true
        go { old?.close(); p.start(room, at) }
    }
    fun play(t: PlayTarget) = play(PlaybackRequest(titleId = t.titleId, episodeId = t.episodeId))
    suspend fun closePlayer() {
        val p = player ?: return
        playerVisible = false
        player = null
        if (p.over) finished = p.session?.title?.id
        p.close()
        downloads.closed()
        revision++
    }

    /** Адрес из уведомления — страница сайта: тайтлы, заявки и друзья есть и здесь. null — открыто без экрана или только на сайте */
    fun route(href: String, kind: NoticeKind): Route? {
        fun tail(prefix: String) = href.removePrefix(prefix).takeWhile { it != '?' && it != '/' }
        return when {
            href.startsWith("/requests") && me?.usesRequests == true -> Route.Requests
            href.startsWith("/title/") -> Route.Title(tail("/title/"))
            href.startsWith("/friends") -> Route.Friends
            href == "/settings/plugins" -> Route.Plugins
            href.startsWith("/plugin/") -> Route.Plugin(tail("/plugin/"), "", "")
            else -> {
                if (kind == NoticeKind.invite) runCatching { URI(href).query }.getOrNull()?.split('&')?.firstOrNull { it.startsWith("room=") }?.let { go { join(it.removePrefix("room=")) } }
                null
            }
        }
    }

    // Смотреть вместе

    /** Открытые сейчас комнаты: их видит каждый, кому доступен тайтл */
    var rooms by mutableStateOf<List<Room>>(emptyList())
        private set
    // Без комнат тоже можно: о сбое молчим
    suspend fun refreshRooms() { if (me != null) try { api?.get<List<Room>>("/api/rooms")?.let { rooms = it } } catch (_: ApiError) {} }

    /** Открывает комнату и входит в неё: место в ней наше */
    suspend fun openRoom(titleId: String, episode: String?) {
        try { api?.send<Room>("POST", "/api/rooms", if (episode != null) body("titleId" to titleId, "episodeId" to episode) else body("titleId" to titleId))?.let { enter(it, true) } } catch (e: ApiError) { handle(e) }
    }
    suspend fun join(id: String, elsewhere: Boolean = false) {
        // Уже там
        if (player?.together?.id == id) { playerVisible = true; return }
        try { api?.get<Room>("/api/rooms/$id")?.let { enter(it, false) } } catch (e: ApiError) { if (e.isNotFound) say(if (elsewhere) L("Это приглашение на\u00A0другой сервер") else L("Комната закрыта")) else handle(e) }
    }
    private fun enter(r: Room, mine: Boolean) = play(PlaybackRequest(titleId = r.title.id, episodeId = r.episode?.id), r.id to mine)
}
