package rest.daly.cinema.ui

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.net.Uri
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.core.content.FileProvider
import androidx.core.content.res.ResourcesCompat
import androidx.core.graphics.createBitmap
import androidx.core.graphics.withClip
import androidx.core.graphics.withTranslation
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.toBitmap
import java.io.File
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import rest.daly.cinema.R
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.RecapCard

/** Вертикальная картинка 1080 × 1920: под истории и переписку */
class RecapPicture private constructor(private val title: String, private val uri: Uri) {
    fun share(c: Context) {
        val send = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, uri).putExtra(Intent.EXTRA_TITLE, title).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        // По вложению система показывает саму картинку над списком приложений
        send.clipData = ClipData.newUri(c.contentResolver, title, uri)
        c.startActivity(Intent.createChooser(send, null))
    }

    companion object {
        private const val W = 1080
        private const val H = 1920
        private const val SIDE = 88f
        private const val ROOM = W - SIDE * 2

        /** Рисуется разом, поэтому постеры загружаются до этого */
        suspend fun make(c: Context, api: Api?, card: RecapCard): RecapPicture? {
            val posters = card.items.take(3).map { x ->
                api?.image(x.poster, 640)?.let { (SingletonImageLoader.get(c).execute(ImageRequest.Builder(c).data(it).size(720, 1080).allowHardware(false).build()) as? SuccessResult)?.image?.toBitmap() }
            }
            val title = listOfNotNull("DalyCinema", card.value).joinToString(" — ")
            return withContext(Dispatchers.IO) {
                val frame = createBitmap(W, H)
                Canvas(frame).draw(c, card, posters)
                val file = File(c.cacheDir, "share").apply { mkdirs() }.resolve(title.replace(Regex("[/\\\\:]"), " ") + ".png")
                // Нет места на устройстве — делиться нечем, но рассказ от этого не ломается
                try { file.outputStream().use { frame.compress(Bitmap.CompressFormat.PNG, 100, it) } } catch (_: IOException) { return@withContext null }
                RecapPicture(title, FileProvider.getUriForFile(c, "${c.packageName}.share", file))
            }
        }

        /** Раскладка — как у сайта (`utils/recap.ts`): итог, главный постер и два рядом, факты, знак */
        private fun Canvas.draw(c: Context, card: RecapCard, posters: List<Bitmap?>) {
            fun face(id: Int) = ResourcesCompat.getFont(c, id)
            fun pen(id: Int, size: Float, ink: Color) = TextPaint(Paint.ANTI_ALIAS_FLAG).apply { typeface = face(id); textSize = size; color = ink.toArgb() }
            /** Абзац; возвращает, где он кончился */
            fun words(text: String, p: TextPaint, x: Float, y: Float, width: Float): Float {
                val l = StaticLayout.Builder.obtain(text, 0, text.length, p, width.toInt()).setAlignment(Layout.Alignment.ALIGN_NORMAL).setIncludePad(false).build()
                withTranslation(x, y) { l.draw(this) }
                return y + l.height
            }
            drawColor(Color.Black.toArgb())
            var y = 120f
            card.top?.let { y = words(it, pen(R.font.onest_medium, 36f, Color.text3), SIDE, y, ROOM) + 16 }
            card.value?.let {
                val h = Headline.fit(it, face(R.font.onest_bold), 150f, ROOM, 330f, 40f)
                val p = Headline.paint(face(R.font.onest_bold), h.size).apply { color = Color.text1.toArgb() }
                val m = p.fontMetrics
                val step = h.size * Headline.STEP
                h.lines.forEachIndexed { i, s -> drawText(s, SIDE - h.leads[i], y + step * i + (step - m.ascent - m.descent) / 2, p) }
                y += step * h.lines.size + 52
            }
            if (posters.isNotEmpty()) y += mosaic(posters, y) + 64
            for (pair in card.facts.chunked(2)) {
                val wide = (ROOM - 44) / 2
                y = pair.mapIndexed { i, f ->
                    val x = SIDE + i * (wide + 44)
                    words(f.name, pen(R.font.onest_regular, 30f, Color.text3), x, words(f.value, pen(R.font.onest_semibold, 44f, Color.text1), x, y, wide) + 4, wide)
                }.max() + 35
            }
            logo(H - 90f, pen(R.font.onest_bold, 38f, Color.text1))
        }

        /** Возвращает высоту */
        private fun Canvas.mosaic(posters: List<Bitmap?>, top: Float): Float {
            val gap = ROOM / 44
            fun cell(b: Bitmap?, x: Float, y: Float, w: Float) {
                val r = RectF(x, y, x + w, y + w * 1.5f)
                withClip(Path().apply { addRoundRect(r, 14f, 14f, Path.Direction.CW) }) {
                    if (b == null) { drawColor(Color.ink3.toArgb()); withTranslation(r.centerX() - w / 6, r.centerY() - w / 6) { glyph(w / 3, Color.fill2) } } else {
                        val k = maxOf(r.width() / b.width, r.height() / b.height)
                        val (bw, bh) = b.width * k to b.height * k
                        drawBitmap(b, null, RectF(r.centerX() - bw / 2, r.centerY() - bh / 2, r.centerX() + bw / 2, r.centerY() + bh / 2), Paint(Paint.FILTER_BITMAP_FLAG))
                    }
                }
            }
            if (posters.size == 3) {
                val s = (ROOM - gap * (1 + 2f / 3)) / 3
                val big = 2 * s + gap * 2 / 3
                cell(posters[0], SIDE, top, big)
                cell(posters[1], SIDE + big + gap, top, s)
                cell(posters[2], SIDE + big + gap, top + s * 1.5f + gap, s)
                return big * 1.5f
            }
            val w = minOf((ROOM - gap * (posters.size - 1)) / posters.size, ROOM * 0.6f)
            posters.forEachIndexed { i, b -> cell(b, SIDE + i * (w + gap), top, w) }
            return w * 1.5f
        }

        /** Знак «Проектор» — тот же, что `Glyph` */
        private fun Canvas.glyph(size: Float, ink: Color) {
            val k = size / 100
            val p = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ink.toArgb(); strokeCap = Paint.Cap.ROUND; strokeJoin = Paint.Join.ROUND }
            p.strokeWidth = 10.5f * k
            drawLine(19 * k, 25 * k, 19 * k, 75 * k, p)
            p.strokeWidth = 8 * k; p.style = Paint.Style.FILL_AND_STROKE
            drawPath(Path().apply { moveTo(35 * k, 31 * k); lineTo(35 * k, 69 * k); lineTo(66 * k, 50 * k); close() }, p)
            p.style = Paint.Style.FILL
            drawCircle(82 * k, 50 * k, 7.5f * k, p)
        }
        private fun Canvas.logo(bottom: Float, p: TextPaint) {
            val side = 38 * 1.45f
            withTranslation(SIDE, bottom - side) { glyph(side, Color.amber) }
            val m = p.fontMetrics
            drawText("DalyCinema", SIDE + side + 19, bottom - side / 2 - (m.ascent + m.descent) / 2, p)
        }
    }
}
