package rest.daly.cinema.ui

import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.browser.customtabs.CustomTabColorSchemeParams
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import rest.daly.cinema.BuildConfig
import rest.daly.cinema.MainActivity
import rest.daly.cinema.app.AppModel.Phase
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.words
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.AuthMethods
import rest.daly.cinema.core.DevicePoll
import rest.daly.cinema.core.DeviceStart
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Qr
import rest.daly.cinema.core.body

/** Страница в браузере поверх приложения: там уже есть вход человека */
fun openPage(c: Context, url: String) {
    val dark = CustomTabColorSchemeParams.Builder().setToolbarColor(Color.Black.toArgb()).build()
    try { CustomTabsIntent.Builder().setDefaultColorSchemeParams(dark).setShowTitle(true).build().launchUrl(c, Uri.parse(url)) }
    catch (_: android.content.ActivityNotFoundException) { runCatching { c.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } }
}

/** Всё до главной: адрес сервера, вход по коду, ожидание роли */
@Composable
fun Gate() {
    val app = LocalApp.current
    // Скачанное — обычный экран со своей шапкой, а не окошко посередине
    if (app.phase is Phase.Offline && app.downloads.done) return DownloadsScreen(alone = true)
    Box(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding(), Alignment.Center) {
        // В шлеме набирать неудобно: первым — вход взглядом на QR-код
        val scan = canScan()
        var byHand by remember { mutableStateOf(false) }
        var byCode by remember { mutableStateOf(false) }
        when (val p = app.phase) {
            Phase.Launching, is Phase.Ready -> Glyph(72.dp)
            is Phase.Server -> if (scan && !byHand) ScanGate(L("Ввести адрес")) { byHand = true } else ServerForm(p.error, { byHand = false }.takeIf { scan })
            is Phase.Login -> if (scan && byCode) ScanGate(L("Назад")) { byCode = false } else LoginView(p.methods, p.error, { byCode = true }.takeIf { scan })
            is Phase.Offline -> {
                // Сервер вернулся — человек уже внутри, нажимать ничего не нужно
                LaunchedEffect(p) { while (true) { delay(5000); app.launch() } }
                val silent = L("Сервер не отвечает")
                Stuck(Ic.offline, silent, if (p.why == silent) app.serverHost else "${app.serverHost}\n${p.why}", L("Повторить")) { app.launch() }
            }
            is Phase.Waiting -> Stuck(Ic.hourglass, L("Ждём доступа"), L("%@, вы вошли. Осталось, чтобы администратор сервера выдал вам роль зрителя.", p.me.name), L("Проверить")) { app.loadMe() }
        }
    }
}

@Composable
private fun Stuck(icon: Int, title: String, text: String, action: String, run: suspend () -> Unit) {
    val app = LocalApp.current
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        val first = remember { FocusRequester() }
        if (Metrics.tv) LaunchedEffect(Unit) { first.requestFocus() }
        MessageView(icon, title, text, Modifier.focusRequester(first).focusGroup(), action = action) { app.go { run() } }
        TextButton(L("Другой сервер"), { app.go { app.changeServer() } }, quiet = true)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ServerForm(error: String?, onScan: (() -> Unit)?) {
    val app = LocalApp.current
    var address by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    val field = remember { FocusRequester() }
    LaunchedEffect(Unit) { runCatching { field.requestFocus() } }
    fun run(work: suspend () -> Unit) { if (!busy) { busy = true; app.go { work(); busy = false } } }
    val go = { if (address.isNotBlank()) run { app.connect(address) } }
    Column(Modifier.widthIn(max = 420.dp).verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(18.dp)) {
        Logo(22, Modifier.padding(bottom = 12.dp))
        Txt(L("Где ваш кинозал?"), 30, Bold)
        Txt(L("Введите адрес своего сервера DalyCinema."), 16, color = Color.text2)
        InputField(address, { address = it }, L("Введите адрес своего сервера DalyCinema."), Modifier.focusRequester(field), hint = "cinema.example.com", limit = 300, keyboard = KeyboardType.Uri, action = ImeAction.Go, onDone = go)
        if (error != null) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) { Sign(Ic.alert, 18.dp); Txt(error, 14) }
        PlayButton(L("Подключиться"), go, wide = true, busy = busy, enabled = address.isNotBlank())
        FlowRow(horizontalArrangement = Arrangement.spacedBy(24.dp)) {
            if (onScan != null) TextButton(L("Войти по\u00A0QR-коду"), onScan)
            if (BuildConfig.DEMO_SERVER.isNotEmpty()) TextButton(L("Попробовать демо"), { run { app.tryDemo() } }, enabled = !busy)
            PolicyButton(PROJECT_POLICY)
        }
    }
}

const val PROJECT_POLICY = "https://cinema.daly.rest/privacy"

/** «Политика конфиденциальности»: страница сервера. На телевизоре браузера нет — показываем адрес и код для телефона. `look` — чем нажать: в настройках это строка */
@Composable
fun PolicyButton(url: String, look: @Composable (String, () -> Unit) -> Unit = { name, run -> TextButton(name, run, quiet = true) }) {
    val c = LocalContext.current
    var shown by remember { mutableStateOf(false) }
    val name = L("Политика конфиденциальности")
    look(name) { if (Metrics.tv) shown = true else openPage(c, url) }
    if (shown) PageCode(name, url) { shown = false }
}
/** Страница, которую открывают на другом устройстве: код для камеры и адрес */
@Composable
fun PageCode(title: String, url: String, onClose: () -> Unit) = Panel(title, onClose) {
    Row(horizontalArrangement = Arrangement.spacedBy(40.dp), verticalAlignment = Alignment.CenterVertically) {
        QrCode(url, 210.dp)
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Txt(L("Наведите камеру телефона или откройте на\u00A0любом устройстве"), 16, color = Color.text2)
            Txt(url.removePrefix("https://"), 18, Semi)
        }
    }
}

@Composable
fun QrCode(text: String, size: Dp, modifier: Modifier = Modifier) {
    val m = remember(text) { Qr.matrix(text) } ?: return
    Canvas(modifier.background(Color.White, RoundedCornerShape(14.dp)).padding(size / 14).size(size)) {
        val n = this.size.width / m.size
        for (y in m.indices) for (x in m.indices) if (m[y][x]) drawRect(Color.Black, Offset(x * n, y * n), Size(n + 0.5f, n + 0.5f))
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun LoginView(methods: AuthMethods, error: String?, onScan: (() -> Unit)?) {
    val app = LocalApp.current
    val context = LocalContext.current
    val tv = Metrics.tv
    var code by remember { mutableStateOf<DeviceStart?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var waiting by remember { mutableStateOf(false) }
    var attempt by remember { mutableIntStateOf(if (tv) 1 else 0) }
    var byName by remember { mutableStateOf(false) }
    var guest by remember { mutableStateOf(false) }
    fun page(c: DeviceStart) { app.api?.resolve(c.verifyUrl)?.let { openPage(context, it.toString()) } }

    LaunchedEffect(attempt) {
        val api = app.api ?: return@LaunchedEffect
        if (attempt == 0) return@LaunchedEffect
        problem = null
        fun expired() { code = null; if (tv) attempt++ else problem = L("Код устарел. Попробуйте ещё раз") }
        try {
            val c: DeviceStart = api.send("POST", "/api/auth/device/start", body("name" to app.deviceName, "platform" to app.platform))
            code = c
            waiting = true
            if (!tv) page(c)
            val deadline = System.currentTimeMillis() + c.expiresInMs
            while (System.currentTimeMillis() < deadline) {
                delay(maxOf(1000, c.intervalMs).toLong())
                val r: DevicePoll = try { api.send("POST", "/api/auth/device/poll", body("deviceCode" to c.deviceCode)) } catch (_: ApiError.Offline) { continue } // моргнула сеть — код ещё жив
                val token = r.token
                if (r.status == "ok" && token != null) {
                    app.go { app.signedIn(token) }
                    // Страница браузера стоит поверх: возвращаем человека в приложение
                    if (!tv) runCatching { context.startActivity(Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)) }
                    return@LaunchedEffect
                }
            }
            expired()
        } catch (e: ApiError) { if (e.isNotFound) expired() else problem = e.words } finally { waiting = false }
    }

    val others: List<Pair<String, () -> Unit>> = listOfNotNull(
        onScan?.let { L("Войти по\u00A0QR-коду") to it },
        if (methods.local == true) L("По\u00A0имени и\u00A0паролю") to { byName = true } else null,
        if (methods.demo == true) L("Попробовать демо") to { if (!guest) { guest = true; problem = null; app.go { try { app.enter("demo") } catch (e: ApiError) { problem = e.words }; guest = false } } } else null,
        L("Другой сервер") to { app.go { app.changeServer() } },
    )
    // Пульт должен откуда-то начинать; главное здесь — код, его фокус не трогает
    val first = remember { FocusRequester() }
    if (tv) LaunchedEffect(Unit) { first.requestFocus() }
    if (tv) Row(Modifier.padding(48.dp), Arrangement.spacedBy(56.dp), Alignment.CenterVertically) {
        Column(Modifier.widthIn(max = 480.dp), Arrangement.spacedBy(14.dp)) {
            Logo(20)
            Txt(L("Вход на «%@»", methods.serverName), 28, Bold)
            Txt(L("Наведите камеру телефона на код или откройте на любом устройстве"), 16, color = Color.text2)
            code?.let { c -> app.api?.resolve(c.verifyUrl)?.let { Txt("${it.host}${if (it.port in listOf(80, 443)) "" else ":${it.port}"}${it.encodedPath}", 18, Semi) } }
            Txt(code?.userCode ?: "······", 54, Bold, color = if (code == null) Color.text4 else Color.text1, digits = true)
            (problem ?: error)?.let { Txt(it, 15, color = Color.text2) }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (problem != null) PlayButton(L("Новый код"), { attempt++ }, compact = true)
                for ((n, other) in others.withIndex()) GhostButton(other.first, other.second, if (n == 0) Modifier.focusRequester(first) else Modifier, compact = true)
            }
        }
        code?.let { c -> app.api?.resolve(c.verifyUrl)?.let { QrCode(it.toString(), 210.dp) } }
    } else Column(Modifier.widthIn(max = if (LocalSpace.current.low) 520.dp else 380.dp).fillMaxSize().verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(16.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        // На боку всё должно поместиться без прокрутки
        val low = LocalSpace.current.low
        if (!low) Glyph(84.dp)
        Txt(methods.serverName, 30, Bold, align = TextAlign.Center)
        Txt(app.serverHost, 15, color = Color.text3)
        Spacer(Modifier.height(if (low) 0.dp else 90.dp))
        code?.takeIf { waiting }?.let {
            Txt(L("Подтвердите вход на сайте. Код должен совпасть:"), 14, color = Color.text2, align = TextAlign.Center)
            Txt(it.userCode, 30, Bold, digits = true)
        }
        (problem ?: error)?.let { Txt(it, 14, align = TextAlign.Center) }
        PlayButton(if (waiting) L("Открыть сайт ещё раз") else methods.oidc?.let { L("Войти через %@", it.name) } ?: L("Войти"), { val c = code; if (waiting && c != null) page(c) else attempt++ }, wide = true)
        val rows = @Composable { for ((text, run) in others) TextButton(text, run, quiet = true) }
        if (low) Row(horizontalArrangement = Arrangement.spacedBy(20.dp)) { rows() } else Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) { rows() }
    }
    if (byName) NameLogin { byName = false }
}

/** Вход по имени и паролю: для своих учётных записей сервера, без сайта и без провайдера */
@Composable
private fun NameLogin(onClose: () -> Unit) {
    val app = LocalApp.current
    val scope = rememberCoroutineScope()
    var name by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var problem by remember { mutableStateOf<String?>(null) }
    var busy by remember { mutableStateOf(false) }
    val ready = !busy && name.isNotBlank() && password.isNotEmpty()
    val start = remember { FocusRequester() }
    val go = {
        if (ready) scope.launch {
            busy = true; problem = null
            // Вошли — окно закроется вместе с экраном входа
            try { app.enter("local", body("login" to name.trim(), "password" to password)) } catch (e: ApiError) { problem = e.words }
            busy = false
        }
    }
    Panel(L("Вход"), onClose, full = true) {
        LaunchedEffect(Unit) { runCatching { start.requestFocus() } }
        Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
            InputField(name, { name = it }, L("Имя"), Modifier.focusRequester(start), action = ImeAction.Next, keyboard = KeyboardType.Email)
            InputField(password, { password = it }, L("Пароль"), limit = 300, secret = true, action = ImeAction.Go, onDone = { go() })
            problem?.let { Txt(it, 14) }
            PlayButton(L("Войти"), { go() }, wide = true, enabled = ready || busy, busy = busy)
        }
    }
}
