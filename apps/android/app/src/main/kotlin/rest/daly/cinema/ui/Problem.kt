package rest.daly.cinema.ui

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.util.Base64
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.graphics.scale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.encodeToJsonElement
import kotlinx.serialization.json.jsonObject
import rest.daly.cinema.app.About
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Letter
import rest.daly.cinema.core.Steps
import rest.daly.cinema.core.Wire
import java.io.ByteArrayOutputStream

/** Настройки → Аккаунт → «Сообщить о проблеме». Старый сервер и гость такого не умеют — строки нет */
@Composable
fun ProblemScreen() {
    val app = LocalApp.current
    val back = LocalBack.current
    var text by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    val context = LocalContext.current
    /** base64 и то же картинкой */
    var shot by remember { mutableStateOf<Pair<String, ImageBitmap>?>(null) }
    val photo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { u ->
        if (u != null) app.go { shot = withContext(Dispatchers.IO) { snapshot(context, u) } ?: run { app.say(L("Не получилось открыть картинку")); null } }
    }
    fun send() {
        busy = true
        app.go {
            try {
                app.api?.call("POST", "/api/problems", Wire.json.encodeToJsonElement(Letter(text.trim(), About.version, About.system, Steps.place, Steps.all, shot?.first)).jsonObject)
                app.say(L("Спасибо, сообщение отправлено"))
                back?.invoke()
            } catch (e: ApiError) { app.handle(e) } finally { busy = false }
        }
    }
    Screen(L("Сообщить о\u00A0проблеме"), column = Metrics.column) {
        item {
            Column(Modifier.padding(top = 12.dp), Arrangement.spacedBy(18.dp)) {
                InputField(text, { text = it }, L("Что случилось"), hint = L("Что вы\u00A0делали и\u00A0что пошло не\u00A0так"), limit = 2000, lines = 8)
                // У телевизора своих снимков нет, выбирать не из чего
                if (!Metrics.tv) {
                    val s = shot
                    if (s == null) TextButton(L("Приложить снимок экрана"), { photo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }, icon = Ic.image)
                    else Row(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalAlignment = Alignment.CenterVertically) {
                        Image(s.second, null, Modifier.heightIn(max = 120.dp).widthIn(max = 160.dp).clip(RoundedCornerShape(8.dp)))
                        TextButton(L("Убрать"), { shot = null }, quiet = true)
                    }
                }
                Txt(
                    if (app.me?.problems == "developers" && app.settings?.shareProblems != false) L("Сообщение увидят администратор и\u00A0разработчики. Версия и\u00A0последние шаги добавятся сами. Имена, адреса и\u00A0названия фильмов мы\u00A0вырезаем, но\u00A0лучше их\u00A0не\u00A0писать.")
                    else L("Сообщение увидит администратор сервера."),
                    13, color = Color.text3,
                )
                if (shot != null) Txt(L("Снимок уйдёт как есть: проверьте, что на\u00A0нём нет лишнего."), 13, color = Color.text3)
                PlayButton(L("Отправить"), { send() }, enabled = text.isNotBlank(), busy = busy)
            }
        }
    }
}

/** Небольшой JPEG без сведений о съёмке */
private fun snapshot(c: Context, u: Uri): Pair<String, ImageBitmap>? = runCatching {
    val data = c.contentResolver.openInputStream(u)?.use { it.readBytes() } ?: return null
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }.also { BitmapFactory.decodeByteArray(data, 0, data.size, it) }
    val long = maxOf(size.outWidth, size.outHeight)
    // Огромный снимок не поместился бы в память целиком
    val b = BitmapFactory.decodeByteArray(data, 0, data.size, BitmapFactory.Options().apply { inSampleSize = (long / 3200).coerceAtLeast(1) }) ?: return null
    val k = minOf(1f, 1600f / maxOf(b.width, b.height))
    val small = b.scale((b.width * k).toInt().coerceAtLeast(1), (b.height * k).toInt().coerceAtLeast(1))
    val out = ByteArrayOutputStream().also { small.compress(Bitmap.CompressFormat.JPEG, 85, it) }.toByteArray()
    Base64.encodeToString(out, Base64.NO_WRAP) to small.asImageBitmap()
}.getOrNull()
