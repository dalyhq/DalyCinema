package rest.daly.cinema.ui

import android.content.ClipboardManager
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import java.time.ZoneId
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.Serializable
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.CookieError
import rest.daly.cinema.core.CookieProblem
import rest.daly.cinema.core.CookieTaken
import rest.daly.cinema.core.Cookies
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.MyPlugin
import rest.daly.cinema.core.PluginLogin
import rest.daly.cinema.core.PluginOAuthStart
import rest.daly.cinema.core.body

/** Введённое живёт только в памяти: ни в сохранённое состояние, ни в журнал пароли и ключи не попадают */
private class SignInModel(val p: MyPlugin, val ways: List<PluginLogin>) {
    var kind by mutableStateOf((ways.firstOrNull { it.kind == p.account.way } ?: ways.firstOrNull())?.kind ?: "")
    var login by mutableStateOf(p.account.login ?: "")
    var secret by mutableStateOf("")
    var code by mutableStateOf("")
    /** Сайт просит одноразовый код: его слова */
    var askCode by mutableStateOf<String?>(null)
    var agent by mutableStateOf(p.account.userAgent ?: "")
    var taken by mutableStateOf<CookieTaken?>(null)
    var problem by mutableStateOf<String?>(null)
    var busy by mutableStateOf(false)
    var device by mutableStateOf<PluginOAuthStart?>(null)
    val path = "/api/me/plugins/${p.id}"
    val way get() = ways.firstOrNull { it.kind == kind }

    fun choose(k: String) { kind = k; problem = null; askCode = null; code = ""; secret = "" }
    val ready get() = when (kind) {
        "password" -> login.isNotEmpty() && secret.isNotEmpty() && (askCode == null || code.isNotEmpty())
        "token" -> secret.isNotBlank()
        else -> taken != null
    }
    suspend fun run(app: AppModel, work: suspend () -> Unit) {
        if (busy) return
        busy = true; problem = null
        try { work() } catch (e: ApiError.Unauthorized) { app.handle(e) } catch (e: ApiError) {
            if (e is ApiError.Server && e.code == "plugin_code") { askCode = e.message; code = "" } else problem = e.message
        } finally { busy = false }
    }
    suspend fun enter(app: AppModel): MyPlugin? {
        val b = when (kind) {
            "password" -> listOfNotNull("login" to login, "password" to secret, if (askCode != null) "code" to code.trim() else null)
            "token" -> listOf("token" to secret.trim())
            else -> { val t = taken ?: return null; listOfNotNull("cookies" to t.line, t.host?.let { "site" to it }, t.until?.let { "endsAt" to it.toString() }) }
        }
        return app.api?.send("PUT", "$path/account", body("way" to kind, "userAgent" to agent.trim(), *b.toTypedArray()), timeout = Api.PATIENT)
    }
    fun read(text: String) {
        problem = null
        val hosts = way?.hosts?.ifEmpty { null } ?: p.hosts
        try { taken = Cookies.take(Cookies.read(text), hosts) } catch (e: CookieError) {
            taken = null
            problem = when (e.problem) {
                CookieProblem.none -> L("Здесь нет cookie. Нужна выгрузка из\u00A0браузера или строка «имя=значение»")
                CookieProblem.alien -> L("Здесь cookie других сайтов, а\u00A0нужны для\u00A0%@", hosts.firstOrNull()?.replace("*.", "") ?: "")
                CookieProblem.stale -> L("Срок этих cookie вышел. Войдите на\u00A0сайт в\u00A0браузере и\u00A0выгрузите их заново")
            }
        }
    }

    @Serializable private class Finished(val done: Boolean)
    suspend fun finish(api: Api, state: String) = api.send<Finished>("POST", "$path/oauth/finish", body("state" to state), timeout = Api.PATIENT).done
}

/** Вход на сайт плагина: пароль с кодом, cookie, ключ или страница самого сайта. На телевизоре — только код с экрана */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SignIn(p: MyPlugin, all: List<PluginLogin>, done: (MyPlugin) -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val life = LocalLifecycleOwner.current.lifecycle
    val scope = rememberCoroutineScope()
    val m = remember(p.id) { SignInModel(p, if (Metrics.tv) all.filter { it.kind == "oauth" } else all) }
    val way = m.way
    fun go(work: suspend () -> MyPlugin?) { scope.launch { m.run(app) { work()?.let(done) } } }
    val enter = { if (m.ready) go { m.enter(app) } }

    /** Страница чужого сайта поверх приложения: возвращается только одноразовый `state`, ни кода, ни токена в нём нет. null — человек её закрыл */
    suspend fun visit(url: String): String? = coroutineScope {
        val back = CompletableDeferred<String?>()
        app.site = back
        val watch = launch {
            withTimeoutOrNull(5000) { life.currentStateFlow.first { it < Lifecycle.State.RESUMED } }
            life.currentStateFlow.first { it == Lifecycle.State.RESUMED }
            delay(800) // ссылка назад приходит раньше, чем экран оживает; с запасом на медленное устройство
            back.complete(null)
        }
        openPage(context, url)
        try { back.await() } finally { watch.cancel(); app.site = null }
    }
    suspend fun viaSite(): MyPlugin? {
        val api = app.api ?: return null
        val start: PluginOAuthStart = api.send("POST", "${m.path}/oauth", body((if (Metrics.tv) "device" else "app") to true), timeout = Api.PATIENT)
        if (start.userCode != null) {
            m.device = start
            try { while (!m.finish(api, start.state)) delay(maxOf(1000, start.intervalMs ?: 5000).toLong()) } finally { m.device = null }
        } else if (Metrics.tv) throw ApiError.Server(409, "", L("Этот сайт не\u00A0умеет входить по\u00A0коду. Войдите на\u00A0телефоне или на\u00A0сайте"))
        else if (!m.finish(api, visit(app.safeLink(start.url)?.toString() ?: return null) ?: return null)) return null
        return api.get<List<MyPlugin>>("/api/me/plugins").firstOrNull { it.id == p.id }
    }

    Column(Modifier.fillMaxWidth().padding(top = 16.dp), Arrangement.spacedBy(14.dp)) {
        if (m.ways.isEmpty()) Txt(L("Войти можно на\u00A0телефоне или на\u00A0сайте: «Настройки → Плагины»"), 15, modifier = Modifier.readable().padding(horizontal = 16.dp, vertical = 12.dp), color = Color.text3)
        if (m.ways.size > 1) FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            for (w in m.ways) Press({ if (w.kind != m.kind) m.choose(w.kind) }, selected = w.kind == m.kind, role = Role.Tab, align = Alignment.Center) { focused ->
                Box(Modifier.background(if (w.kind == m.kind && !focused) Color.fill3 else Color.Transparent).heightIn(min = 48.dp).padding(horizontal = 12.dp), Alignment.Center) {
                    Txt(name(w.kind), 14, Semi, alpha = if (w.kind == m.kind) 1f else 0.6f, lines = 1)
                }
            }
        }
        when (m.kind) {
            "password" -> {
                Field(way?.label ?: L("Имя на\u00A0сайте"), m.login, { m.login = it }, keyboard = KeyboardType.Email)
                Field(L("Пароль"), m.secret, { m.secret = it }, secret = true, last = m.askCode == null, onDone = { enter() })
                m.askCode?.let { words ->
                    // Осталось ввести только код: курсор сразу в нём
                    val here = remember { FocusRequester() }
                    LaunchedEffect(Unit) { here.requestFocus() }
                    Field(L("Одноразовый код"), m.code, { m.code = it }, note = words, last = true, keyboard = KeyboardType.Ascii, modifier = Modifier.focusRequester(here), onDone = { enter() })
                }
            }
            "token" -> Field(way?.label ?: L("Ключ"), m.secret, { m.secret = it }, secret = true, last = true, onDone = { enter() })
            "cookie" -> CookieFields(m)
        }
        way?.note?.let { Txt(it, 13, color = Color.text3) }
        m.device?.let { Waiting(app, it, way?.label ?: p.name) }
        m.problem?.let { Problem(it) }
        if (m.kind == "oauth") {
            if (p.noOauth == true) Txt(L("Администратор ещё не\u00A0настроил вход через этот сайт."), 15, modifier = Modifier.readable().padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 12.dp), color = Color.text3)
            else if (m.device == null) PlayButton(L("Войти через %@", way?.label ?: p.name), { go(::viaSite) }, wide = !Metrics.tv, busy = m.busy)
        } else if (way != null) PlayButton(if (m.askCode == null) L("Подключить") else L("Подтвердить"), { enter() }, wide = true, busy = m.busy, enabled = m.ready)
    }
}
private fun name(kind: String) = when (kind) { "password" -> L("Пароль"); "cookie" -> "Cookie"; "token" -> L("Ключ"); else -> L("Через сайт") }

@Composable
private fun Field(label: String, value: String, set: (String) -> Unit, secret: Boolean = false, note: String? = null, hint: String = " ", last: Boolean = false, keyboard: KeyboardType = KeyboardType.Text, modifier: Modifier = Modifier, onDone: () -> Unit = {}) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    FieldLabel(label)
    InputField(value, set, label, modifier, hint = hint, limit = 4000, secret = secret, plain = true, keyboard = keyboard, action = if (last) ImeAction.Go else ImeAction.Next, onDone = onDone)
    if (note != null) Txt(note, 13, color = Color.text3)
}

@Composable
private fun CookieFields(m: SignInModel) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri != null) scope.launch {
            val f = context.pick(uri, 5 shl 20)
            if (f.data == null || f.big) m.problem = L("Файл не\u00A0прочитался. Выгрузка cookie не\u00A0бывает больше 5\u00A0МБ") else m.read(f.data.decodeToString())
        }
    }
    m.taken?.let { t ->
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                Txt(t.host?.let { L("Взяли %@ для\u00A0%@", t.names.size, it) } ?: L("Взяли %@", t.names.size), 16)
                t.until?.let { Txt(L("Действуют до\u00A0%@", Format.date(it.atZone(ZoneId.systemDefault()).toLocalDate())), 13, color = Color.text3) }
            }
            TextButton(L("Убрать"), { m.taken = null }, quiet = true)
        }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        GhostButton(L("Выбрать файл…"), { try { picker.launch(arrayOf("*/*")) } catch (_: android.content.ActivityNotFoundException) { m.problem = L("Не\u00A0получилось") } }, icon = Ic.file, compact = true)
        GhostButton(L("Вставить"), { m.read(context.getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString().orEmpty()) }, compact = true)
    }
    Txt(L("cookies.txt, JSON, таблица. Лишнее не\u00A0уйдёт."), 13, color = Color.text3)
    Field("User-Agent", m.agent, { m.agent = it }, hint = L("Тот же браузер, откуда cookie"), last = true)
}

/** Сайт просит ввести код у себя: телефон открывает страницу сам, у телевизора — код для камеры */
@Composable
private fun Waiting(app: AppModel, d: PluginOAuthStart, name: String) = Row(Modifier.readable().padding(if (Metrics.tv) 16.dp else 0.dp), Arrangement.spacedBy(32.dp), Alignment.CenterVertically) {
    val context = LocalContext.current
    val url = app.safeLink(d.urlComplete ?: d.url)
    Column(Modifier.weight(1f), Arrangement.spacedBy(10.dp)) {
        Txt(L("Откройте сайт и\u00A0введите там этот код"), 15, color = Color.text2)
        Txt(d.userCode.orEmpty(), 30, Bold, color = Color.text1, digits = true)
        app.safeLink(d.url)?.let { Txt(it.host + it.encodedPath, 15, color = Color.text2) }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) { Spin(16.dp); Txt(L("Ждём, пока вы подтвердите вход…"), 13, color = Color.text3) }
        if (!Metrics.tv && url != null) TextButton(L("Открыть %@", name), { openPage(context, url.toString()) })
    }
    if (Metrics.tv && url != null) QrCode(url.toString(), 170.dp)
}
