package rest.daly.cinema.ui

import android.app.UiModeManager
import android.content.Context
import android.content.res.Configuration
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import rest.daly.cinema.BuildConfig
import rest.daly.cinema.R

/** Токены «Темноты»: design/directions/a/styles.css */
val Color.Companion.ink1 get() = Color(0xFF0A0A0B)
val Color.Companion.ink2 get() = Color(0xFF121213)
val Color.Companion.ink3 get() = Color(0xFF1C1C1E)
/** Под всеми экранами. В шлеме чёрное окно смотрелось бы дырой в комнате */
val Color.Companion.base get() = if (Metrics.quest) ink2 else Black
/** Тёплый белый */
val Color.Companion.text1 get() = Color(0xFFF3F1EC)
val Color.Companion.text2 get() = text1.copy(alpha = 0.72f)
val Color.Companion.text3 get() = text1.copy(alpha = 0.56f)
val Color.Companion.text4 get() = text1.copy(alpha = 0.34f)
val Color.Companion.hair get() = White.copy(alpha = 0.08f)
val Color.Companion.line get() = White.copy(alpha = 0.16f)
val Color.Companion.fill1 get() = White.copy(alpha = 0.07f)
val Color.Companion.fill2 get() = White.copy(alpha = 0.12f)
val Color.Companion.fill3 get() = White.copy(alpha = 0.18f)
/** Человек сейчас в сети */
val Color.Companion.online get() = Color(0xFF7FC791)
/** Только главное действие, прогресс и активный выбор */
val Color.Companion.amber get() = Color(0xFFF7A43A)
val Color.Companion.onAmber get() = Color(0xFF1A1104)
val Color.Companion.danger get() = Color(0xFFFF6B5E)

/** Размеры. На телевизоре экран всегда 960×540 dp, поэтому шрифты те же, а поля и карточки свои */
object Metrics {
    /** Шлем Meta Quest: окно в пространстве, целятся лучом и рукой. Известно при сборке, в обычную не попадает */
    val quest get() = BuildConfig.FLAVOR == "quest"
    /** Известно до первого кадра и не меняется */
    var tv = false
        private set
    /** Планшет: место есть, и содержимое не жмётся к боковой полосе. Ставит Root по ширине экрана */
    var wide by mutableStateOf(false)
    val pad: Dp get() = if (tv) 48.dp else if (wide) 32.dp else 16.dp
    /** Поле у края, где стоит значок: у площадки под палец есть и своё */
    val edge: Dp get() = pad - 10.dp
    val still: Dp get() = if (tv) 216.dp else 256.dp
    val poster: Dp get() = if (tv) 124.dp else 124.dp
    val gap: Dp get() = if (tv) 18.dp else 10.dp
    val radius: Dp get() = if (quest) 12.dp else 6.dp
    /** Меньше этого нажимаемое не бывает: лучу и пальцу в воздухе нужно больше, чем пальцу по стеклу */
    val target: Dp get() = if (quest) 48.dp else 44.dp
    /** Шире строка не читается: название и значение теряют друг друга */
    val column = 640.dp

    fun detect(c: Context) {
        val ui = c.getSystemService(Context.UI_MODE_SERVICE) as UiModeManager
        tv = ui.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION
    }
}

/** Место под экран — без боковой панели и нижней строки вкладок. Узкое — как на телефоне */
data class Space(val width: Dp, val height: Dp) {
    val compact get() = width < 600.dp
    /** Телефон на боку: главное действие должно попасть на первый экран */
    val low get() = height < 460.dp
}
val LocalSpace = compositionLocalOf { Space(400.dp, 800.dp) }

private val Onest = FontFamily(
    Font(R.font.onest_regular, FontWeight.Normal), Font(R.font.onest_medium, FontWeight.Medium),
    Font(R.font.onest_semibold, FontWeight.SemiBold), Font(R.font.onest_bold, FontWeight.Bold),
)
/** Onest; размер растёт вместе с системным */
fun onest(size: Int, weight: FontWeight = FontWeight.Normal, line: Float = if (size >= 24) 1.12f else 1.35f) = TextStyle(
    fontFamily = Onest, fontWeight = weight, fontSize = size.sp, lineHeight = line.em, letterSpacing = if (size >= 24) (-0.025).em else 0.em,
    lineHeightStyle = LineHeightStyle(LineHeightStyle.Alignment.Center, LineHeightStyle.Trim.None),
)

/** Цвет текста и значков внутри: в фокусе пульта строка светлая, а слова на ней чёрные */
val LocalInk = compositionLocalOf { Color.text1 }

val Medium = FontWeight.Medium
val Semi = FontWeight.SemiBold
val Bold = FontWeight.Bold

/**
 * Текст приложения. `alpha` вместо отдельного цвета — там, где строка бывает в фокусе пульта.
 * `fixed` — где рост текста сломал бы раскладку: плеер, счётчики.
 */
@Composable
fun Txt(
    text: String, size: Int = 16, weight: FontWeight = FontWeight.Normal, modifier: Modifier = Modifier, color: Color = LocalInk.current, alpha: Float = 1f,
    lines: Int = Int.MAX_VALUE, align: TextAlign? = null, fixed: Boolean = false, digits: Boolean = false, line: Float? = null,
) {
    val s = onest(size, weight, line ?: if (size >= 24) 1.12f else 1.35f).let { if (digits) it.copy(fontFeatureSettings = "tnum") else it }
    val scale = LocalDensity.current.fontScale
    androidx.compose.foundation.text.BasicText(
        text, modifier, if (fixed) s.copy(fontSize = (size / scale).sp, color = color.copy(alpha = color.alpha * alpha), textAlign = align ?: TextAlign.Unspecified)
        else s.copy(color = color.copy(alpha = color.alpha * alpha), textAlign = align ?: TextAlign.Unspecified),
        overflow = TextOverflow.Ellipsis, maxLines = lines,
    )
}

/** Значок из `Ic`. Без подписи он — украшение: подпись несёт кнопка вокруг */
@Composable
fun Sign(icon: Int, size: Dp = 20.dp, modifier: Modifier = Modifier, color: Color = LocalInk.current, alpha: Float = 1f) =
    Image(painterResource(icon), null, modifier.size(size), colorFilter = ColorFilter.tint(color.copy(alpha = color.alpha * alpha)))

/** Знак «Проектор»: экран, луч, объектив — design/brand/glyph.svg */
@Composable
fun Glyph(size: Dp, modifier: Modifier = Modifier, color: Color = Color.amber) = Canvas(modifier.size(size)) {
    scale(this.size.minDimension / 100f, Offset.Zero) {
        drawLine(color, Offset(19f, 25f), Offset(19f, 75f), 10.5f, StrokeCap.Round)
        val beam = Path().apply { moveTo(35f, 31f); lineTo(35f, 69f); lineTo(66f, 50f); close() }
        drawPath(beam, color)
        drawPath(beam, color, style = Stroke(8f, join = StrokeJoin.Round))
        drawCircle(color, 7.5f, Offset(82f, 50f))
    }
}

@Composable
fun Logo(size: Int = 18, modifier: Modifier = Modifier) = Row(
    modifier.clearAndSetSemantics { contentDescription = "DalyCinema" }, Arrangement.spacedBy((size * 0.5f).dp), Alignment.CenterVertically,
) {
    Glyph((size * 1.45f).dp)
    Txt("DalyCinema", size, Bold, color = Color.text1, lines = 1, fixed = true)
}

@Composable
fun Theme(content: @Composable () -> Unit) = MaterialTheme(
    darkColorScheme(
        primary = Color.amber, onPrimary = Color.onAmber, background = Color.Black, surface = Color.ink1, surfaceContainer = Color.ink2, surfaceContainerLow = Color.ink1,
        surfaceContainerHigh = Color.ink3, onBackground = Color.text1, onSurface = Color.text1, onSurfaceVariant = Color.text2, outline = Color.line, outlineVariant = Color.hair,
    ),
) { CompositionLocalProvider(LocalInk provides Color.text1, content = content) }
