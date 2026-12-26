package rest.daly.cinema.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.Loadable
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.L
import rest.daly.cinema.core.MyCatalog
import rest.daly.cinema.core.MyPlugin
import rest.daly.cinema.core.PluginOffer
import rest.daly.cinema.core.body

private class ShopModel {
    val list = Loader<MyCatalog>()
    /** Какой сейчас готовим или ставим */
    var busy by mutableStateOf<String?>(null)
    /** Что ставим и про какой спросили: крутится та же строка */
    var offer by mutableStateOf<Pair<String, PluginOffer>?>(null)

    suspend fun load(app: AppModel) = list.load(app) { it.get("/api/me/plugins/catalog", timeout = Api.PATIENT) }
    private fun run(app: AppModel, key: String, work: suspend (Api) -> Unit) {
        val api = app.api ?: return
        if (busy != null) return
        busy = key
        app.go { try { work(api) } catch (e: ApiError) { app.handle(e) } finally { busy = null } }
    }
    fun tap(app: AppModel, p: MyCatalog.Item, open: Open) = run(app, p.key) { api ->
        // Уже стоит — открываем его страницу
        if (p.installed != null && !p.newer) api.get<List<MyPlugin>>("/api/me/plugins").firstOrNull { it.key == p.key && it.own == true }?.let { open(Route.Account(it.id, it.name)) }
        else offer = p.key to api.send("POST", "/api/me/plugins/inspect", body("key" to p.key), timeout = Api.PATIENT)
    }
    fun take(app: AppModel, key: String, o: PluginOffer, open: Open) = run(app, key) { api ->
        val p: MyPlugin = api.send("POST", "/api/me/plugins", body("token" to o.token), timeout = Api.PATIENT)
        load(app)
        open(Route.Account(p.id, p.name))
    }
}

/** Плагины, которые человек может поставить себе. Список ведёт сервер: файлов и адресов здесь не бывает */
@Composable
fun PluginCatalogScreen() {
    val app = LocalApp.current
    val open = LocalOpen.current
    val model = keep { ShopModel() }
    LaunchedEffect(Unit) { model.load(app) }
    Screen(L("Каталог"), column = Metrics.column) {
        val c = model.list.value ?: return@Screen item { Loadable(model.list, { app.go { model.load(app) } }) {} }
        if (c.plugins.isEmpty()) return@Screen item {
            MessageView(Ic.plugin, if (c.allowed) L("В\u00A0каталоге пока пусто") else L("Каталог закрыт"), if (c.allowed) null else L("Свои плагины разрешает администратор."), Modifier.fillParentMaxHeight(0.8f))
        }
        items(c.plugins, { it.key }) { p ->
            Column {
                Press({ model.tap(app, p, open) }, Modifier.fillMaxWidth()) {
                    Row(Modifier.fillMaxWidth().padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 14.dp), Arrangement.spacedBy(14.dp)) {
                        PluginIcon(p.icon, 44.dp)
                        Column(Modifier.weight(1f), Arrangement.spacedBy(3.dp)) {
                            Txt(p.name, 16, Medium)
                            Txt(p.description, 13, alpha = 0.72f, lines = 3)
                            if (p.can.isNotEmpty()) Txt(p.can, 13, alpha = 0.5f)
                        }
                        Box(Modifier.heightIn(min = 22.dp), Alignment.CenterEnd) {
                            if (model.busy == p.key) Spin(18.dp, LocalInk.current) else Txt(state(p), 14, Medium, alpha = if (p.installed == null && p.common != true || p.newer) 1f else 0.6f)
                        }
                    }
                }
                if (!Metrics.tv) Hair(Modifier.padding(start = 58.dp))
            }
        }
    }
    model.offer?.let { (key, o) -> OfferAsk(o, { model.offer = null }) { model.take(app, key, o, open) } }
}
private fun state(p: MyCatalog.Item) = if (p.newer) L("Обновить") else if (p.installed != null) L("Стоит") else if (p.common == true) L("Стоит для\u00A0всех") else L("Поставить")
