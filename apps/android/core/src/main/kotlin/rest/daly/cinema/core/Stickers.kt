package rest.daly.cinema.core

import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.Transient
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

// Стикеры на кадре. Числа и порядок те же, что у сайта: apps/web/app/utils/stickers.ts.

/** Встроенный рисунок (id — имя), эмодзи (id — он сам, картинки нет) или мем (id — uuid) */
@Serializable data class Sticker(
    val id: String,
    val name: String,
    val imageUrl: String? = null,
    val soundUrl: String? = null,
    /** Значок звука: смайлик и имя цвета */
    val soundIcon: String? = null,
    val soundColor: String? = null,
    /** Видео со звуком: клип службы гифок или своё; imageUrl — его немая картинка */
    val clipUrl: String? = null,
    val width: Double = 1.0,
    val height: Double = 1.0,
    val mine: Boolean = false,
    val by: String? = null,
    /** Гифка из поиска: у брошенной другими этого нет */
    val gif: Gif? = null,
    /** Чей звук положили поверх гифки: сама она в библиотеку не попадает */
    val voice: String? = null,
) {
    @Serializable data class Gif(val slug: String, val thumb: String, val kind: GifKind, val q: String)
    val loud get() = soundUrl != null || clipUrl != null
    /** Что можно озвучить: своё, встроенный рисунок (станет своим мемом) и гифку. У видео звук уже есть */
    val voiceable get() = clipUrl == null && (mine || gif != null || drawing == id)
    fun voiced(by: Sticker?) = copy(voice = by?.id, soundUrl = by?.soundUrl, soundIcon = by?.soundIcon, soundColor = by?.soundColor)
    /** Лежит у службы гифок, а не на нашем сервере */
    val foreign get() = imageUrl?.startsWith("http") == true
    val aspect: Double get() = if (width > 0 && height > 0) width / height else 1.0
    /** Рисунок есть и в самом приложении */
    val drawing: String? get() = imageUrl?.let(DRAWING::matchEntire)?.groupValues?.get(1)

    companion object {
        private val DRAWING = Regex("""/stickers/([a-z]+)\.png""")
        val drawings: List<Sticker> get() = listOf(
            "glasses" to L("Крутые очки"), "moustache" to L("Усы"), "nose" to L("Клоунский нос"), "crown" to L("Корона"), "tears" to L("Рыдания"), "lasers" to L("Лазеры из глаз"),
            "wig" to L("Клоунский парик"), "horns" to L("Рога"), "party" to L("Праздничный колпак"), "hearts" to L("Глаза-сердечки"), "steam" to L("Пар из ушей"), "boom" to L("Бабах"),
        ).map { (id, name) -> Sticker(id, name, "/stickers/$id.png") }
        val emoji = listOf("💀", "🤡", "🗿", "🍅", "💩", "🍿", "😱", "🤯", "👀", "💅", "🐸", "🥶").map { Sticker(it, it) }
        val sizes = 0.08..0.7
        const val startSize = 0.24
        const val clipSize = 0.34
        /** Дольше клип не держим, даже если он не кончился */
        const val clipLong = 10_000L
        /** Столько звука оставляет сервер */
        const val soundLong = 6000L
        const val heaviest = 50 shl 20
        val icons = listOf("🔊", "🎵", "😂", "🤣", "😭", "😱", "💀", "🤡", "🗿", "😡", "🤯", "🥶", "😏", "😎", "🤨", "🤔", "😴", "🤮", "🙈", "👀", "👏", "👍", "👎", "💪", "🙏", "💩", "🔥", "💥", "💣", "🚨", "📢", "🥁", "🎺", "🎸", "🎉", "❤️", "💔", "🐸", "🐱", "🐶")
        val colors = listOf("red", "orange", "yellow", "green", "teal", "blue", "purple", "pink")
        val stick: Duration = 5.seconds
    }
}

@Serializable enum class GifKind { gifs, stickers, clips }
/** GET /api/gifs: адрес службы, наш номер для неё и строгость. null — ключа на сервере нет, гифок тоже */
@Serializable data class GifAccess(val api: String, val who: String, val filter: String)

/** Ответ KLIPY. Служба просит не менять ни адреса картинок, ни порядок. То же на сайте: apps/web/app/utils/gifs.ts */
@Serializable data class KlipyPage(val data: Body? = null) {
    @Serializable data class File(val url: String, val width: Double, val height: Double, val size: Int)
    @Serializable data class Files(val hd: Map<String, File>? = null, val md: Map<String, File>? = null, val sm: Map<String, File>? = null, val xs: Map<String, File>? = null,
        /** У клипов — по одному адресу на вид файла, размеры отдельно */
        val mp4: String? = null, val webp: String? = null, val gif: String? = null)
    @Serializable data class Side(val width: Double, val height: Double)
    @Serializable data class Item(val slug: String, val title: String? = null, val file: Files? = null, @SerialName("file_meta") val meta: Map<String, Side>? = null)
    @Serializable data class Body(val data: Lossy<Item>? = null, @SerialName("has_next") val hasNext: Boolean? = null)

    fun gifs(kind: GifKind, q: String): List<Sticker> = data?.data.orEmpty().mapNotNull { i ->
        val f = i.file ?: return@mapNotNull null
        if (kind == GifKind.clips) {
            val still = f.webp ?: f.gif
            if (f.mp4 == null || still == null) return@mapNotNull null
            val side = i.meta?.let { it["mp4"] ?: it["webp"] ?: it["gif"] } ?: Side(16.0, 9.0)
            return@mapNotNull Sticker(still, i.title.orEmpty(), still, clipUrl = f.mp4, width = side.width, height = side.height, gif = Sticker.Gif(i.slug, still, kind, q))
        }
        val thumb = f.xs?.get("webp") ?: f.sm?.get("webp") ?: f.xs?.get("gif") ?: f.sm?.get("gif") ?: return@mapNotNull null
        // На кадр — крупную, но не такую, что доедет после самой шутки
        val big = listOfNotNull(f.md?.get("webp"), f.hd?.get("webp"), f.md?.get("gif"), f.hd?.get("gif")).filter { it.size <= HEAVY }.minByOrNull { it.size } ?: thumb
        Sticker(big.url, i.title.orEmpty(), big.url, width = big.width, height = big.height, gif = Sticker.Gif(i.slug, thumb.url, kind, q))
    }
    companion object {
        private const val HEAVY = 3_000_000
        fun url(a: GifAccess, kind: GifKind, q: String, page: Int, country: String): String? {
            val u = "${a.api}/${kind.name}/${if (q.isEmpty()) "trending" else "search"}".toHttpUrlOrNull()?.newBuilder() ?: return null
            for ((k, v) in listOf("page" to "$page", "per_page" to "24", "customer_id" to a.who, "content_filter" to a.filter, "locale" to country, "format_filter" to if (kind == GifKind.clips) "mp4,webp,gif" else "webp,gif")) u.addQueryParameter(k, v)
            if (q.isNotEmpty()) u.addQueryParameter("q", q)
            return u.build().toString()
        }
    }
}

/** Бросок: x и y — середина, size — ширина, всё в долях самой картинки. Поэтому у всех прилетает в одно лицо */
@Serializable data class StickerThrow(val id: String, val by: String, val name: String, val sticker: Sticker, val x: Double, val y: Double, val size: Double, /** Поворот по часовой, если человек его задал */ val angle: Double? = null, /** Сколько висеть, мс: решаем сами */ @Transient val life: Long = 5000) {
    /**
     * Сам не повернул — чуть наклоняем, как наклейку: у каждого броска по-своему, но у всех зрителей одинаково.
     * Примерку не наклоняем: очки должны сидеть ровно, и видео смотрят прямо
     */
    val tilt: Double get() = angle ?: if (sticker.drawing != null || sticker.clipUrl != null) 0.0 else ((id.takeLast(2).toIntOrNull(16) ?: 10) % 21 - 10).toDouble()
}

/** Не чаще шести бросков за шесть с половиной секунд: больше сервер всё равно не передаст */
class Throttle {
    private val times = mutableListOf<Double>()
    fun allows(now: Double): Boolean {
        times.removeAll { now - it >= 6500 }
        return times.size < 6 && times.add(now)
    }
}

object Picture {
    data class Box(val x: Double, val y: Double, val width: Double, val height: Double)
    data class Point(val x: Double, val y: Double)

    /** Где на экране лежит картинка: без чёрных полос, а при обрезке — вместе с тем, что ушло за край */
    fun box(width: Double, height: Double, aspect: Double, filled: Boolean): Box {
        val a = if (aspect.isFinite() && aspect > 0) aspect else 16.0 / 9
        val w = if (width / maxOf(height, 1.0) > a == filled) width else height * a
        val h = w / a
        return Box((width - w) / 2, (height - h) / 2, w, h)
    }
    /** Точка экрана → доли картинки. Мимо картинки — null */
    fun point(x: Double, y: Double, box: Box): Point? {
        if (box.width <= 0 || box.height <= 0) return null
        return Point((x - box.x) / box.width, (y - box.y) / box.height).takeIf { it.x in 0.0..1.0 && it.y in 0.0..1.0 }
    }
}
