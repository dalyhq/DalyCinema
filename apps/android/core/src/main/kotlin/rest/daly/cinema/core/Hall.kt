package rest.daly.cinema.core

import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.asin
import kotlin.math.atan
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt
import kotlin.math.tan
import kotlinx.serialization.Serializable

/*
 * Кинозал в шлеме: где висит экран, каким показать кадр и что значат кнопки. Чистый счёт, без шлема.
 *
 * Всё стоит вокруг головы зрителя: направление (вбок и вверх, градусы) и расстояние (метры). Экран поэтому всегда смотрит
 * на зрителя, куда бы его ни унесли, и над лежащим висит так же ровно, как перед сидящим.
 */

// ─── Кадр ───

@Serializable enum class HallShape { flat, dome, sphere }
@Serializable enum class HallEyes { one, beside, above }

/** Каким показать кадр: плоский, полусфера или сфера, и где в нём кадры для двух глаз */
@Serializable data class HallForm(val shape: HallShape = HallShape.flat, val eyes: HallEyes = HallEyes.one, /** кадр каждого глаза сжат вдвое */ val half: Boolean = false) {
    /** Соотношение сторон того, что видит глаз */
    fun aspect(width: Int, height: Int): Double {
        if (width <= 0 || height <= 0) return 16.0 / 9
        val whole = width.toDouble() / height
        return if (half || eyes == HallEyes.one) whole else if (eyes == HallEyes.beside) whole / 2 else whole * 2
    }

    companion object {
        /** Что говорят сервер (он видел имя файла) и сам размер кадра. Пустое — обычное видео */
        fun of(stereo: String?, half: Boolean?, sphere: Int?, width: Int, height: Int): HallForm {
            val ratio = if (width > 0 && height > 0) width.toDouble() / height else 16.0 / 9
            val shape = when (sphere) { 180 -> HallShape.dome; 360 -> HallShape.sphere; else -> HallShape.flat }
            val eyes = when (stereo) {
                "sbs" -> HallEyes.beside
                "ou" -> HallEyes.above
                else -> when (shape) {
                    // Полусфера одного глаза — квадрат: вдвое шире бывает только пара
                    HallShape.dome -> if (ratio > 1.7) HallEyes.beside else if (ratio < 0.6) HallEyes.above else HallEyes.one
                    HallShape.sphere -> if (ratio < 1.2) HallEyes.above else if (ratio > 3.5) HallEyes.beside else HallEyes.one
                    // Кадр 3840×1080 или 1920×2160: такими бывают только два полных кадра вместе
                    HallShape.flat -> if (ratio in 3.45..3.65) HallEyes.beside else if (width >= 1280 && ratio in 0.87..0.91) HallEyes.above else HallEyes.one
                }
            }
            val squeezed = shape == HallShape.flat && when (eyes) { HallEyes.one -> false; HallEyes.beside -> half ?: (ratio < 2.9); HallEyes.above -> half ?: (ratio > 1.4) }
            return HallForm(shape, eyes, squeezed)
        }
    }
}

// ─── Частота экрана ───

object HallRate {
    /** Что умеют шлемы. Чего нет у этого, он сам отклонит, и попробуем следующую */
    private val all = listOf(72, 80, 90, 100, 120)

    /** Частоты по порядку предпочтения: кадр фильма должен стоять целое число кадров экрана, а лишние только греют шлем */
    fun order(fps: Double): List<Int> {
        if (fps <= 0) return listOf(72)
        val even = all.filter { r -> (r / fps).let { abs(it - it.roundToInt()) < 0.01 * it } }
        // Ровной нет — самая высокая: чем короче кадр экрана, тем незаметнее, что он лишний
        return even + all.reversed().filter { it !in even }
    }
}

// ─── Место ───

data class HallPoint(val x: Double, val y: Double, val z: Double) {
    operator fun minus(o: HallPoint) = HallPoint(x - o.x, y - o.y, z - o.z)
    val length get() = sqrt(x * x + y * y + z * z)
}
/** Где стоит и куда повёрнуто: `turn` — вправо, `tilt` — вверх, градусы */
data class HallSpot(val at: HallPoint, val turn: Double, val tilt: Double)
/** Направление от «вперёд» зрителя и расстояние */
data class HallAim(val side: Double, val up: Double, val far: Double)

private fun rad(d: Double) = d * PI / 180
private fun deg(r: Double) = r * 180 / PI
/** −180…180 */
fun hallAngle(d: Double): Double = ((d + 180) % 360 + 360) % 360 - 180

/** Зритель: где голова и какая сторона для него «вперёд» */
data class HallSeat(val eye: HallPoint, val turn: Double) {
    /** Точка в эту сторону, повёрнутая лицом к зрителю */
    fun spot(a: HallAim): HallSpot {
        val yaw = rad(turn + a.side); val lift = rad(a.up)
        return HallSpot(HallPoint(eye.x + a.far * sin(yaw) * cos(lift), eye.y + a.far * sin(lift), eye.z + a.far * cos(yaw) * cos(lift)), hallAngle(turn + a.side), a.up)
    }

    companion object {
        /**
         * Куда смотрит зритель. `ahead` — куда глядит лицо, `crown` — куда указывает макушка: у лежащего лицо смотрит в потолок,
         * и «вперёд» для него — туда, где ноги, то есть против макушки.
         */
        fun of(eye: HallPoint, ahead: HallPoint, crown: HallPoint): HallSeat {
            val (x, z) = if (hypot(ahead.x, ahead.z) > 0.5) ahead.x to ahead.z else if (ahead.y > 0) -crown.x to -crown.z else crown.x to crown.z
            return HallSeat(eye, deg(atan2(x, z)))
        }
    }
}

/** Экран: размеры — метры, стороны — градусы от «вперёд» зрителя */
@Serializable data class HallScreen(val width: Double = 3.4, val far: Double = 3.6, val side: Double = 0.0, val up: Double = 2.0, val curved: Boolean = false) {
    /** В разумных пределах: шире поля зрения фильм не увидеть, под ногами — тоже */
    fun sane(): HallScreen {
        val d = far.coerceIn(1.2, 12.0)
        return copy(far = d, width = width.coerceIn(0.6, 2.4 * d), side = hallAngle(side), up = up.coerceIn(-30.0, 90.0))
    }
    /** Ширина под столько градусов обзора, расстояние прежнее */
    fun wide(span: Double) = copy(width = 2 * far * tan(rad(span / 2))).sane()
    /** Во сколько градусов обзора укладывается ширина */
    val span get() = 2 * deg(atan(width / 2 / far))
    fun halfHeight(aspect: Double) = deg(atan(width / aspect / 2 / far))
    /** Во сколько раз увеличить реплики: на маленьком и далёком экране они не мельче читаемого. Обычная высота — двадцатая часть кадра */
    fun words(aspect: Double, wish: Double) = maxOf(wish, 1.1 / (halfHeight(aspect) / 10)).coerceAtMost(2.6)
    /** Над лежащим */
    val overhead get() = up > 55
    fun lying() = copy(side = 0.0, up = if (overhead) 2.0 else 80.0)

    val aim get() = HallAim(side, up, far)
    /** Пульт под экраном: ближе к зрителю и ниже нижнего края, чтобы в кадр не лезть */
    fun panel(aspect: Double) = HallAim(side, up - (halfHeight(aspect) + 11).coerceIn(20.0, 52.0), 1.15)
    /** Панель сбоку: у правого края, но не дальше, чем удобно повернуть голову */
    fun beside() = HallAim(side + (span / 2 + 20).coerceIn(32.0, 58.0), up, 1.35)

    /** Взгляд вверх лёжа ставит экран над лицом, а сидя мелкие наклоны головы не в счёт */
    fun ahead(gaze: Double) = copy(side = 0.0, up = if (gaze > 35) gaze.coerceAtMost(90.0) else if (overhead) 2.0 else up)
}

/** Рука, которая держит экран: куда указывает, как далеко от глаз вынесена и где сама */
data class HallHold(val turn: Double, val tilt: Double, val reach: Double, val at: HallPoint)

object HallGrab {
    /** Экран едет за рукой; рука от себя — дальше, к себе — ближе */
    fun move(s: HallScreen, from: HallHold, to: HallHold) = s.copy(
        side = s.side + hallAngle(to.turn - from.turn), up = s.up + (to.tilt - from.tilt), far = s.far * exp((to.reach - from.reach) / 0.28),
    ).sane()
    /** Двумя руками растягивают */
    fun stretch(s: HallScreen, from: Pair<HallHold, HallHold>, to: Pair<HallHold, HallHold>): HallScreen {
        val a = (from.first.at - from.second.at).length; val b = (to.first.at - to.second.at).length
        return if (a < 0.03) s else s.copy(width = s.width * (b / a)).sane()
    }
    /** `ray` — куда рука указывает */
    fun hold(eye: HallPoint, hand: HallPoint, ray: HallPoint) = HallHold(deg(atan2(ray.x, ray.z)), deg(asin((ray.y / ray.length.coerceAtLeast(1e-6)).coerceIn(-1.0, 1.0))), (hand - eye).length, hand)
}

// ─── Кнопки и жесты ───

enum class HallKey { A, B, Trigger, Pinch, Left, Right, Up, Down, StickClick, Menu, SwipeLeft, SwipeRight, SwipeForward, SwipeBack, ThumbTap }
enum class HallAct { Toggle, Back10, Forward10, Louder, Quieter, Bigger, Smaller, Recenter, Return, Panel }

object HallKeys {
    /** `held` — экран в этот момент держат: тогда стик меняет его размер, а нажатия молчат */
    fun act(k: HallKey, held: Boolean): HallAct? = when (k) {
        HallKey.Up, HallKey.SwipeForward -> if (held) HallAct.Bigger else HallAct.Louder
        HallKey.Down, HallKey.SwipeBack -> if (held) HallAct.Smaller else HallAct.Quieter
        HallKey.StickClick -> HallAct.Recenter
        HallKey.Menu -> HallAct.Panel
        HallKey.B -> HallAct.Return
        else -> if (held) null else when (k) {
            HallKey.Left, HallKey.SwipeLeft -> HallAct.Back10
            HallKey.Right, HallKey.SwipeRight -> HallAct.Forward10
            else -> HallAct.Toggle
        }
    }
    /** Через сколько мс повторять, пока стик держат; null — один раз */
    fun again(a: HallAct): Long? = when (a) { HallAct.Louder, HallAct.Quieter -> 160; HallAct.Bigger, HallAct.Smaller -> 30; HallAct.Back10, HallAct.Forward10 -> 450; else -> null }
}

/** Щипок рукой: короткий — нажатие, долгий или с движением — экран взяли и ведут */
class HallPinch(private val hold: Long = 320, private val slip: Double = 0.045) {
    private var since: Long? = null
    private var start: HallPoint? = null
    var holding = false
        private set
    fun down(now: Long, at: HallPoint) { since = now; start = at; holding = false }
    /** Стало ли это захватом */
    fun move(now: Long, at: HallPoint): Boolean {
        val s = since ?: return false; val p = start ?: return false
        if (!holding && (now - s >= hold || (at - p).length > slip)) holding = true
        return holding
    }
    /** Отпустили: было ли это нажатие */
    fun up(): Boolean { val tap = since != null && !holding; cancel(); return tap }
    fun cancel() { since = null; start = null; holding = false }
}

// ─── Что запоминается ───

@Serializable enum class HallRoom { mine, hall, dark }
@Serializable data class HallSettings(
    val screen: HallScreen = HallScreen(), val room: HallRoom = HallRoom.mine, /** 0 — комната как есть, 1 — не видна */ val dim: Double = 0.7,
    /** Во сколько раз реплики крупнее обычных */ val words: Double = 1.0, /** Звук идёт от экрана, а не из головы */ val placed: Boolean = true,
    /** Фильм сразу открывается в зале */ val auto: Boolean = false,
)
