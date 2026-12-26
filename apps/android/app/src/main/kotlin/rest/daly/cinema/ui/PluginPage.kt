package rest.daly.cinema.ui

import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.delay
import kotlinx.serialization.json.JsonObject
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.L
import rest.daly.cinema.core.PluginPage
import rest.daly.cinema.core.PluginPlace
import rest.daly.cinema.core.body

private class PageModel(val id: String, path: String) {
    var place by mutableStateOf(PluginPlace(path))
    var page by mutableStateOf<PluginPage?>(null)
    var error by mutableStateOf<ApiError?>(null)
    var busy by mutableStateOf(false)
    var typing = false

    private val key get() = "$id\n${place.path}\n${place.q ?: ""}\n${place.page ?: 1}"
    suspend fun load(app: AppModel) {
        val api = app.api ?: return
        val at = "${api.base}\n$key"
        known[at]?.let { page = it }
        try {
            val fresh: PluginPage = api.get("/api/plugins/$id/page", "path" to place.path, "q" to place.q, "page" to place.page, timeout = Api.PATIENT)
            if (at != "${api.base}\n$key") return
            known[at] = fresh; page = fresh; error = null
        } catch (e: ApiError) {
            if (e is ApiError.Unauthorized) return app.handle(e)
            // Прежнее на экране полезнее ошибки, если только она не просит войти
            if (e is ApiError.Server && e.code == "plugin_account") page = null
            error = e
        }
    }
    /** После отправки формы плагин отвечает уже новой страницей */
    fun send(app: AppModel, path: String, form: JsonObject) {
        val api = app.api ?: return
        if (busy) return
        busy = true
        app.go {
            try {
                val next: PluginPage = api.send("POST", "/api/plugins/$id/page", body("path" to path, "form" to form), timeout = Api.PATIENT)
                page = next
                known.remove("${api.base}\n$key")
                next.message?.let(app::say)
            } catch (e: ApiError) { app.handle(e) } finally { busy = false }
        }
    }
    private companion object {
        /** Страницы, которые уже открывали: показываются сразу, свежее едет следом. До перезапуска */
        val known = HashMap<String, PluginPage>()
    }
}

@Composable
fun PluginPageScreen(id: String, title: String, path: String) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val life = LocalLifecycleOwner.current.lifecycle
    val model = keep { PageModel(id, path) }
    LaunchedEffect(model.place) {
        model.load(app)
        // Обновляется сама, пока на неё смотрят и ничего в ней не пишут
        while (true) {
            delay(maxOf(5000, model.page?.refreshMs ?: break).toLong())
            if (life.currentState == Lifecycle.State.RESUMED && !model.busy && !model.typing) model.load(app)
        }
    }
    val page = model.page; val error = model.error
    // Карточкам и таблицам нужно место: колонка шире, чем у настроек. Поле — у самих блоков: полка листается до края экрана
    val side = maxOf(Metrics.pad, (LocalSpace.current.width - 700.dp) / 2)
    val name = page?.title ?: title
    Screen(if (Metrics.tv) "" else name, refresh = { model.load(app) }) {
        if (Metrics.tv) item { Txt(name, 28, Bold, Modifier.padding(start = side, bottom = 16.dp).semantics { heading() }) }
        if (page != null) item { PluginBlocks(page.blocks, side, model.busy, { model.typing = it }, { open(Route.Plugin(id, page.title, it)) }, { model.place = it }) { at, form -> model.send(app, at, form) } }
        else if (error == null) item { LoadingView() }
        else if (error.isPluginAccount) item { MessageView(Ic.personAsk, L("Нужен ваш аккаунт"), error.message, action = L("Мои аккаунты")) { open(Route.Account(id, title)) } }
        else item { FailView(error.message.orEmpty()) { model.error = null; app.go { model.load(app) } } }
    }
}
