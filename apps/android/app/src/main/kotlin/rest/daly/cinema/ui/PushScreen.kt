package rest.daly.cinema.ui

import android.Manifest
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.TimePicker
import androidx.compose.material3.TimePickerDefaults
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import java.time.Instant
import java.time.ZoneId
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.NotifySettings
import rest.daly.cinema.core.body

/** Уведомления на устройстве: включить, о чём и когда. То, о чём сообщать, — общее для всех устройств человека */
@Composable
fun PushScreen() {
    val app = LocalApp.current
    val c = LocalContext.current
    val push = app.push
    val wishes = app.me?.settings?.notify ?: NotifySettings()
    fun save(n: NotifySettings) {
        val quiet = n.quiet?.let { mapOf("from" to it.from, "to" to it.to, "zone" to (it.zone ?: ""), "offset" to (it.offset ?: 0)) }
        app.updateSettings(body("notify" to mapOf("off" to (n.off ?: emptyList<String>()), "quiet" to quiet)))
    }
    // Разрешения просим только здесь и только по нажатию
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { push.turn(true) }
    // Какой конец тихих часов меняют: начало или конец
    var clock by remember { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(Unit) { push.load() }
    LifecycleResumeEffect(Unit) { push.look(); onPauseOrDispose {} }

    Screen(L("Уведомления"), column = Metrics.column) {
        item("on") {
            Column {
                Toggle(L("Уведомления на\u00A0это устройство"), push.on) { v ->
                    push.look()
                    if (v && !push.allowed && Build.VERSION.SDK_INT >= 33) ask.launch(Manifest.permission.POST_NOTIFICATIONS) else push.turn(v)
                }
                Foot(if (push.denied) L("Уведомления запрещены в\u00A0настройках системы. Разрешите их там и\u00A0включите ещё раз.") else L("Придут, даже когда приложение закрыто, но\u00A0с\u00A0задержкой до\u00A015\u00A0минут."))
                if (push.denied) FormRow(L("Открыть настройки"), { c.startActivity(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, c.packageName)) }, arrow = false)
                if (push.on) FormRow(L("Проверить"), { app.go { push.test() } }, arrow = false)
            }
        }
        if (push.on || push.others.isNotEmpty()) {
            item("what") {
                Column {
                    FormHead(L("О чём сообщать"))
                    for (t in app.me?.let(push::topics).orEmpty()) Toggle(t.name, wishes.wants(t.kinds)) { save(wishes.set(t.kinds, it)) }
                    Foot(L("На\u00A0устройства. В\u00A0колокольчике останется всё."))
                }
            }
            item("quiet") {
                Column(Modifier.padding(top = 12.dp)) {
                    val q = wishes.quiet
                    Toggle(L("Тихие часы"), q != null) { save(wishes.copy(quiet = if (it) hours("23:00", "08:00") else null)) }
                    if (q != null) {
                        FormRow(L("С"), { clock = true }, note = q.from, arrow = false)
                        FormRow(L("До"), { clock = false }, note = q.to, arrow = false)
                    }
                    Foot(L("Всё, что придёт за\u00A0это время, покажем после."))
                }
            }
        }
        if (push.others.isNotEmpty()) item("others") {
            Column {
                FormHead(L("Где ещё включены"))
                for (d in push.others) {
                    FormRow(d.name, { app.go { push.remove(d) } }, sub = d.error?.let { L("Не дошло: %@", it) } ?: L("Было на связи %@", Format.ago(d.lastSeenAt)), note = L("Убрать"), arrow = false)
                }
            }
        }
    }
    val q = wishes.quiet
    if (q != null) when (clock) {
        true -> ClockPanel(L("С"), q.from, { clock = null }) { save(wishes.copy(quiet = hours(it, q.to))) }
        false -> ClockPanel(L("До"), q.to, { clock = null }) { save(wishes.copy(quiet = hours(q.from, it))) }
        null -> {}
    }
}

@Composable
private fun Foot(text: String) = Txt(text, 13, modifier = Modifier.padding(top = 8.dp, bottom = 8.dp), color = Color.text3)

private fun hours(from: String, to: String): NotifySettings.Quiet {
    val zone = ZoneId.systemDefault()
    return NotifySettings.Quiet(from, to, zone.id, zone.rules.getOffset(Instant.now()).totalSeconds / 60)
}

/** Время — привычными часами системы, а вокруг них обычный лист */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ClockPanel(name: String, at: String, onClose: () -> Unit, set: (String) -> Unit) = Panel(name, onClose, full = true, scroll = false) {
    val m = NotifySettings.minutes(at)
    val state = rememberTimePickerState(m / 60, m % 60, is24Hour = true)
    val place = Modifier.align(Alignment.CenterHorizontally).weight(1f, fill = false)
    val colors = TimePickerDefaults.colors(
        clockDialColor = Color.fill1, clockDialSelectedContentColor = Color.Black, selectorColor = Color.amber,
        timeSelectorSelectedContainerColor = Color.fill3, timeSelectorSelectedContentColor = Color.amber,
    )
    TimePicker(state, place, colors)
    PlayButton(L("Готово"), { set(NotifySettings.clock(state.hour * 60 + state.minute)); onClose() }, Modifier.fillMaxWidth(), wide = true)
}
