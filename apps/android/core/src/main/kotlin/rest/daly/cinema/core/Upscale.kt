package rest.daly.cinema.core

import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** Сети улучшения картинки, от лёгкой к сильной. Правила для всех платформ — docs/upscale.md */
enum class Grade(val net: String, private val file: String, /** Во сколько раз больше весов, чем у прошлой */ val heavier: Float) {
    light("Anime4K", "light", 1f), fine("ArtCNN 16", "fine", 6f), max("ArtCNN 32", "max", 4f);
    /** У лёгкой сети пары для старых серий нет */
    fun file(clean: Boolean) = "upscale/$file${if (clean && this != light) "-clean" else ""}.nn"
}

/** Что выбрал человек в «Улучшении» */
@Serializable(Enhance.Raw::class) enum class Enhance { off, auto, light, fine, max; object Raw : LenientEnum<Enhance>(entries, off) }

object Upscale {
    /** Во сколько раз экран больше кадра. Ближе разницы не видно, а видеоядро занято: замеры — docs/upscale.md */
    const val WORTH = 1.3f

    /** Сети учились на рисованном: живому кино они только вредят. Жанр сервер отдаёт словом на языке библиотеки, `drawn` — это слово на всех языках */
    fun suits(t: TitleCard, drawn: List<String>): Boolean = t.anime || t.genres.any { g -> drawn.any { it.equals(g, true) } }

    /** Какой рисовать кадр: как на экране, но не больше чем вдвое; null — кадр на экране не больше исходного */
    fun size(from: Pair<Int, Int>, screen: Pair<Int, Int>): Pair<Int, Int>? {
        val (w, h) = from; val (sw, sh) = screen
        if (w <= 0 || h <= 0 || sw < w * WORTH && sh < h * WORTH) return null
        return min(sw, w * 2) to min(sh, h * 2)
    }

    /**
     * Android ужимает кадр на точку с краёв, чтобы не зацепить поля буфера, — картинка от этого чуть мылится ещё до сети.
     * Возвращает масштаб и сдвиг оси без этого ужатия: ширина буфера — единственная, при которой числа сходятся.
     */
    fun unshrink(scale: Float, shift: Float, size: Int): Pair<Float, Float> {
        val s = abs(scale)
        if (size <= 0 || s >= 1f || s < 0.5f) return scale to shift
        val (cut, buffer) = listOf(1f, 0.5f).map { it to (size - 2 * it) / s }.filter { (_, b) -> b > size - 0.1f && abs(b - (b / 2).roundToInt() * 2) < 0.1f }.minByOrNull { it.second } ?: return scale to shift
        val sign = if (scale < 0) -1 else 1
        return sign * size / buffer to shift - sign * cut / buffer
    }
}

/** Файл .nn: описание слоёв и веса. Формат и порядок весов — в начале tools/upscale/pack.py */
class NeuralNet(val luma: Boolean, val layers: List<Layer>, val weights: FloatArray) {
    enum class Act { none, relu, crelu }
    /** `inputs`: номера слоёв, −1 — сам кадр; `quads` — сколько четвёрок чисел приходит на вход, `outs` — сколько выходит */
    class Layer(val inputs: List<Int>, val act: Act, val side: Int, val add: Int?, val at: Int, val quads: Int, val outs: Int) {
        /** Матриц 4×4 на каждую четвёрку выхода */
        val matrices get() = quads * side * side
        val biases get() = at + outs * matrices * 16
    }

    /** Где лежит результат слоя — номера картинок. Место освобождается, как только слой больше никому не нужен: у `max` на 1080p слой — 132 МБ */
    val places: List<List<Int>>
    /** Сколько картинок нужно разом */
    val pictures: Int
    init {
        val free = ArrayDeque<Int>()
        val out = ArrayList<List<Int>>()
        var n = 0
        for ((i, l) in layers.withIndex()) {
            out += List(l.outs) { free.removeFirstOrNull() ?: n++ }
            for (j in 0..i) if ((j until layers.size).lastOrNull { k -> k == j || j in layers[k].inputs || layers[k].add == j } == i && i < layers.size - 1) free += out[j]
        }
        places = out
        pictures = n
    }

    companion object {
        @Serializable private class About(val input: String, val layers: List<Line>)
        @Serializable private class Line(val `in`: List<Int>, val act: String, val k: Int, val out: Int, val add: Int? = null, val at: Int)

        fun parse(data: ByteArray): NeuralNet {
            val b = ByteBuffer.wrap(data).order(ByteOrder.LITTLE_ENDIAN)
            if (data.size <= 8 || String(data, 0, 4) != "DCNN") error("это не сеть")
            val size = b.getInt(4)
            val about = Json.decodeFromString<About>(String(data, 8, size))
            b.position(8 + size)
            val half = b.slice().order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
            val weights = FloatArray(half.remaining()) { float(half.get(it).toInt() and 0xFFFF) }
            val layers = ArrayList<Layer>()
            for (l in about.layers) {
                val act = Act.valueOf(l.act)
                val quads = l.`in`.sumOf { if (it < 0) 1 else layers[it].outs } * if (act == Act.crelu) 2 else 1
                layers += Layer(l.`in`, act, l.k, l.add, l.at, quads, l.out / 4)
            }
            if (layers.lastOrNull()?.run { biases + outs * 4 } != weights.size) error("файл сети повреждён")
            return NeuralNet(about.input == "luma", layers, weights)
        }
        /** float16 → float32: в `core` нет android.util.Half */
        fun float(h: Int): Float {
            val e = h shr 10 and 31; val m = h and 1023
            val v = if (e == 0) m / 16777216f else java.lang.Float.intBitsToFloat((e + 112 shl 23) or (m shl 13))
            return if (h and 0x8000 != 0) -v else v
        }
    }
}

/**
 * Какая сеть работает сейчас. Начинаем с лёгкой и поднимаемся, пока сеть укладывается в половину времени кадра: так картинка не дёргается.
 * Неподъёмную не включаем даже по просьбе; `auto` — человек сети не называл, и говорить, что до неё не дошли, не о чем.
 * Не успевает три секунды подряд — сеть легче, а легче некуда — выключаем.
 */
class Ladder(private val grades: List<Grade>, private val auto: Boolean) {
    /** `tired` — устройство не справилось, об этом говорим; иначе просто подбираем сеть. `failed` — какая не по силам, если это не та, что работала */
    class Move(val to: Grade?, val tired: Boolean, val failed: Grade? = null)
    companion object { const val PATIENCE = 3_000L; const val HEAT = 30_000L; private const val WINDOW = 12; private const val WARM = 3 }

    var now: Grade? = grades.firstOrNull()
        private set
    private var climbing = true
    private val times = ArrayDeque<Float>()
    private var skip = WARM
    private var slowSince: Long? = null
    private var hotSince: Long? = null

    /** Кадр готов: сколько он занял и сколько времени есть на кадр, мс */
    fun frame(at: Long, cost: Float, step: Float): Move? {
        val g = now ?: return null
        // Первые кадры новой сети драйвер ещё раскладывает по местам
        if (skip > 0) { skip--; return null }
        times += cost
        if (times.size > WINDOW) times.removeFirst()
        if (times.size < WINDOW || step <= 0) return null
        val mid = times.sorted()[WINDOW / 2]
        if (climbing) {
            val i = grades.indexOf(g)
            if (i > 0 && mid > step / 2) { climbing = false; return go(grades[i - 1], !auto) }
            val next = grades.getOrNull(i + 1)
            // Заведомо неподъёмную не пробуем. Вес сети — оценка грубая: часть времени от него не зависит
            if (next != null && mid * next.heavier / 2 <= step / 2) return go(next, false)
            climbing = false
            if (next != null && !auto) return Move(g, true, next)
        }
        if (mid <= step * 0.75f) { slowSince = null; return null }
        val since = slowSince ?: at.also { slowSince = it }
        return if (at - since >= PATIENCE) lower() else null
    }
    /** Устройство перегрелось: сеть легче каждые полминуты, пока не остынет */
    fun heat(at: Long, hot: Boolean): Move? {
        if (!hot || now == null) { hotSince = null; return null }
        val since = hotSince ?: at.also { hotSince = it }
        return if (at - since >= HEAT) lower() else null
    }
    /** Сеть не поместилась в память или не собралась */
    fun lower(): Move { climbing = false; return go(grades.getOrNull(grades.indexOf(now) - 1), true) }

    private fun go(to: Grade?, tired: Boolean): Move { now = to; times.clear(); skip = WARM; slowSince = null; hotSince = null; return Move(to, tired) }
}

/**
 * Чего устройство не тянет: «для кадра 1920×1080 — сеть `fine`» значит, что она и всё сильнее не по силам. В аккаунт это не пишется.
 * Через три дня пробуем заново: видеоядро могло быть занято чем-то ещё.
 */
@Serializable class UpscaleLimits private constructor(private val all: MutableMap<String, Limit> = HashMap()) {
    @Serializable private class Limit(val net: Grade, val at: Long)
    private fun key(frame: Pair<Int, Int>) = "${frame.first}×${frame.second}"
    operator fun get(frame: Pair<Int, Int>, now: Long): Grade? = all[key(frame)]?.takeIf { now - it.at < DAYS }?.net
    operator fun set(frame: Pair<Int, Int>, now: Long, g: Grade) { all[key(frame)] = Limit(g, now) }
    fun clear() = all.clear()
    val text: String get() = Wire.json.encodeToString(this)
    companion object {
        private const val DAYS = 3 * 86_400_000L
        fun parse(text: String?): UpscaleLimits = try { text?.let { Wire.json.decodeFromString<UpscaleLimits>(it) } } catch (_: IllegalArgumentException) { null } ?: UpscaleLimits()
    }
}
