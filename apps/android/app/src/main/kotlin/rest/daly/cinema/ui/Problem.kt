package rest.daly.cinema.ui

import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import rest.daly.cinema.BuildConfig
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.L
import rest.daly.cinema.core.body

/** Настройки → Аккаунт → «Сообщить о проблеме». Старый сервер и гость такого не умеют — строки нет */
@Composable
fun ProblemScreen() {
    val app = LocalApp.current
    val back = LocalBack.current
    var text by rememberSaveable { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    fun send() {
        busy = true
        app.go {
            try {
                app.api?.call("POST", "/api/problems", body("text" to text.trim(), "app" to BuildConfig.VERSION_NAME, "system" to "Android ${Build.VERSION.RELEASE}"))
                app.say(L("Спасибо, сообщение отправлено"))
                back?.invoke()
            } catch (e: ApiError) { app.handle(e) } finally { busy = false }
        }
    }
    Screen(L("Сообщить о\u00A0проблеме"), column = Metrics.column) {
        item {
            Column(Modifier.padding(top = 12.dp), Arrangement.spacedBy(18.dp)) {
                InputField(text, { text = it }, L("Что случилось"), hint = L("Что вы\u00A0делали и\u00A0что пошло не\u00A0так"), limit = 2000, lines = 8)
                Txt(
                    if (app.me?.problems == "developers" && app.settings?.shareProblems != false) L("Сообщение увидят администратор и\u00A0разработчики. Версия добавится сама. Имена, адреса и\u00A0названия фильмов мы\u00A0вырезаем, но\u00A0лучше их\u00A0не\u00A0писать.")
                    else L("Сообщение увидит администратор сервера."),
                    13, color = Color.text3,
                )
                PlayButton(L("Отправить"), { send() }, enabled = text.isNotBlank(), busy = busy)
            }
        }
    }
}
