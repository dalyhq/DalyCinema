package rest.daly.cinema

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import rest.daly.cinema.app.NoticeWorker

/** Спросить о новостях сейчас, не дожидаясь четверти часа: периодическую работу раньше срока система не запускает */
class CheckReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) { WorkManager.getInstance(c).enqueue(OneTimeWorkRequestBuilder<NoticeWorker>().build()) }
}
