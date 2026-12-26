package rest.daly.cinema.app

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.edit
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.request.allowHardware
import coil3.toBitmap
import java.time.Instant
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import rest.daly.cinema.App
import rest.daly.cinema.MainActivity
import rest.daly.cinema.R
import rest.daly.cinema.core.*
import rest.daly.cinema.ui.Metrics

/**
 * Уведомления, когда приложение закрыто. Сервер у каждого свой, и общего почтальона (Firebase) у них нет:
 * приложение само раз в четверть часа спрашивает колокольчик и показывает новое.
 */
class DevicePush(private val app: AppModel) {
    /** Человек включил; система при этом могла и запретить */
    private var wanted by mutableStateOf(app.prefs.getBoolean("push", false))
    var allowed by mutableStateOf(true)
        private set
    val on: Boolean get() = wanted && allowed
    /** Нажали «включить», а система не разрешает */
    var denied by mutableStateOf(false)
        private set
    /** Остальные устройства человека: им пишет сам сервер */
    var others by mutableStateOf<List<PushDevice>>(emptyList())
        private set
    private val system = NotificationManagerCompat.from(app.context)

    /** О чём бывают вести, теми же группами, что на сайте: только то, что этому человеку приходит */
    class Topic(val name: String, val kinds: List<String>)
    fun topics(me: Me): List<Topic> = listOfNotNull(
        Topic(L("Новые серии"), listOf("episode")),
        Topic(if (me.has(Features::downloads)) L("Фильм вышел в\u00A0хорошем качестве") else L("Фильм вышел"), listOf("released")),
        if (me.has(Features::requests)) Topic(L("Мои заявки"), listOf("available", "approved", "declined")) else null,
        Topic(L("Приглашения в\u00A0комнату"), listOf("invite")),
        Topic(L("Друзья и\u00A0их советы"), listOf("friend", "advice")),
        if (me.canApprove) Topic(L("Чужие заявки"), listOf("request")) else null,
        if (Role.admin in me.roles) Topic(L("Неполадки сервера"), listOf("problem")) else null,
    )

    /** При входе и запуске. Разрешения не спрашивает */
    fun start() {
        if (Metrics.tv) return
        look()
        if (wanted) book()
    }
    /** Разрешение меняют и в настройках системы */
    fun look() {
        allowed = system.areNotificationsEnabled()
        if (allowed) denied = false
    }
    fun forget() {
        wanted = false; denied = false; others = emptyList()
        app.prefs.edit { remove("push"); remove(SHOWN) }
        WorkManager.getInstance(app.context).cancelUniqueWork(WORK)
        for (n in system.activeNotifications) if (n.tag != null) system.cancel(n.tag, n.id)
        system.cancel(BUNDLE)
    }
    suspend fun load() {
        try { others = app.api?.get<PushState>("/api/me/push")?.devices.orEmpty().filter { !it.current } } catch (e: ApiError.Unauthorized) { app.handle(e) } catch (_: ApiError) { /* старый сервер такого не знает */ }
    }
    suspend fun remove(d: PushDevice) { try { app.api?.call("DELETE", "/api/me/push/${d.id}"); load() } catch (e: ApiError) { app.handle(e) } }

    /** По нажатию, когда система уже ответила о разрешении */
    fun turn(on: Boolean) {
        if (!on) return forget()
        look()
        denied = !allowed
        if (denied) return
        wanted = true
        app.prefs.edit { putBoolean("push", true); remove(SHOWN) }
        book()
        // Старое непрочитанное новостью не считаем: запоминаем, на чём начали
        app.go { poll() }
    }
    private fun book() {
        // Домашний сервер бывает виден и без интернета, и через VPN: обычная «любая» сеть строже
        val net = NetworkRequest.Builder().removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN).build()
        val rules = Constraints.Builder().setRequiredNetworkRequest(net, NetworkType.CONNECTED).build()
        WorkManager.getInstance(app.context).enqueueUniquePeriodicWork(WORK, ExistingPeriodicWorkPolicy.KEEP, PeriodicWorkRequestBuilder<NoticeWorker>(15, TimeUnit.MINUTES).setConstraints(rules).build())
    }

    /** Спрашивает сервер и показывает то, о чём ещё не говорили */
    suspend fun poll() {
        look()
        if (!on) return
        val api = app.api?.takeIf { it.token != null } ?: app.stored() ?: return
        try {
            val me: Me = api.get("/api/me")
            val all = api.get<NoticeList>("/api/notifications").items
            val unread = all.filter { !it.read }
            val before = app.prefs.getStringSet(SHOWN, null)
            tidy(unread.map { it.id }.toSet())
            // На экране о новом скажет колокольчик
            if (before != null && app.front.on) return
            val now = Instant.now()
            if (before != null) Notify.fresh(all, me, before, now).let { new ->
                for (n in new) show(api, me, n)
                if ((mine().map { it.tag } + new.map { it.id }).toSet().size > 1) bundle(topics(me).first())
            }
            // Помним только непрочитанное: список не растёт. Отложенное тихими часами показанным не считается
            val calm = before != null && me.settings.notify?.quiet?.covers(now) == true
            app.prefs.edit { putStringSet(SHOWN, unread.map { it.trace }.filter { !calm || it in before.orEmpty() }.toSet()) }
        } catch (_: ApiError.Unauthorized) { forget() } catch (_: ApiError) { /* спросим через четверть часа */ }
    }
    /** Прочитанное здесь или на сайте со шторки уходит */
    private fun tidy(unread: Set<String>) {
        val (stay, gone) = mine().partition { it.tag in unread }
        for (n in gone) system.cancel(n.tag, n.id)
        if (stay.isEmpty()) system.cancel(BUNDLE)
    }
    private fun mine() = system.activeNotifications.filter { it.id == ID && it.tag != null && it.tag != TEST }
    /** То же, но сразу: колокольчик открыли в приложении */
    fun seen(items: List<Notice>?) { if (items != null && !Metrics.tv) tidy(items.filter { !it.read }.map { it.id }.toSet()) }

    private suspend fun show(api: Api, me: Me, n: Notice) {
        val topic = topics(me).firstOrNull { n.kind.name in it.kinds } ?: Topic(L("Уведомления"), listOf("other"))
        val open = Intent(app.context, MainActivity::class.java).setAction("notice:${n.id}").putExtra("id", n.id).putExtra("kind", n.kind.name).putExtra("href", n.href)
        post(n.id, topic, n.title, n.text, open, api.image(n.image, 320)?.let { picture(it) }, n.at)
    }
    /** «Проверить»: сервер отвечает, а система показывает */
    suspend fun test() {
        try { app.api?.get<NoticeList>("/api/notifications") ?: return } catch (e: ApiError) { return app.handle(e) }
        val name = L("Уведомления")
        post(TEST, Topic(name, listOf("other")), name, L("Всё работает: новости с\u00A0сервера появятся здесь"), Intent(app.context, MainActivity::class.java).setAction(TEST), null, Instant.now())
    }
    private fun post(tag: String, topic: Topic, title: String, text: String, open: Intent, image: Bitmap?, at: Instant) {
        val n = draft(topic, title, open).setContentText(text).setStyle(NotificationCompat.BigTextStyle().bigText(text)).setLargeIcon(image).setWhen(at.toEpochMilli()).setShowWhen(true).build()
        try { system.notify(tag, ID, n) } catch (_: SecurityException) { look() }
    }
    /** Несколько вестей система складывает в стопку; без своей обложки нажатие на неё открывало бы просто приложение */
    private fun bundle(topic: Topic) {
        val n = draft(topic, L("Уведомления"), Intent(app.context, MainActivity::class.java).setAction("notices").putExtra("href", "")).setGroupSummary(true).build()
        try { system.notify(BUNDLE, n) } catch (_: SecurityException) { look() }
    }
    private fun draft(topic: Topic, title: String, open: Intent): NotificationCompat.Builder {
        val channel = topic.kinds.first()
        // Приглашение ждать не любит, остальное не перебивает
        val weight = if (channel == "invite") NotificationManagerCompat.IMPORTANCE_HIGH else NotificationManagerCompat.IMPORTANCE_DEFAULT
        system.createNotificationChannel(NotificationChannelCompat.Builder(channel, weight).setName(topic.name).build())
        return NotificationCompat.Builder(app.context, channel).setSmallIcon(R.drawable.notice).setColor(0xFFF7A43A.toInt()).setContentTitle(title).setAutoCancel(true)
            .setGroup("notices").setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
            .setContentIntent(PendingIntent.getActivity(app.context, 0, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
    }
    private suspend fun picture(url: String): Bitmap? = try {
        SingletonImageLoader.get(app.context).execute(ImageRequest.Builder(app.context).data(url).size(256).allowHardware(false).build()).image?.toBitmap()
    } catch (e: CancellationException) { throw e } catch (_: Exception) { null }

    /** Нажали уведомление: своё место в приложении или колокольчик, если открывать нечего */
    fun tapped(i: Intent) {
        val href = i.getStringExtra("href") ?: return
        val id = i.getStringExtra("id")
        val kind = NoticeKind.entries.firstOrNull { it.name == i.getStringExtra("kind") } ?: NoticeKind.unknown
        app.go {
            // Приложение могло запуститься от этого нажатия
            repeat(100) { if (app.me == null && app.phase is AppModel.Phase.Launching) delay(100) }
            if (app.me == null) return@go
            if (app.playerVisible) app.closePlayer()
            app.jump = if (href == DOWNLOADS) Route.Downloads else app.route(href, kind) ?: Route.Notices.takeIf { kind != NoticeKind.invite }
            if (id == null) return@go
            try { app.api?.call("POST", "/api/notifications/read", body("ids" to listOf(id))) } catch (_: ApiError) { /* останется в колокольчике непрочитанным */ }
            app.inbox.refresh(app)
        }
    }

    companion object {
        const val DOWNLOADS = "downloads"
        const val WORK = "notices"
        private const val SHOWN = "pushShown"
        private const val TEST = "test"
        private const val ID = 1
        private const val BUNDLE = 2
    }
}

class NoticeWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result = withContext(Dispatchers.Main) { (applicationContext as App).model.push.poll(); Result.success() }
}
