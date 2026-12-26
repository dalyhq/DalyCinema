package rest.daly.cinema.ui

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import coil3.request.crossfade
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.TitleCard

/** Крупное название — всегда целиком: у ранобэ бывает в сотню знаков, и оно важнее кегля */
@Composable
fun Heading(text: String, size: Int, modifier: Modifier = Modifier) =
    Txt(text, (size * Format.headingScale(text)).toInt(), Bold, modifier.semantics { heading() }, line = 1.08f)

/** Название тайтла: картинкой, если она есть у провайдера, иначе — крупным текстом. В `logo` картинка вписывается */
@Composable
fun TitleHeading(card: TitleCard, size: Int, logo: DpSize, modifier: Modifier = Modifier) {
    val api = LocalApp.current.api
    val px = with(LocalDensity.current) { logo.width.toPx() }
    val url = remember(card.logo, api?.base) { api?.image(card.logo, pictureStep(px)) }
    // Эту картинку получить не вышло
    var broken by remember(url) { mutableStateOf(false) }
    if (url == null || broken) return Heading(card.title, size, modifier)
    var shape by remember(url) { mutableStateOf<DpSize?>(null) }
    Box(modifier.semantics { heading(); contentDescription = card.title }, Alignment.BottomStart) {
        AsyncImage(
            ImageRequest.Builder(LocalContext.current).data(url).crossfade(240).build(), null,
            shape?.let { Modifier.size(it) } ?: Modifier.width(logo.width).height(logo.height * 0.7f), contentScale = ContentScale.Fit, alignment = Alignment.BottomStart, onError = { broken = true },
            onSuccess = { s ->
                val w = s.result.image.width.coerceAtLeast(1); val h = s.result.image.height.coerceAtLeast(1)
                val k = minOf(logo.width.value / w, logo.height.value / h)
                shape = DpSize((w * k).dp, (h * k).dp)
            },
        )
    }
}

/** Описание в несколько строк; «Читать дальше» — только когда текст не поместился. На телевизоре длинное открывается поверх экрана */
@Composable
fun Overview(text: String, size: Int = 16, lines: Int = 3, modifier: Modifier = Modifier) {
    var open by rememberSaveable { mutableStateOf(false) }
    var cut by remember(text) { mutableStateOf(false) }
    val style: TextStyle = onest(size, line = 1.45f)
    Column(modifier.animateContentSize()) {
        androidx.compose.foundation.text.BasicText(
            text, style = style.copy(color = Color.text2), overflow = TextOverflow.Ellipsis, maxLines = if (open && !Metrics.tv) Int.MAX_VALUE else lines,
            onTextLayout = { if (it.hasVisualOverflow) cut = true },
        )
        if (cut) TextButton(if (open && !Metrics.tv) L("Свернуть") else L("Читать дальше"), { open = !open })
    }
    if (Metrics.tv && open) Panel("", { open = false }) { Txt(text, size + 2, color = Color.text2, line = 1.5f) }
}
