package rest.daly.cinema.app

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.jsonObject
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Crash
import rest.daly.cinema.core.Wire
import java.io.File

/** Сбой записывается на устройстве и уходит своему серверу при следующем запуске — если это включил администратор и не выключил человек */
class Crashes(context: Context) {
    private val file = File(context.filesDir, "crash.json")

    fun watch() {
        val before = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { t, e ->
            // Приложение и так закрывается: второй сбой здесь только спрятал бы первый
            runCatching { file.writeText(Wire.json.encodeToString(Crash.of(e, About.version, About.system))) }
            before?.uncaughtException(t, e)
        }
    }

    suspend fun send(app: AppModel) {
        val api = app.api ?: return
        val me = app.me ?: return
        val crash = withContext(Dispatchers.IO) { runCatching { file.readText() }.getOrNull().also { file.delete() } } ?: return
        if (me.errors != true || app.settings?.shareProblems == false) return
        val body = runCatching { Wire.json.encodeToJsonElement(Wire.json.decodeFromString<Crash>(crash)).jsonObject }.getOrNull() ?: return
        try { api.call("POST", "/api/errors", body) } catch (_: ApiError) {}
    }
}

/** Приложение и система — для сообщения о проблеме */
object About {
    val version: String get() = rest.daly.cinema.BuildConfig.VERSION_NAME + rest.daly.cinema.BuildConfig.BUILD.let { if (it > 0) " ($it)" else "" }
    val system: String get() = "Android ${android.os.Build.VERSION.RELEASE}"
}
