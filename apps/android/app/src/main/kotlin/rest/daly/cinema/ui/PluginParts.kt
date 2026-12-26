package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.TitleModel
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Episode
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.NoticeKind
import rest.daly.cinema.core.PluginAction
import rest.daly.cinema.core.PluginDone
import rest.daly.cinema.core.PluginSection
import rest.daly.cinema.core.body

/** Значок плагина; symbol — знак, пока картинки нет. SVG сервер отдаёт готовой картинкой; прежний так не умеет — тогда остаётся знак */
@Composable
fun PluginIcon(icon: String?, size: Dp = 32.dp, symbol: Int = Ic.plugin) {
    val api = LocalApp.current.api
    val url = remember(icon, api?.base) { icon?.takeIf { !it.startsWith("data:image/svg") }?.let { if (it.startsWith("data:")) it else api?.icon(it) } }
    var shown by remember(url) { mutableStateOf(false) }
    // Подложка своя, поэтому в фокусе пульта значок цвета не меняет
    Box(Modifier.size(size).clip(RoundedCornerShape(size * 0.22f)).background(Color.ink3), Alignment.Center) {
        if (!shown) Sign(symbol, size * 0.5f, color = Color.text2)
        if (url != null) AsyncImage(url, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit, onSuccess = { shown = true })
    }
}

/** `PluginAction.symbol` называет значки по-яблочному */
fun pluginSign(icon: String?): Int = when (PluginAction.symbol(icon)) {
    "arrow.clockwise" -> Ic.refresh
    "arrow.up.right" -> Ic.external
    "arrow.down.circle" -> Ic.download
    "star" -> Ic.star
    "bell" -> Ic.bell
    "trash" -> Ic.trash
    else -> Ic.plugin
}
/** Страница своего сервера или https: ни `tel:`, ни других приложений */
fun AppModel.safeLink(s: String): HttpUrl? {
    if (s.startsWith("/")) return if (s.startsWith("//") || s.startsWith("/\\")) null else api?.resolve(s)
    val base = api?.base
    // Домашний сервер бывает и без сертификата — свои страницы у него настоящие
    return s.toHttpUrlOrNull()?.takeIf { it.isHttps || base != null && it.host == base.host && it.port == base.port }
}

/** Дела плагинов для тайтла: пункты меню готовятся, как только страница загрузилась. `items` — в «Ещё», `episodeItem` — в меню серии */
class PluginActions {
    private var all by mutableStateOf<List<PluginAction>>(emptyList())
    /** У серий плагинам тоже есть что предложить */
    private var forEpisodes by mutableStateOf(false)
    internal var asking by mutableStateOf<PluginAction?>(null)
    internal var link by mutableStateOf<Pair<String, HttpUrl>?>(null)
    /** Серия, для которой спросили отдельно, и что ей предложили */
    internal var episode by mutableStateOf<Episode?>(null)
    internal var choices by mutableStateOf<List<PluginAction>>(emptyList())
    /** Серия, к которой относится начатое дело */
    private var target: String? = null
    private var busy = false
    private var app: AppModel? = null
    private var model: TitleModel? = null

    fun items(): List<Item> = all.map { a -> Item(a.label, pluginSign(a.icon)) { start(a) } }
    fun episodeItem(e: Episode): Item? = if (forEpisodes) Item(L("Плагины…"), Ic.plugin) { app?.let { app -> app.go { open(app, e) } } } else null

    // Плагин не ответил или сервер старше — меню просто короче
    private suspend fun ask(app: AppModel, episode: String?): List<PluginAction> = try { app.api?.get("/api/plugins/actions", "title" to model?.id, "episode" to episode) ?: emptyList() } catch (_: ApiError) { emptyList() }
    internal suspend fun prepare(app: AppModel, model: TitleModel, episode: String?) {
        this.app = app; this.model = model
        coroutineScope {
            val own = async { ask(app, null) }
            val theirs = async { if (episode == null) emptyList() else ask(app, episode) }
            all = own.await(); forEpisodes = theirs.await().isNotEmpty()
        }
    }
    private suspend fun open(app: AppModel, e: Episode) {
        val found = ask(app, e.id)
        if (found.isEmpty()) return app.say(L("Для этой серии плагинам предложить нечего"))
        choices = found; episode = e
    }
    internal fun start(a: PluginAction, episode: String? = null) { target = episode; if (a.confirm != null) asking = a else run(a) }
    internal fun run(a: PluginAction) {
        val app = app ?: return; val model = model ?: return
        if (busy) return
        busy = true
        app.go {
            try {
                val r: PluginDone? = app.api?.send("POST", "/api/plugins/${a.pluginId}/actions/${a.key}", body("titleId" to model.id, "episodeId" to target), timeout = Api.PATIENT)
                val text = r?.message ?: L("«%@»: готово", a.label)
                val url = r?.link?.let(app::safeLink)
                if (url != null) link = text to url else app.say(text)
                if (r?.refresh == true) model.load(app)
            } catch (e: ApiError) { app.handle(e) } finally { busy = false }
        }
    }
}

/** Загружает пункты и показывает вопросы и окна начатого дела */
@Composable
fun PluginAsks(actions: PluginActions, model: TitleModel) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val context = LocalContext.current
    val title = model.value?.id
    // Серии приезжают после страницы: любой из них хватит, чтобы узнать, есть ли что предложить
    val some = model.value?.rest?.target?.episodeId ?: model.season?.let { model.episodes[it]?.firstOrNull()?.id }
    LaunchedEffect(title, some == null) { if (title != null) actions.prepare(app, model, some) }
    actions.asking?.let { a -> Ask(a.confirm.orEmpty(), { actions.asking = null }, answers = listOf(Item(a.label, danger = a.icon == "trash") { actions.run(a) })) }
    actions.episode?.let { e -> Panel(Format.heading(app.safe(e)), { actions.episode = null }) { Items(actions.choices.map { a -> Item(a.label, pluginSign(a.icon)) { actions.start(a, e.id) } }, { actions.episode = null }, first = Metrics.tv) } }
    actions.link?.let { (text, url) ->
        val own = if (url.host == app.api?.base?.host) app.route(url.encodedPath, NoticeKind.unknown) else null
        // На телевизоре чужой сайт открыть нечем: показываем код для телефона
        if (own == null && Metrics.tv) PageCode(text, url.toString()) { actions.link = null }
        else Ask(text, { actions.link = null }, url.host, listOf(Item(L("Открыть")) { if (own != null) open(own) else openPage(context, url.toString()) }))
    }
}

/** Блоки плагинов на странице тайтла: страница их не ждёт, а нечего показать — раздела нет */
@Composable
fun PluginSections(titleId: String) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val model = keep(titleId) { SectionsModel() }
    LaunchedEffect(titleId) { if (titleId.isNotEmpty()) model.load(app, titleId) }
    if (model.list.isEmpty()) return
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(40.dp)) {
        for (p in model.list) Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Row(Modifier.padding(horizontal = Metrics.pad), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                PluginIcon(p.icon)
                Txt(p.title, 20, Semi, Modifier.semantics { heading() }, color = Color.text1)
            }
            PluginBlocks(p.blocks, go = { open(Route.Plugin(p.pluginId, p.plugin, it)) })
        }
    }
}
private class SectionsModel {
    var list by mutableStateOf<List<PluginSection>>(emptyList())
    suspend fun load(app: AppModel, id: String) { try { app.api?.get<List<PluginSection>>("/api/plugins/sections", "title" to id, timeout = Api.PATIENT)?.let { list = it } } catch (_: ApiError) {} }
}
