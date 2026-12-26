package rest.daly.cinema.app

import android.app.Notification
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.work.CoroutineWorker
import androidx.work.ForegroundInfo
import androidx.work.WorkerParameters
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import rest.daly.cinema.App
import rest.daly.cinema.MainActivity
import rest.daly.cinema.R
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Offline
import rest.daly.cinema.core.SavedVideo

/** Не даёт системе усыпить приложение, пока качается очередь; сама очередь — в `Downloads` */
class DownloadWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    private val app = (context as App).model
    private val store = app.downloads
    private val system = NotificationManagerCompat.from(context)
    private var told: String? = null
    /** Служба запущена: с ней система не торопит */
    private var served = false

    override suspend fun doWork(): Result = withContext(Dispatchers.Main) {
        try { if (store.carry { show() }) Result.success() else Result.retry() } finally { if (!served) system.cancel(ID) }
    }

    private suspend fun show() {
        val (title, text, share) = line() ?: return
        val n = notice(title, text, share)
        // Из фона служба запускается не всегда, а дневной срок у неё кончается: тогда качаем обычной работой, сколько дадут
        if (!served && (told == null || app.front.on)) try {
            setForeground(ForegroundInfo(ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC))
            served = true
        } catch (_: IllegalStateException) { /* уведомление покажем сами */ }
        val now = "$title$text"
        if (now == told) return
        told = now
        try { system.notify(ID, n) } catch (_: SecurityException) { /* уведомлений не разрешали: качаем и без них */ }
    }
    /** Одно видео — своим именем, несколько — общим счётом */
    private fun line(): Triple<String, String, Double?>? {
        val queue = store.items.filter { it.active || it.state == SavedVideo.State.waiting }
        val d = queue.singleOrNull()
        if (d != null) return Triple(listOfNotNull(d.card.title, d.episode?.let { L("Серия %@", it.number) }).joinToString(" · "), Offline.status(d, store.held), d.fraction.takeIf { it > 0 })
        if (queue.isEmpty()) return null
        val all = queue.sumOf { it.total }; val got = queue.sumOf { it.bytes }
        val text = store.held ?: if (all > 0) L("%@ из\u00A0%@", Format.size(got), Format.size(all)) else L("Сервер готовит")
        return Triple("${L("Загрузки")} · ${queue.size}", text, if (all > 0) got.toDouble() / all else null)
    }
    private fun notice(title: String, text: String, share: Double?): Notification {
        val c = applicationContext
        system.createNotificationChannel(NotificationChannelCompat.Builder("downloads", NotificationManagerCompat.IMPORTANCE_LOW).setName(L("Загрузки")).setShowBadge(false).build())
        val open = Intent(c, MainActivity::class.java).setAction("downloads").putExtra("href", DevicePush.DOWNLOADS)
        return NotificationCompat.Builder(c, "downloads").setSmallIcon(R.drawable.ic_download_simple).setContentTitle(title).setContentText(text)
            .setProgress(1000, ((share ?: 0.0) * 1000).toInt(), share == null).setOngoing(true).setSilent(true).setOnlyAlertOnce(true).setCategory(NotificationCompat.CATEGORY_PROGRESS)
            .setContentIntent(PendingIntent.getActivity(c, 0, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)).build()
    }
    private companion object { const val ID = 7 }
}
