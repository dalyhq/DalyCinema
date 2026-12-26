package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import coil3.request.crossfade
import rest.daly.cinema.app.LocalApp

/** Немного постоянных ширин, чтобы кеш сервера и устройства не дробился */
fun pictureStep(px: Float): Int = intArrayOf(160, 320, 480, 640, 960, 1280, 1920, 2560).firstOrNull { it >= px } ?: 3840

/**
 * Картинка сервера, заполняющая место. Без картинки — тихая подложка со знаком. `width` — ширина на экране: по ней выбирается размер.
 * Скачанное на устройство приходит сюда адресом `file:`. `veiled` — «Без спойлеров»: кадр угадывается, но ничего не выдаёт.
 */
@Composable
fun Picture(path: String?, width: Dp, modifier: Modifier = Modifier, symbol: Boolean = true, fit: ContentScale = ContentScale.Crop, align: Alignment = Alignment.Center, fill: Color = Color.ink2, veiled: Boolean = false) {
    val api = LocalApp.current.api
    val px = with(LocalDensity.current) { width.toPx() }
    val url = remember(path, api?.base, px) { if (path?.startsWith("file:") == true) path else api?.image(path, pictureStep(px)) }
    var shown by remember(url) { mutableStateOf(false) }
    Box(modifier.background(fill), Alignment.Center) {
        if (symbol && !shown) Glyph(40.dp, color = Color.fill1)
        if (url != null) AsyncImage(
            ImageRequest.Builder(LocalContext.current).data(url).crossfade(240).build(), null,
            Modifier.fillMaxSize().then(if (veiled) Modifier.veil() else Modifier), alignment = align, contentScale = fit, onSuccess = { shown = true },
        )
    }
}

/** Размытие есть с Android 12; раньше кадр просто темнеет почти до чёрного */
private fun Modifier.veil() = blur(20.dp).drawWithContent {
    drawContent()
    drawRect(Color.Black.copy(alpha = if (android.os.Build.VERSION.SDK_INT >= 31) 0.25f else 0.92f))
}

/** Человек: картинка или первая буква имени */
@Composable
fun Avatar(name: String, url: String?, size: Dp = 36.dp, modifier: Modifier = Modifier) = Box(modifier.size(size).clip(CircleShape).background(Color.ink3), Alignment.Center) {
    if (url != null) Picture(url, size, Modifier.fillMaxSize(), symbol = false, fill = Color.ink3)
    else Txt(name.take(1).uppercase(), (size.value * 0.42f).toInt(), Semi, color = Color.text2, fixed = true)
}
