package rest.daly.cinema.core

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.Response

/** Не записалось на само устройство. `full` — кончилось место */
class DiskError(val full: Boolean, cause: Throwable) : Exception(cause)

/** Метка файла на сервере, чью половину мы держим: рядом с ней и лежит */
private fun mark(of: File) = File("${of.path}.mark")

/**
 * Большой файл прямо на диск. Прерванное продолжается с места, если на сервере всё тот же файл, иначе начинается сначала.
 * `moved` зовут из фоновой нити: сколько уже есть и сколько всего (0 — неизвестно)
 */
suspend fun Api.fetch(path: String, to: File, moved: (Long, Long) -> Unit): Unit = coroutineScope {
    val known = mark(to)
    val have = if (known.exists()) to.length() else 0
    // Сжатый ответ не продолжить с места: просим как есть
    val r = request("GET", path).newBuilder().header("Accept", "*/*").header("Accept-Encoding", "identity")
        .apply { if (have > 0) { header("Range", "bytes=$have-"); header("If-Range", known.readText()) } }.build()
    val call = http.newBuilder().readTimeout(Api.PATIENT, TimeUnit.MILLISECONDS).build().newCall(r)
    // Чтение само об отмене не узнает: рвём соединение
    val watch = launch(start = CoroutineStart.UNDISPATCHED) { try { awaitCancellation() } finally { call.cancel() } }
    try {
        withContext(Dispatchers.IO) { call.execute().use { save(it, path, to, known, have, moved) } }
    } catch (e: IOException) { ensureActive(); throw offline(e) } finally { watch.cancel() }
}

private fun save(a: Response, path: String, to: File, known: File, have: Long, moved: (Long, Long) -> Unit) {
    // Всё уже здесь: прошлый раз прервался на последнем шаге
    if (a.code == 416 && a.header("Content-Range") == "bytes */$have") return moved(have, have)
    if (a.code == 416) { known.delete(); throw ApiError.Offline(L("Не удалось связаться с сервером")) }
    if (!a.isSuccessful) throw refusal(a.code, path, a.body.bytes())
    val more = a.code == 206
    if (more && a.header("Content-Range")?.startsWith("bytes $have-") != true) { known.delete(); throw ApiError.BadResponse() }
    val from = if (more) have else 0
    val all = a.body.contentLength().let { if (it >= 0) from + it else 0 }
    disk {
        if (!more) known.delete()
        FileOutputStream(to, more)
    }.use { out ->
        // Слабая метка для докачки не годится
        val tag = a.header("ETag")?.takeIf { !it.startsWith("W/") } ?: a.header("Last-Modified")
        if (!more && tag != null) disk { known.writeText(tag) }
        val part = ByteArray(1 shl 17)
        val s = a.body.byteStream()
        var n = from
        while (true) {
            val k = s.read(part)
            if (k < 0) break
            disk { out.write(part, 0, k) }
            n += k
            moved(n, all)
        }
        disk { out.fd.sync() }
    }
}
private inline fun <T> disk(work: () -> T): T = try { work() } catch (e: IOException) { throw DiskError("ENOSPC" in e.message.orEmpty() || "No space" in e.message.orEmpty(), e) }
/** Файл собран: метка больше не нужна */
fun File.forgetMark() { mark(this).delete() }
