package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import rest.daly.cinema.BuildConfig
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.AppUpdate
import rest.daly.cinema.app.Loadable
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.RecapAsk
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.SettingsPart
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Device
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Lang
import rest.daly.cinema.core.ListExport
import rest.daly.cinema.core.Me
import rest.daly.cinema.core.Quality
import rest.daly.cinema.core.SkipMode
import rest.daly.cinema.core.SubtitleMode
import rest.daly.cinema.core.UserSettings
import rest.daly.cinema.core.body

private class SettingsModel {
    /** Есть ли плагины, где человеку есть что настроить; прежний сервер о них не знает — строки просто нет */
    var plugins by mutableStateOf(false)
    suspend fun load(app: AppModel) { try { app.api?.let { plugins = !MyPlugins.load(it).isEmpty } } catch (_: ApiError) {} }
}

/** Короткий список разделов: внутри раздела — только его строки */
@Composable
fun SettingsScreen() {
    val app = LocalApp.current
    val open = LocalOpen.current
    val me = app.me ?: return
    val model = keep { SettingsModel() }
    LaunchedEffect(Unit) { model.load(app) }
    LaunchedEffect(app.revision) { app.shelves.refresh(app) }
    Screen(L("Настройки"), column = Metrics.column) {
        item("me") { Column {
            // Не своей строкой списка: вставленную над первой список спрятал бы за верхним краем
            app.updates.found?.let { UpdateRow(app.updates, it.version) }
            Press({ open(Route.Part(SettingsPart.Account)) }, Modifier.fillMaxWidth(), label = L("Аккаунт: %@", me.name)) {
                Row(Modifier.fillMaxWidth().heightIn(min = 72.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(14.dp), Alignment.CenterVertically) {
                    Avatar(me.name, me.avatarUrl, 48.dp)
                    Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) { Txt(me.name, 17, Semi, lines = 2); Txt(app.serverHost, 13, alpha = 0.6f, lines = 1) }
                    Sign(Ic.right, 14.dp, alpha = 0.4f)
                }
            }
        } }
        item("watch") {
            Column(Modifier.padding(top = 20.dp)) {
                PartRow(SettingsPart.Watching, Ic.playCircle)
                PartRow(SettingsPart.Sound, Ic.captions)
                if (Metrics.quest) PartRow(SettingsPart.Hall, hallIcon)
                if (Metrics.tv) FormRow(L("Уведомления"), { open(Route.Notices) }, Ic.bell, note = app.inbox.unread.takeIf { it > 0 }?.toString())
                else FormRow(L("Уведомления"), { open(Route.Push) }, Ic.bell, note = if (app.push.on) null else L("Выключены"))
                if (!Metrics.tv && (me.offline == true || app.downloads.items.isNotEmpty()))
                    FormRow(L("Загрузки"), { open(Route.Downloads) }, Ic.download, note = app.downloads.usedBytes.takeIf { it > 0 }?.let(Format::size))
                PartRow(SettingsPart.Devices, Ic.devices)
            }
        }
        item("own") {
            Column(Modifier.padding(top = 28.dp)) {
                FormRow(L("Друзья"), { open(Route.Friends) }, Ic.people)
                if (me.usesRequests) FormRow(L("Заявки"), { open(Route.Requests) }, Ic.hand, note = app.inbox.pending.takeIf { it > 0 }?.toString())
                if (!Metrics.tv) app.shelves.list?.let { own -> FormRow(L("Мои полки"), { open(Route.Shelves) }, Ic.bookmark, note = own.size.takeIf { it > 0 }?.toString()) }
                if (model.plugins || me.ownPlugins == true) FormRow(L("Плагины"), { open(Route.Plugins) }, Ic.plugin)
            }
        }
    }
}
/** Вышла новая версия: одна строка, и весь ход — в ней же */
@Composable
private fun UpdateRow(u: AppUpdate, version: String) {
    val s = u.stage
    val closed = s == AppUpdate.Stage.Closed
    val note = when (s) {
        AppUpdate.Stage.Idle -> null
        AppUpdate.Stage.Closed -> L("Разрешите DalyCinema устанавливать приложения и\u00A0вернитесь сюда")
        is AppUpdate.Stage.Busy -> L("Скачиваем…")
        is AppUpdate.Stage.Failed -> s.why
    }
    Column(Modifier.padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp)) {
        Row(Modifier.fillMaxWidth().heightIn(min = 54.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) { Txt(L("Вышла версия %@", version), 16); if (note != null) Txt(note, 13, alpha = 0.6f) }
            // Кнопка одна на все случаи: сменись она другой, пульт потерял бы фокус
            GhostButton(if (closed) L("Открыть настройки") else L("Обновить"), { if (closed) u.allow() else u.run() }, compact = true, busy = s is AppUpdate.Stage.Busy)
        }
        if (s is AppUpdate.Stage.Busy) ProgressLine(s.part)
    }
}
@Composable
private fun PartRow(p: SettingsPart, icon: Int) { val open = LocalOpen.current; FormRow(L(p.key), { open(Route.Part(p)) }, icon) }

private class PartModel {
    val devices = Loader<List<Device>>()
    /** За какие годы есть «Итоги года» */
    var years by mutableStateOf<List<Int>>(emptyList())
    /** Прежний сервер переносить списки не умеет — строки просто нет */
    var lists by mutableStateOf(false)

    suspend fun load(app: AppModel, part: SettingsPart) {
        if (part == SettingsPart.Devices) return devices.load(app) { it.get("/api/me/devices") }
        if (part != SettingsPart.Account) return
        val api = app.api ?: return
        try { years = api.get("/api/recap/years") } catch (_: ApiError) {}
        if (!Metrics.tv) try { api.get<ListExport>("/api/lists/export"); lists = true } catch (_: ApiError) {}
    }
    suspend fun revoke(app: AppModel, d: Device) = try {
        app.api?.call("DELETE", "/api/me/devices/${d.id}")
        devices.mutate { all -> all.filter { it.id != d.id } }
    } catch (e: ApiError) { app.handle(e) }
}

@Composable
fun SettingsPartScreen(part: SettingsPart) {
    val app = LocalApp.current
    val me = app.me ?: return
    val model = keep { PartModel() }
    LaunchedEffect(part) { model.load(app, part) }
    Screen(L(part.key), column = Metrics.column) {
        when (part) {
            SettingsPart.Watching -> watching(app, me.settings)
            SettingsPart.Sound -> sound(app, me.settings)
            SettingsPart.Hall -> hall(app)
            SettingsPart.Devices -> machines(app, me, model)
            SettingsPart.Account -> account(app, me, model)
        }
    }
}

private fun AppModel.change(vararg b: Pair<String, Any?>) = updateSettings(body(*b))

private fun LazyListScope.watching(app: AppModel, s: UserSettings) {
    item { Toggle(L("Следующая серия сама"), s.autoplayNext) { app.change("autoplayNext" to it) } }
    item { Toggle(L("Без спойлеров"), s.noSpoilers ?: false, L("Прячем кадр и\u00A0описание серий, до которых вы ещё не дошли")) { app.change("noSpoilers" to it) } }
    item { Pick(L("Качество"), s.quality, Quality.entries.map { it to Format.quality(it) }) { app.change("quality" to it.rawValue) } }
    item { FormHead(L("Пропуск")) }
    fun skip(name: String, key: String, now: SkipMode) = item {
        Pick(name, now, listOf(SkipMode.ask to L("Спрашивать"), SkipMode.auto to L("Пропускать"), SkipMode.never to L("Не предлагать"))) { app.change("skip" to mapOf(key to it.name)) }
    }
    skip(L("Пересказ"), "recap", s.skip.recap)
    skip(L("Опенинг"), "opening", s.skip.opening)
    skip(L("Эндинг"), "ending", s.skip.ending)
    skip(L("Титры фильма"), "credits", s.skip.credits)
}

private fun LazyListScope.sound(app: AppModel, s: UserSettings) {
    val langs = listOf("orig" to L("Язык оригинала"), "ru" to L("Русский"), "uk" to L("Украинский"), "en" to L("Английский"), "de" to L("Немецкий"), "ja" to L("Японский"))
    item { Pick(L("Язык озвучки"), s.audioLangs.firstOrNull() ?: "ru", langs) { v -> app.change("audioLangs" to listOf(v) + s.audioLangs.filter { it != v }) } }
    item { val open = LocalOpen.current; FormRow(L("Любимая озвучка"), { open(Route.Studios) }, note = s.audioStudios.size.takeIf { it > 0 }?.toString()) }
    item {
        Pick(L("Субтитры"), s.subtitleMode, listOf(SubtitleMode.off to L("Выключены"), SubtitleMode.forced to L("Только надписи и песни"), SubtitleMode.auto to L("Когда нет нужной озвучки"), SubtitleMode.always to L("Всегда"))) {
            app.change("subtitleMode" to it.name)
        }
    }
    item { Pick(L("Язык субтитров"), s.subtitleLang ?: "ru", langs.drop(1)) { app.change("subtitleLang" to it) } }
}

private fun LazyListScope.machines(app: AppModel, me: Me, model: PartModel) {
    if (me.canOwnAgent) item { val open = LocalOpen.current; FormRow(L("Мои компьютеры"), { open(Route.Computers) }) }
    item { FormHead(L("Где вы вошли")) }
    val list = model.devices.value ?: return item { Loadable(model.devices, { app.go { model.load(app, SettingsPart.Devices) } }) {} }
    items(list, { it.id }) { d ->
        FactRow(d.name, if (d.current) L("Это устройство") else L("Было на связи %@", Format.ago(d.lastSeenAt)), read = d.current) {
            if (!d.current) TextButton(L("Отключить"), { app.go { model.revoke(app, d) } }, quiet = true)
        }
    }
}

private fun LazyListScope.account(app: AppModel, me: Me, model: PartModel) {
    item { FactRow(L("Имя"), value = me.name) }
    me.email?.let { item { FactRow(L("Почта"), value = it) } }
    item { FactRow(L("Сервер"), value = app.serverHost) }
    item { Pick(L("Язык приложения"), app.chosenLang ?: "", listOf("" to L("Автоматически")) + app.langs.map { it to Lang.name(it) }) { app.speak(it.ifEmpty { null }) } }
    item { Spacer(Modifier.height(28.dp)) }
    if (model.years.isNotEmpty()) item { Years(app, model.years) }
    if (model.lists) item { val open = LocalOpen.current; FormRow(L("Импорт и\u00A0экспорт"), { open(Route.Lists) }) }
    if (me.safety == true) item { val open = LocalOpen.current; FormRow(L("Заблокированные"), { open(Route.Blocked) }) }
    if (me.problems != null) item { val open = LocalOpen.current; FormRow(L("Сообщить о\u00A0проблеме"), { open(Route.Problem) }) }
    if (me.problems == "developers") item {
        Toggle(L("Отправлять сообщения разработчикам"), me.settings.shareProblems ?: true, if (me.errors == true) L("Без имён, адресов и\u00A0названий. Сюда входят и\u00A0ошибки приложения. Выключите, и\u00A0разработчики ничего не\u00A0получат.") else L("Выключите, и\u00A0сообщения о\u00A0проблемах увидит только администратор сервера.")) { app.updateSettings(body("shareProblems" to it)) }
    }
    // Прежний сервер своей страницы не имеет
    item { PolicyButton(if (me.canDelete == null) PROJECT_POLICY else app.api?.resolve("/privacy")?.toString() ?: PROJECT_POLICY) { name, run -> FormRow(name, run) } }
    item { FactRow(L("Версия"), value = BuildConfig.VERSION_NAME) }
    item { Spacer(Modifier.height(28.dp)) }
    item { Leaving(app, me) }
}
@Composable
private fun Years(app: AppModel, years: List<Int>) {
    var choosing by remember { mutableStateOf(false) }
    Box {
        FormRow(L("Итоги года"), { if (years.size == 1) app.recapping = RecapAsk(years[0]) else choosing = true }, note = years.singleOrNull()?.toString())
        Box(Modifier.align(Alignment.BottomEnd)) { Menu(choosing, { choosing = false }, years.map { y -> Item("$y") { app.recapping = RecapAsk(y) } }, L("Итоги года")) }
    }
}
@Composable
private fun Leaving(app: AppModel, me: Me) {
    var exit by remember { mutableStateOf(false) }
    var delete by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val kept = !Metrics.tv && app.downloads.items.isNotEmpty()
    Column {
        FormRow(L("Выйти"), { exit = true }, arrow = false, danger = true)
        if (me.canDelete == true) FormRow(L("Удалить аккаунт"), { delete = true }, arrow = false, danger = true, enabled = !deleting)
    }
    if (exit) Ask(
        L("Выйти на этом устройстве?"), { exit = false }, if (kept) L("Скачанное на\u00A0это устройство удалится.") else null,
        listOf(Item(L("Выйти"), danger = true) { app.go { app.signOut() } }, Item(L("Сменить сервер")) { app.go { app.changeServer() } }),
    )
    if (delete) Ask(
        L("Удалить аккаунт?"), { delete = false },
        L("Сотрутся просмотры, списки, оценки, друзья и\u00A0сообщения на\u00A0«%@»%@. Вернуть их нельзя.", app.serverHost, if (kept) L(", а\u00A0с\u00A0этого устройства\u00A0— скачанное") else ""),
        listOf(Item(L("Удалить"), danger = true) { deleting = true; app.go { app.deleteAccount(); deleting = false } }),
    )
}

/**
 * Строка, которую только читают: название, пояснение, значение, действие справа. На телевизоре её всё равно можно
 * навести — иначе пульт не долистает; `read = false`, когда наводить есть на что внутри.
 */
@Composable
fun FactRow(name: String, sub: String? = null, value: String? = null, icon: Int? = null, faint: Boolean = false, read: Boolean = true, trailing: (@Composable () -> Unit)? = null) = Column {
    Row(
        (if (read) Modifier.readable() else Modifier).fillMaxWidth().heightIn(min = 54.dp).padding(horizontal = if (Metrics.tv) 16.dp else 0.dp, vertical = 8.dp).semantics(mergeDescendants = trailing == null) {},
        Arrangement.spacedBy(16.dp), Alignment.CenterVertically,
    ) {
        if (icon != null) Sign(icon, 22.dp, alpha = if (faint) 0.3f else 0.6f)
        Column(if (value == null) Modifier.weight(1f) else Modifier, Arrangement.spacedBy(2.dp)) { Txt(name, 16); if (sub != null) Txt(sub, 13, alpha = 0.6f) }
        if (value != null) Txt(value, 15, modifier = Modifier.weight(1f), alpha = 0.72f, align = TextAlign.End, lines = 2)
        trailing?.invoke()
    }
    if (!Metrics.tv) Hair(Modifier.padding(start = if (icon != null) 38.dp else 0.dp))
}

/** Пульт листает по фокусу: до того, что только читают, он иначе не дойдёт */
@Composable
fun Modifier.readable(out: Dp = 0.dp): Modifier {
    if (!Metrics.tv) return this
    var on by remember { mutableStateOf(false) }
    return onFocusChanged { on = it.isFocused }.drawBehind {
        if (on) { val o = out.toPx(); drawRoundRect(Color.fill2, Offset(-o, -o), Size(size.width + o * 2, size.height + o * 2), CornerRadius(10.dp.toPx())) }
    }.focusable()
}
