package rest.daly.cinema.app

import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.DiscoverItem
import rest.daly.cinema.core.Features
import rest.daly.cinema.core.FollowAction
import rest.daly.cinema.core.FollowMode
import rest.daly.cinema.core.FollowSearch
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Premiere
import rest.daly.cinema.core.TitleRequest
import rest.daly.cinema.core.body

/** Дело, после которого меняются страницы: при ошибке говорит о ней сам */
suspend fun AppModel.act(done: String? = null, work: suspend (Api) -> Unit): Boolean = try {
    work(api ?: return false)
    if (done != null) say(done)
    touch()
    true
} catch (e: ApiError) { handle(e); false }

suspend fun AppModel.ask(titleId: String, seasons: List<Int>, note: String): Boolean {
    val b = listOfNotNull("titleId" to titleId, ("seasons" to seasons).takeIf { seasons.isNotEmpty() }, ("note" to note).takeIf { note.isNotEmpty() })
    return act(L("Попросили. Ответ появится на\u00A0странице тайтла")) { it.call("POST", "/api/requests", body(*b.toTypedArray())) }
}
suspend fun AppModel.cancel(r: TitleRequest) = act(L("Заявка отменена")) { it.call("DELETE", "/api/requests/${r.id}") }
suspend fun AppModel.approve(r: TitleRequest, action: FollowAction = FollowAction.download) = act(L("«%@»: ищем раздачу", r.title.title)) { it.call("POST", "/api/requests/${r.id}/approve", body("action" to action.name)) }
suspend fun AppModel.decline(r: TitleRequest, why: String = "") = act(L("«%@»: заявка отклонена", r.title.title)) { it.call("POST", "/api/requests/${r.id}/decline", if (why.isEmpty()) body() else body("reason" to why)) }

suspend fun AppModel.follow(titleId: String, mode: FollowMode, season: Int?, action: FollowAction, profile: String?): Boolean {
    // Профиль выбирают на сайте: здесь его только не теряем
    val b = listOfNotNull("mode" to mode.name, "action" to action.name, season?.takeIf { mode == FollowMode.season }?.let { "season" to it }, profile?.let { "profileId" to it })
    return act(L("Следим. Найдём и\u00A0добавим сами")) { it.call("PUT", "/api/titles/$titleId/follow", body(*b.toTypedArray())) }
}
suspend fun AppModel.unfollow(titleId: String) = act(L("Больше не\u00A0следим")) { it.call("DELETE", "/api/titles/$titleId/follow") }
suspend fun AppModel.searchNow(titleId: String) {
    try {
        val r: FollowSearch = (api ?: return).send("POST", "/api/titles/$titleId/follow/search", timeout = Api.PATIENT)
        say(r.message.ifEmpty { L("Поискали") })
        touch()
    } catch (e: ApiError) { handle(e) }
}

// Сообщить, когда выйдет

fun AppModel.waiting(id: String?, p: Premiere): Boolean = id?.let { waits[it] } ?: p.waiting
/** Только весть: сам фильм не ищется и не скачивается */
suspend fun AppModel.toggleWait(id: String, p: Premiere) {
    val on = !waiting(id, p)
    try {
        api?.call(if (on) "PUT" else "DELETE", "/api/titles/$id/wait")
        waits[id] = on
        say(if (!on) L("Сообщать не\u00A0будем") else if (me?.has(Features::downloads) == false) L("Сообщим, когда выйдет") else L("Сообщим, когда выйдет в\u00A0хорошем качестве. Сам фильм не\u00A0скачается"))
    } catch (e: ApiError) { handle(e) }
}
suspend fun AppModel.toggleWait(d: DiscoverItem) { val p = d.premiere ?: return; try { toggleWait(adopt(d), p) } catch (e: ApiError) { handle(e) } }
