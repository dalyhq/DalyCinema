package rest.daly.cinema.ui

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import java.io.IOException
import java.time.LocalDate
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.words
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Features
import rest.daly.cinema.core.L
import rest.daly.cinema.core.ListExport
import rest.daly.cinema.core.ListImport
import rest.daly.cinema.core.ListKind
import rest.daly.cinema.core.body
import rest.daly.cinema.core.sentence

/** Файл, который выбрал человек: имя и содержимое. null — не прочитался; больше `most` не читаем */
class Picked(val name: String, val data: ByteArray?, val big: Boolean)
suspend fun Context.pick(uri: Uri, most: Int): Picked = withContext(Dispatchers.IO) {
    val name = runCatching { contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null } }.getOrNull() ?: uri.lastPathSegment.orEmpty()
    // Размер провайдер называет не всегда, поэтому считаем сами и на лишнем останавливаемся
    val data = runCatching {
        contentResolver.openInputStream(uri)?.use { s ->
            val out = java.io.ByteArrayOutputStream()
            val part = ByteArray(64 shl 10)
            while (out.size() <= most) { val n = s.read(part); if (n < 0) break; out.write(part, 0, n) }
            out.toByteArray()
        }
    }.getOrNull()
    Picked(name, data, data != null && data.size > most)
}

private class ListsModel {
    var counts by mutableStateOf<ListExport?>(null)
    var job by mutableStateOf<ListImport?>(null)
    var loaded by mutableStateOf(false)
    var name by mutableStateOf("")
    var busy by mutableStateOf(false)
    var problem by mutableStateOf<String?>(null)
    var missing by mutableStateOf(false)

    private fun run(app: AppModel, work: suspend (Api) -> Unit) {
        val api = app.api ?: return
        if (busy) return
        busy = true; problem = null
        app.go { try { work(api) } catch (e: ApiError.Unauthorized) { app.handle(e) } catch (e: ApiError) { problem = e.words } finally { busy = false } }
    }
    fun act(app: AppModel, work: suspend (Api) -> Unit) = run(app) { work(it); job = it.get("/api/lists/import") }

    suspend fun load(app: AppModel) {
        val api = app.api ?: return
        problem = null
        try { counts = api.get("/api/lists/export"); job = api.get("/api/lists/import") } catch (e: ApiError.Unauthorized) { app.handle(e) } catch (e: ApiError) { problem = e.words }
        loaded = true
    }
    /** Один неудачный вопрос хода не прерывает: спросим снова */
    suspend fun reload(app: AppModel) {
        val api = app.api ?: return
        val was = job?.state
        job = try { api.get<ListImport?>("/api/lists/import") } catch (_: ApiError) { return }
        if (job?.state != ListImport.State.done || was == ListImport.State.done) return
        app.touch()
        try { counts = api.get("/api/lists/export") } catch (_: ApiError) {}
    }

    fun find(app: AppModel) { val who = name.trim(); if (who.isNotEmpty()) act(app) { it.call("POST", "/api/lists/import", body("name" to who)) } }
    fun send(app: AppModel, uri: Uri) {
        app.go {
            val f = app.context.pick(uri, MOST)
            if (f.data == null) problem = L("Файл не\u00A0прочитался")
            else if (f.big) problem = L("Файл списка — не\u00A0больше 10\u00A0МБ")
            else act(app) { it.raw("POST", "/api/lists/import/file", listOf("name" to f.name), file = f.data, timeout = Api.PATIENT) }
        }
    }
    /** Сначала спросили, куда, потом скачали: не вышло — пустого файла не остаётся */
    fun save(app: AppModel, k: ListKind, to: Uri) = run(app) { api ->
        val files = app.context.contentResolver
        try {
            val data = api.data("/api/lists/export/${k.name}")
            withContext(Dispatchers.IO) { (files.openOutputStream(to, "wt") ?: throw IOException()).use { it.write(data) } }
            app.say(L("Сохранили"))
        } catch (e: Exception) {
            withContext(Dispatchers.IO) { runCatching { DocumentsContract.deleteDocument(files, to) } }
            if (e is ApiError) throw e
            problem = L("Не удалось сохранить файл")
        }
    }
    companion object { /** Файл списка на сервере не больше */ const val MOST = 10 shl 20 }
}
private val ListKind.type get() = when (this) { ListKind.json -> "application/json"; ListKind.mal -> "text/xml"; else -> "text/csv" }
private val ListKind.extension get() = when (this) { ListKind.json -> "json"; ListKind.mal -> "xml"; else -> "csv" }

/**
 * Списки человека туда и обратно: файл других сервисов или прежнего сервера — сюда, своё — в файл.
 * Читает и переносит сервер, поэтому экран можно закрыть.
 */
@Composable
fun ListsScreen() {
    val app = LocalApp.current
    val model = keep { ListsModel() }
    var kind by rememberSaveable { mutableStateOf(ListKind.json) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { if (it != null) model.send(app, it) }
    val saver = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r -> r.data?.data?.let { model.save(app, kind, it) } }
    // Окна выбора файла может и не быть вовсе
    fun system(open: () -> Unit) { try { open() } catch (_: android.content.ActivityNotFoundException) { model.problem = L("Не\u00A0получилось") } }
    LaunchedEffect(Unit) { model.load(app) }
    // Пока сервер занят, спрашиваем, как дела
    LaunchedEffect(model.job?.going) { while (model.job?.going == true) { delay(1200); model.reload(app) } }
    Screen(L("Импорт и экспорт"), column = Metrics.column) {
        val job = model.job
        if (!model.loaded) item { LoadingView() }
        else if (job != null) progress(app, model, job)
        else if (model.counts == null) item { FailView(model.problem.orEmpty()) { model.loaded = false; app.go { model.load(app) } } }
        else choose(app, model, { system { picker.launch(arrayOf("*/*")) } }) { k ->
            kind = k
            system { saver.launch(Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(k.type).putExtra(Intent.EXTRA_TITLE, "${k.file}-${LocalDate.now()}.${k.extension}")) }
        }
    }
}

private fun LazyListScope.choose(app: AppModel, model: ListsModel, pick: () -> Unit, save: (ListKind) -> Unit) {
    item { FormHead(L("Импорт")) }
    item { FormRow(L("Выбрать файл"), pick, sub = L("DalyCinema, Letterboxd, IMDb, MyAnimeList или\u00A0Shikimori")) }
    if (app.me?.has(Features::catalogs) != false) item {
        InputField(
            model.name, { model.name = it }, L("Имя на\u00A0AniList"), Modifier.padding(top = 16.dp), hint = L("Или имя на\u00A0AniList"), capital = KeyboardCapitalization.None, action = ImeAction.Search,
            trailing = { TextButton(L("Найти"), { model.find(app) }, enabled = model.name.isNotBlank()) },
        ) { model.find(app) }
    }
    model.problem?.let { item { Problem(it) } }
    val counts = model.counts ?: return
    item { FormHead(L("Экспорт")) }
    items(ListKind.entries) { k ->
        val n = counts[k]
        FormRow(k.title, { save(k) }, note = if (n > 0) "$n" else L("пусто"), sub = k.note, arrow = false, enabled = n > 0, trailing = if (n > 0) ({ Sign(Ic.download, 18.dp, alpha = 0.6f) }) else null)
    }
}
/** Что не вышло — рядом с тем, что нажимали */
@Composable
fun Problem(text: String, modifier: Modifier = Modifier) = Txt(text, 14, modifier = modifier.fillMaxWidth().padding(vertical = 12.dp), color = Color.danger)

private fun LazyListScope.progress(app: AppModel, model: ListsModel, j: ListImport) {
    val big = @Composable { s: String -> Txt(s, 20, Semi, Modifier.padding(vertical = 12.dp)) }
    val note = @Composable { s: String -> Txt(s, 14, modifier = Modifier.padding(vertical = 6.dp), color = Color.text3) }
    item { FormHead(j.from) }
    when (j.state) {
        ListImport.State.reading, ListImport.State.running, ListImport.State.unknown -> item {
            Column(Modifier.padding(vertical = 12.dp), Arrangement.spacedBy(12.dp)) {
                Txt(if (j.state == ListImport.State.running) L("Переносим") else L("Читаем список и\u00A0ищем тайтлы"), 20, Semi)
                ProgressLine(j.share)
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Txt(L("Экран можно закрыть, мы\u00A0продолжим."), 14, modifier = Modifier.weight(1f), color = Color.text3)
                    if (j.total > 0) Txt(L("%@ из\u00A0%@", j.done, j.total), 14, color = Color.text3, digits = true)
                }
            }
        }
        ListImport.State.failed -> item { Problem((j.error ?: L("Не\u00A0получилось")).sentence) }
        ListImport.State.ready -> {
            item { big(if (j.same) L("Всё это у\u00A0вас уже есть") else L("Нашли тайтлов: %@", j.total)) }
            if (!j.same) {
                items(j.found) { FactRow(it.name, value = "${it.count}") }
                if (j.known > 0) item { note(L("Уже есть у\u00A0вас: %@. Их импорт не\u00A0изменит.", j.known)) }
            }
        }
        ListImport.State.done -> item {
            Column {
                big(L("Перенесли тайтлов: %@", j.result?.moved ?: 0))
                j.result?.kept?.takeIf { it > 0 }?.let { note(L("Оставили как у\u00A0вас: %@", it)) }
                j.result?.lost?.takeIf { it > 0 }?.let { note(L("Просмотров серий, которых здесь нет: %@", it)) }
            }
        }
    }
    if ((j.state == ListImport.State.ready || j.state == ListImport.State.done) && j.missing.isNotEmpty()) {
        item { FormRow(L("Не\u00A0нашли: %@", j.missing.size), { model.missing = !model.missing }, arrow = false, trailing = { Sign(if (model.missing) Ic.up else Ic.down, 14.dp, alpha = 0.4f) }) }
        if (model.missing) items(j.missing) { Txt(it, 14, modifier = Modifier.readable().fillMaxWidth().padding(vertical = 8.dp), color = Color.text2) }
    }
    model.problem?.let { item { Problem(it) } }
    item {
        Column(Modifier.padding(top = 20.dp), Arrangement.spacedBy(4.dp)) {
            if (j.state == ListImport.State.ready && !j.same && j.total > 0) PlayButton(L("Перенести"), { model.act(app) { it.call("POST", "/api/lists/import/start") } }, wide = true, enabled = !model.busy)
            TextButton(if (j.going) L("Остановить") else L("Другой список"), { model.missing = false; model.act(app) { it.call("DELETE", "/api/lists/import") } }, Modifier.fillMaxWidth(), quiet = true, enabled = !model.busy)
        }
    }
}
