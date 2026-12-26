package rest.daly.cinema.app

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageInstaller.SessionParams
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.IntentCompat
import androidx.core.content.edit
import androidx.core.content.pm.PackageInfoCompat
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.withContext
import rest.daly.cinema.App
import rest.daly.cinema.BuildConfig
import rest.daly.cinema.core.*
import rest.daly.cinema.ui.Metrics

/**
 * Новая версия приложения со своего сервера. Спрашиваем тихо; пока новой нет или что-то не вышло — человек об этом не знает.
 * Скачивает и сверяет само приложение, ставит система — она же и спросит согласия.
 */
class AppUpdate(private val app: AppModel) {
    sealed interface Stage {
        data object Idle : Stage
        /** Нужно разрешение ставить приложения: дают его в настройках системы */
        data object Closed : Stage
        data class Busy(val part: Double) : Stage
        data class Failed(val why: String) : Stage
    }
    /** Вышедшая версия новее этой */
    var found by mutableStateOf<AppFile?>(null)
        private set
    var stage by mutableStateOf<Stage>(Stage.Idle)
        private set
    private val c = app.context
    private val pm: PackageManager = c.packageManager
    private val folder = File(c.cacheDir, "update")
    private var work: Job? = null
    /** Вопрос системы «Обновить приложение?». Открывает его Root, когда приложение на экране и фильм не идёт */
    var ask by mutableStateOf<Intent?>(null)
        private set
    private var session = 0
    /** Отладочной сборке обновляться не на что; для проверок — `-e update on` */
    private val able by lazy { (!BuildConfig.DEBUG || app.prefs.getBoolean(FORCED, false)) && !Updates.fromStore(installer()) }

    init {
        // Вернулись из настроек системы с разрешением — продолжаем сами
        app.front.listen { on -> if (on && stage == Stage.Closed && pm.canRequestPackageInstalls()) { stage = Stage.Idle; run() } }
        // Система могла закрыть приложение, а следующий вопрос серверу — через шесть часов
        app.prefs.getString(FOUND, null)?.let { s -> found = runCatching { Wire.json.decodeFromString<AppFile>(s) }.getOrNull()?.let { fresh(listOf(it)) } }
        app.go { withContext(Dispatchers.IO) { if (work == null) folder.deleteRecursively() } }
    }

    private fun installer(): String? = runCatching { if (Build.VERSION.SDK_INT >= 30) pm.getInstallSourceInfo(c.packageName).installingPackageName else @Suppress("DEPRECATION") pm.getInstallerPackageName(c.packageName) }.getOrNull()
    private fun fresh(all: List<AppFile>): AppFile? =
        // По версии Android нельзя судить о версии Horizon OS
        if (!able) null else Updates.pick(all, if (Metrics.quest) "quest" else "android", BuildConfig.VERSION_NAME, "${BuildConfig.BUILD}", Build.VERSION.RELEASE.takeIf { !Metrics.quest })

    /** Зовут, пока приложение на экране; когда ещё рано — ничего не делает */
    suspend fun check() {
        val api = app.api ?: return
        if (!able || stage is Stage.Busy || !Updates.due(app.prefs.getLong(ASKED, 0), System.currentTimeMillis())) return
        app.prefs.edit { putLong(ASKED, System.currentTimeMillis()) }
        // Сервер сам спрашивает GitHub: первый ответ бывает небыстрым
        val all = try { api.get<AppList>("/api/apps", timeout = Api.PATIENT).apps } catch (_: ApiError) { return }
        if (api.base != app.api?.base || stage is Stage.Busy) return
        found = fresh(all)
        app.prefs.edit { putString(FOUND, found?.let { Wire.json.encodeToString(it) }) }
    }
    /** Вышли или сменили сервер: у другого файлы свои */
    fun forget() {
        work?.cancel(); work = null; ask = null
        found = null; stage = Stage.Idle
        app.prefs.edit { remove(FOUND); remove(ASKED) }
    }
    /** Только для отладочной сборки: спросить сейчас */
    fun force(on: Boolean) { if (BuildConfig.DEBUG) app.prefs.edit { putBoolean(FORCED, on); remove(ASKED); remove(FOUND) } }

    /** Нажали «Обновить» */
    fun run() {
        val a = found ?: return
        val api = app.api ?: return
        if (stage is Stage.Busy) return
        if (!pm.canRequestPackageInstalls()) { stage = Stage.Closed; return }
        stage = Stage.Busy(0.0)
        work = app.go {
            try { install(load(api, a)) } catch (e: CancellationException) { throw e } catch (e: Exception) {
                Log.w("update", "${e.message}")
                // Файл с сервера убрали: вышло ещё что-то новее, спросим снова, не дожидаясь срока
                if (e is ApiError && e.isNotFound) app.prefs.edit { remove(ASKED) }
                stage = Stage.Failed(if (e is DiskError && e.full) L("На диске не хватает места") else L("Не получилось обновить"))
            } finally { withContext(Dispatchers.IO + kotlinx.coroutines.NonCancellable) { folder.deleteRecursively() } }
        }
    }
    /** Экран системы, где разрешают ставить приложения. На телевизорах он бывает общим, без нашей строки */
    fun allow() {
        for (i in listOf(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${c.packageName}")), Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES), Intent(Settings.ACTION_SECURITY_SETTINGS), Intent(Settings.ACTION_SETTINGS)))
            if (runCatching { c.startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.isSuccess) return
    }

    private suspend fun load(api: Api, a: AppFile): File {
        val to = File(folder, "app.apk")
        withContext(Dispatchers.IO) { folder.deleteRecursively(); if (!folder.mkdirs()) throw DiskError(false, IOException()) }
        // Место нужно и файлу, и его копии у системы
        if (folder.usableSpace < a.sizeBytes * 2) throw DiskError(true, IOException())
        var told = 0L
        api.fetch("/api/apps/${a.file}", to) { n, _ ->
            if (n > a.sizeBytes) throw IOException(Updates.Fault.size.name)
            val now = n * 100 / a.sizeBytes
            if (now > told) { told = now; app.go { if (stage is Stage.Busy) stage = Stage.Busy(now / 100.0) } }
        }
        withContext(Dispatchers.IO) { Updates.fault(a, to.length(), sum(to), build(pm.getPackageArchiveInfo(to.path, SIGNED), past = true), build(pm.getPackageInfo(c.packageName, SIGNED))!!) }?.let { throw IOException(it.name) }
        return to
    }
    private fun sum(f: File): String {
        val d = MessageDigest.getInstance("SHA-256")
        f.inputStream().use { s -> val part = ByteArray(1 shl 17); while (true) { val n = s.read(part); if (n < 0) break; d.update(part, 0, n) } }
        return hex(d.digest())
    }
    private fun hex(b: ByteArray) = b.joinToString("") { "%02x".format(it) }
    @Suppress("DEPRECATION")
    private fun build(p: PackageInfo?, past: Boolean = false): AppBuild? {
        if (p == null) return null
        val info = if (Build.VERSION.SDK_INT >= 28) p.signingInfo else null
        // Ключ могли сменить по правилам Android: тогда прежний — в истории подписи нового файла
        val keys = if (Build.VERSION.SDK_INT >= 28 && info != null) (if (past && !info.hasMultipleSigners()) info.signingCertificateHistory else info.apkContentsSigners) else p.signatures
        return AppBuild(p.packageName, PackageInfoCompat.getLongVersionCode(p), keys.orEmpty().map { hex(MessageDigest.getInstance("SHA-256").digest(it.toByteArray())) }.toSet())
    }

    private suspend fun install(f: File) = withContext(Dispatchers.IO) {
        val shop = pm.packageInstaller
        // Недоставленное с прошлого раза занимает место
        for (s in shop.mySessions) runCatching { shop.abandonSession(s.sessionId) }
        val id = shop.createSession(SessionParams(SessionParams.MODE_FULL_INSTALL).apply { setAppPackageName(c.packageName); setSize(f.length()); setInstallReason(PackageManager.INSTALL_REASON_USER) })
        session = id
        try {
            shop.openSession(id).use { s ->
                s.openWrite("app", 0, f.length()).use { out -> f.inputStream().use { it.copyTo(out, 1 shl 17) }; s.fsync(out) }
                // Ответ дописывает система: намерение изменяемое, но адресат в нём только наш
                s.commit(PendingIntent.getBroadcast(c, id, Intent(c, InstallReceiver::class.java), PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0).intentSender)
            }
        } catch (e: Exception) { runCatching { shop.abandonSession(id) }; throw e }
    }

    /** Система ответила. Успеха здесь не бывает видно: приложение уже заменили и закрыли */
    fun heard(i: Intent) {
        // Брошенная раньше установка тоже отвечает
        if (i.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, 0) != session) return
        when (val s = i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> ask = IntentCompat.getParcelableExtra(i, Intent.EXTRA_INTENT, Intent::class.java)
            // Передумали: строка остаётся, какой была
            PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> { ask = null; stage = Stage.Idle }
            else -> {
                Log.w("update", "$s ${i.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
                ask = null
                stage = Stage.Failed(if (s == PackageInstaller.STATUS_FAILURE_STORAGE) L("На диске не хватает места") else L("Не получилось обновить"))
            }
        }
    }
    /** Окно системы — в нашей же задаче: отдельной оно осталось бы висеть и всплыло бы при следующей попытке */
    fun confirm(from: Context) {
        val i = ask ?: return
        ask = null
        stage = if (runCatching { from.startActivity(i) }.isSuccess) Stage.Idle else Stage.Failed(L("Не получилось обновить"))
    }

    private companion object {
        const val ASKED = "updateAsked"
        const val FOUND = "updateFound"
        const val FORCED = "updateForced"
        @Suppress("DEPRECATION") val SIGNED = PackageManager.GET_SIGNATURES or if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else 0
    }
}

/** Сюда система говорит, чем кончилась установка */
class InstallReceiver : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) = (c.applicationContext as App).model.updates.heard(i)
}
