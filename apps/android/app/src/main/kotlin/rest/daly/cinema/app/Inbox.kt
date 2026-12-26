package rest.daly.cinema.app

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Notice
import rest.daly.cinema.core.NoticeList
import rest.daly.cinema.core.Notify
import rest.daly.cinema.core.TitleRequest
import rest.daly.cinema.core.body

/** Уведомления и заявки, которые ждут решения: числа у колокольчика и в меню */
class Inbox {
    var unread by mutableIntStateOf(0)
        private set
    var pending by mutableIntStateOf(0)
        private set
    var items by mutableStateOf<List<Notice>?>(null)
        private set
    var error by mutableStateOf<String?>(null)
        private set

    fun clear() { unread = 0; pending = 0; items = null; error = null }

    suspend fun refresh(app: AppModel) {
        val api = app.api ?: return
        val me = app.me ?: return
        try {
            val r: NoticeList = api.get("/api/notifications")
            val shown = r.items.filter { Notify.fits(it, me) }
            unread = if (shown.size == r.items.size) r.unread else shown.count { !it.read }
            items = shown
            error = null
            app.push.seen(r.items)
        } catch (e: CancellationException) { throw e } catch (e: ApiError) {
            // Старый сервер уведомлений не шлёт
            if (e.isNotFound) items = emptyList() else error = e.words
        }
        if (me.canApprove) try { pending = api.get<List<TitleRequest>>("/api/requests", "state" to "pending").size } catch (_: ApiError) { /* число у меню необязательно */ }
    }

    /** Без списка — прочитано всё. Видно сразу, а при сбое возвращается как было */
    suspend fun read(app: AppModel, ids: List<String>? = null) {
        val was = items to unread
        val fresh = { n: Notice -> !n.read && (ids == null || n.id in ids) }
        val n = items?.count(fresh) ?: 0
        if (ids != null && n == 0) return
        items = items?.map { if (fresh(it)) it.copy(read = true) else it }
        unread = if (ids == null) 0 else maxOf(0, unread - n)
        app.push.seen(items)
        try { app.api?.call("POST", "/api/notifications/read", if (ids == null) body() else body("ids" to ids)) } catch (e: ApiError) {
            items = was.first; unread = was.second
            app.handle(e)
        }
    }
}
