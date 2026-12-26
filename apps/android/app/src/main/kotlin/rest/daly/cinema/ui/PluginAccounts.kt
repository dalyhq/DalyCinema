package rest.daly.cinema.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import java.time.ZoneId
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.Loadable
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.MyPlugin
import rest.daly.cinema.core.PluginDoor
import rest.daly.cinema.core.PluginForm
import rest.daly.cinema.core.PluginOffer
import rest.daly.cinema.core.body
import kotlinx.serialization.Serializable

/** Плагины человека и страницы, открытые всем */
data class MyPlugins(val mine: List<MyPlugin>, val doors: List<PluginDoor>) {
    val isEmpty get() = mine.isEmpty() && doors.isEmpty()
    companion object {
        /** Сервер старше приложения отвечает 404: плагинов для людей на нём нет */
        suspend fun load(api: Api): MyPlugins {
            suspend fun <T> old(work: suspend () -> List<T>): List<T> = try { work() } catch (e: ApiError) { if (e.isNotFound) emptyList() else throw e }
            return MyPlugins(old { api.get("/api/me/plugins") }, old { api.get<List<PluginDoor>>("/api/plugins/pages") }.filter { it.audience == "everyone" })
        }
    }
}
val MyPlugin.Mood.text get() = when (this) {
    MyPlugin.Mood.none -> L("Не\u00A0подключён")
    MyPlugin.Mood.connected -> L("Подключён")
    MyPlugin.Mood.login -> L("Нужно войти заново")
    MyPlugin.Mood.soon -> L("Вход скоро закончится")
    MyPlugin.Mood.shared -> L("Работает общий аккаунт")
    MyPlugin.Mood.free -> L("Работает")
    MyPlugin.Mood.off -> L("Выключен")
}

private class MyPluginsModel {
    val all = Loader<MyPlugins>()
    suspend fun load(app: AppModel) = all.load(app) { MyPlugins.load(it) }
    suspend fun tell(app: AppModel, p: MyPlugin, on: Boolean) {
        try {
            val next: MyPlugin = app.api?.send("PATCH", "/api/me/plugins/${p.id}", body("watching" to on)) ?: return
            all.mutate { a -> a.copy(mine = a.mine.map { if (it.id == next.id) next else it }) }
        } catch (e: ApiError) { app.handle(e) }
    }
}

/** Плагины глазами человека: свои аккаунты на их сайтах и что им можно рассказать */
@Composable
fun MyPluginsScreen() {
    val app = LocalApp.current
    val open = LocalOpen.current
    val model = keep { MyPluginsModel() }
    var asking by remember { mutableStateOf<MyPlugin?>(null) }
    // Вернулись со страницы аккаунта: состояние там могло смениться
    LaunchedEffect(Unit) { model.load(app) }
    val may = app.me?.ownPlugins == true
    Screen(L("Плагины"), column = Metrics.column) {
        val all = model.all.value ?: return@Screen item { Loadable(model.all, { app.go { model.load(app) } }) {} }
        if (all.isEmpty) return@Screen item {
            MessageView(Ic.plugin, L("Плагинов пока нет"), if (may) L("Поставьте из\u00A0каталога: работать они будут только у\u00A0вас.") else L("Их ставит администратор."), Modifier.fillParentMaxHeight(0.8f), if (may) L("Открыть каталог") else null) { open(Route.PluginCatalog) }
        }
        val own = all.mine.filter { it.own == true }
        val common = all.mine.filter { it.own != true && it.asks }
        val listeners = all.mine.filter { it.watching != null && it.enabled != false }
        if (own.isNotEmpty() || may) {
            item { FormHead(L("Мои")) }
            items(own) { PluginRow(it) }
            if (may) item { FormRow(L("Добавить из\u00A0каталога"), { open(Route.PluginCatalog) }) }
        }
        if (common.isNotEmpty()) { item { FormHead(L("Плагины сервера")) }; items(common) { PluginRow(it) } }
        if (listeners.isNotEmpty()) {
            item { FormHead(L("Рассказывать о\u00A0просмотре")) }
            items(listeners) { p ->
                Toggle(p.name, p.watching == true, p.site?.let { L("Отправляет на\u00A0%@", it.replace("*.", "")) } ?: L("В\u00A0интернет не\u00A0ходит")) { on -> if (on) asking = p else app.go { model.tell(app, p, false) } }
            }
        }
        if (all.doors.isNotEmpty()) { item { FormHead(L("Страницы")) }; items(all.doors) { d -> IconRow(d.icon, d.title, null) { open(Route.Plugin(d.pluginId, d.title, "")) } } }
    }
    asking?.let { p ->
        Ask(
            L("Рассказывать «%@»?", p.name), { asking = null }, L("Он узнает, что вы начали, досмотрели, оценили или добавили в\u00A0список. Имени, почты и\u00A0прежней истории не\u00A0получит."),
            listOf(Item(L("Разрешить")) { app.go { model.tell(app, p, true) } }),
        )
    }
}
@Composable
private fun PluginRow(p: MyPlugin) { val open = LocalOpen.current; val mood = p.mood(); IconRow(p.icon, p.name, mood.text, bad = mood == MyPlugin.Mood.login) { open(Route.Account(p.id, p.name)) } }
@Composable
private fun IconRow(icon: String?, name: String, sub: String?, bad: Boolean = false, run: () -> Unit) = Column {
    Press(run, Modifier.fillMaxWidth()) { focused ->
        Row(Modifier.fillMaxWidth().heightIn(min = 62.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
            PluginIcon(icon, 36.dp)
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) { Txt(name, 16); if (sub != null) Txt(sub, 13, alpha = 0.6f) }
            if (bad) Sign(Ic.alert, 20.dp, color = if (focused) Color.Black else Color.danger)
            Sign(Ic.right, 14.dp, alpha = 0.4f)
        }
    }
    if (!Metrics.tv) Hair(Modifier.padding(start = 50.dp))
}

private class AccountModel(val id: String) {
    val loader = Loader<MyPlugin>()
    var busy by mutableStateOf(false)
    var changing by mutableStateOf(false)
    /** Чем кончилась проверка, если плохо */
    var checked by mutableStateOf<String?>(null)
    var unsaved by mutableStateOf<String?>(null)
    var offer by mutableStateOf<PluginOffer?>(null)
    var form by mutableStateOf(PluginForm(emptyList()))
    val path = "/api/me/plugins/$id"

    suspend fun load(app: AppModel) {
        loader.load(app) { api -> api.get<List<MyPlugin>>("/api/me/plugins").firstOrNull { it.id == id } ?: throw ApiError.Server(404, "not_found", L("Этот плагин администратор убрал")) }
        refill()
    }
    fun put(p: MyPlugin, over: Boolean = false) { loader.mutate { p }; refill(over) }
    /** Введённое, но не сохранённое переключатель или проверка не стирают */
    private fun refill(over: Boolean = false) { loader.value?.let { if (over || form.changes.isEmpty()) form = PluginForm(it.settings, it.values) } }
    fun act(app: AppModel, work: suspend (Api) -> Unit) {
        val api = app.api ?: return
        if (busy) return
        busy = true
        app.go { try { work(api) } catch (e: ApiError) { app.handle(e) } finally { busy = false } }
    }
    fun patch(app: AppModel, key: String, on: Boolean) = act(app) { put(it.send("PATCH", path, body(key to on))) }

    @Serializable private class Answer(val ok: Boolean, val error: String? = null)
    fun check(app: AppModel, p: MyPlugin) = act(app) { api ->
        val r: Answer = api.send("POST", "$path/test", timeout = Api.PATIENT)
        checked = if (r.ok) null else r.error ?: L("Не\u00A0получилось")
        if (r.ok) app.say(if (p.mood() == MyPlugin.Mood.free) L("Работает") else L("Сайт пускает, всё работает"))
        load(app)
    }
    /** Сервер сразу пробует войти с новыми данными: отказ сайта остаётся рядом с полями */
    fun save(app: AppModel) {
        unsaved = null
        act(app) { api ->
            try { put(api.send("PATCH", path, body("values" to form.changes), timeout = Api.PATIENT), over = true); app.say(L("Сохранено")) } catch (e: ApiError.Unauthorized) { throw e } catch (e: ApiError) { unsaved = e.message }
        }
    }
    fun update(app: AppModel, p: MyPlugin) = act(app) { api ->
        val o: PluginOffer = api.send("POST", "/api/me/plugins/inspect", body("key" to p.key.orEmpty()), timeout = Api.PATIENT)
        if (o.asks) offer = o else install(app, api, o)
    }
    suspend fun install(app: AppModel, api: Api, o: PluginOffer) { put(api.send("POST", "/api/me/plugins", body("token" to o.token), timeout = Api.PATIENT)); app.say(L("Обновлён")) }
}

/** Один плагин: вход на его сайт, личные поля, проверка и «Отключить» */
@Composable
fun MyPluginScreen(id: String, name: String) {
    val app = LocalApp.current
    val back = LocalBack.current
    val model = keep { AccountModel(id) }
    var leaving by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { model.load(app) }
    val p = model.loader.value
    val title = p?.name ?: name
    Screen(title, column = Metrics.column) {
        if (p == null) return@Screen item { Loadable(model.loader, { app.go { model.load(app) } }) {} }
        val gap = 28.dp
        if (p.own == true) {
            item { Toggle(L("Включён"), p.enabled != false) { model.patch(app, "enabled", it) } }
            p.update?.let { next -> item { FormRow(if (model.busy) L("Обновляем…") else L("Обновить до\u00A0%@", next), { model.update(app, p) }, arrow = false) } }
            if (p.enabled != false && p.asks) item { Spacer(Modifier.height(gap)) }
        }
        // Свой плагин, которому ничего от человека не нужно: рассказывать не о чем
        if (p.enabled != false && p.asks) state(app, model, p) { leaving = true }
        val ways = p.signIn?.shown.orEmpty()
        if (ways.isNotEmpty() && (p.account.state != "connected" || model.changing)) item("sign") {
            SignIn(p, ways) { next -> model.changing = false; model.put(next); app.say(L("«%@»: аккаунт подключён", p.name)) }
        }
        if (Metrics.tv) {
            if (p.settings.isNotEmpty() && ways.isEmpty()) item { Txt(L("Ввести данные можно на\u00A0телефоне или на\u00A0сайте: «Настройки → Плагины»"), 15, modifier = Modifier.readable().padding(horizontal = 16.dp, vertical = 12.dp), color = Color.text3) }
        } else if (model.form.shown.isNotEmpty()) item("fields") { Fields(app, model, p) }

        val mine = p.hasAgent || p.ownAgent
        val common = p.own == true && (p.commonAgent == true || p.viaAgent == true)
        if (mine || common) item { Spacer(Modifier.height(gap)) }
        if (common) item { Toggle(L("Через компьютер сервера"), p.viaAgent == true, L("Если сайт не\u00A0пускает сам сервер")) { model.patch(app, "viaAgent", it) } }
        if (mine) item { Toggle(L("Через мой компьютер"), p.ownAgent, L("Сайт увидит ваш домашний адрес")) { model.patch(app, "ownAgent", it) } }
        if (p.own == true) { item { Spacer(Modifier.height(gap)) }; item { FormRow(L("Удалить плагин"), { removing = true }, arrow = false, danger = true) } }
    }
    if (leaving) Ask(L("Отключить «%@»?", title), { leaving = false }, L("Вход и\u00A0настройки плагина сотрутся. На\u00A0самом сайте аккаунт останется."), listOf(Item(L("Отключить"), danger = true) {
        model.act(app) { model.put(it.send("DELETE", "${model.path}/account"), over = true); model.changing = false; model.checked = null }
    }))
    if (removing) Ask(L("Удалить «%@»?", title), { removing = false }, L("Вместе с\u00A0ним сотрётся всё, что вы в\u00A0него ввели."), listOf(Item(L("Удалить"), danger = true) {
        model.act(app) { it.call("DELETE", model.path); back?.invoke() }
    }))
    model.offer?.let { o -> OfferAsk(o, { model.offer = null }) { model.act(app) { api -> model.install(app, api, o) } } }
}

private fun LazyListScope.state(app: AppModel, model: AccountModel, p: MyPlugin, leave: () -> Unit) {
    val mood = p.mood()
    item {
        val more = p.account.error ?: p.account.endsAt?.let { L("Действует до\u00A0%@", Format.date(it.atZone(ZoneId.systemDefault()).toLocalDate(), year = false)) } ?: when {
            p.account.login != null -> mood.text
            mood == MyPlugin.Mood.none -> L("Без вашего аккаунта плагин у\u00A0вас не\u00A0работает")
            mood == MyPlugin.Mood.shared -> L("Можно подключить свой")
            else -> null
        }
        Column(Modifier.readable().fillMaxWidth().padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 10.dp), Arrangement.spacedBy(4.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
                PluginIcon(p.icon, 44.dp)
                Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
                    Txt(p.account.login ?: mood.text, 17, Semi)
                    if (more != null) Txt(more, 14, color = if (p.account.state == "login") Color.danger else Color.text3)
                }
            }
        }
    }
    if (mood != MyPlugin.Mood.none) {
        item { FormRow(if (model.busy) L("Проверяем…") else L("Проверить"), { model.check(app, p) }, arrow = false) }
        model.checked?.let { item { Problem(it) } }
    }
    if (p.account.state != "none") {
        if (p.account.state == "connected" && !model.changing && p.signIn?.shown?.isNotEmpty() == true) item { FormRow(L("Сменить"), { model.changing = true }, arrow = false) }
        item { FormRow(L("Отключить"), leave, arrow = false, danger = true) }
    }
}
@Composable
private fun Fields(app: AppModel, model: AccountModel, p: MyPlugin) = Column(Modifier.padding(top = 20.dp), Arrangement.spacedBy(18.dp)) {
    for (f in model.form.shown) FieldOf(model.form, f, p.hasSecrets) { model.form = it }
    // Без входа на сайт свой аккаунт и есть эти поля: что с ними делать, видно сразу
    val first = p.signIn == null && p.account.state == "none" && p.mood() != MyPlugin.Mood.free
    val changed = model.form.changes.isNotEmpty()
    if (first || changed) PlayButton(if (first) L("Подключить") else L("Сохранить"), { model.save(app) }, wide = true, busy = model.busy, enabled = changed && model.form.shown.all { model.form.issue(it, p.hasSecrets) == null })
    model.unsaved?.let { Problem(it) }
}

/** Короткий вопрос перед установкой: куда плагин ходит и что видит */
@Composable
fun OfferAsk(o: PluginOffer, onClose: () -> Unit, take: () -> Unit) =
    if (o.replaces == null) Ask(L("Поставить «%@»?", o.name), onClose, o.rights, listOf(Item(L("Поставить")) { take() }))
    else Ask(L("Обновить «%@»?", o.name), onClose, o.rights, listOf(Item(L("Обновить")) { take() }))
