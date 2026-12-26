package rest.daly.cinema.core

import java.math.BigInteger
import kotlinx.serialization.Serializable

// Обновление приложения: файлы раздаёт свой же сервер, `GET /api/apps`. Что новее, когда спрашивать и годится ли скачанное — здесь

@Serializable
data class AppFile(
    val platform: String, val version: String, val build: String, val sizeBytes: Long, val file: String, val minOs: String? = null,
    /** Старый сервер их не присылает */
    val sha256: String? = null, val signature: String? = null,
)
@Serializable
data class AppList(val apps: Lossy<AppFile> = emptyList())

/** Собранное приложение: скачанный файл или то, что уже стоит. `signers` — отпечатки ключей, у файла вместе с прежними */
data class AppBuild(val id: String, val code: Long, val signers: Set<String>)

object Updates {
    private const val EVERY = 6 * 3_600_000L
    private val STORES = setOf("com.android.vending", "com.oculus.ocms", "com.oculus.store")
    private val NAME = Regex("""[A-Za-z0-9][A-Za-z0-9._-]*""")

    /** Из магазина — обновит магазин */
    fun fromStore(installer: String?): Boolean = installer in STORES

    /** Не чаще раза в шесть часов. Часы перевели назад — прежняя отметка не считается */
    fun due(last: Long, now: Long): Boolean = last <= 0 || now < last || now - last >= EVERY

    /** Числа версии без нулей в конце: 1.1 и 1.1.0 — одно и то же */
    private fun numbers(s: String): List<BigInteger>? = s.split('.').map { digits(it) ?: return null }.dropLastWhile { it.signum() == 0 }
    private fun digits(s: String): BigInteger? = s.takeIf { it.length in 1..18 && it.all { c -> c in '0'..'9' } }?.let(::BigInteger)
    /** null — не версия */
    fun compare(a: String, b: String): Int? {
        val x = numbers(a) ?: return null
        val y = numbers(b) ?: return null
        for (i in 0 until maxOf(x.size, y.size)) (x.getOrElse(i) { BigInteger.ZERO }).compareTo(y.getOrElse(i) { BigInteger.ZERO }).let { if (it != 0) return it }
        return 0
    }
    private fun newer(version: String, build: String, thanVersion: String, thanBuild: String): Boolean {
        val c = compare(version, thanVersion) ?: return false
        return c > 0 || c == 0 && (digits(build) ?: return false) > (digits(thanBuild) ?: return false)
    }

    /** Новее того, что стоит, и на этой системе заработает. `system` — null, если её версию не узнать */
    fun pick(all: List<AppFile>, platform: String, version: String, build: String, system: String?): AppFile? = all.filter { a ->
        a.platform == platform && a.sizeBytes > 0 && NAME.matches(a.file) && newer(a.version, a.build, version, build) &&
            (system == null || a.minOs == null || (compare(a.minOs, system) ?: 0) <= 0)
    }.reduceOrNull { best, a -> if (newer(a.version, a.build, best.version, best.build)) a else best }

    /** Чем плох скачанный файл: только для журнала */
    enum class Fault { size, sum, notApp, otherApp, notNewer, otherKey }
    /** null — ставить можно. `sha256` — самого файла */
    fun fault(a: AppFile, size: Long, sha256: String, got: AppBuild?, mine: AppBuild): Fault? = when {
        size != a.sizeBytes -> Fault.size
        a.sha256 != null && !a.sha256.equals(sha256, true) -> Fault.sum
        got == null -> Fault.notApp
        got.id != mine.id -> Fault.otherApp
        got.code <= mine.code -> Fault.notNewer
        mine.signers.isEmpty() || !got.signers.containsAll(mine.signers) -> Fault.otherKey
        else -> null
    }
}
