package rest.daly.cinema.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import kotlin.math.abs
import rest.daly.cinema.R
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.HallRoom
import rest.daly.cinema.core.HallScreen
import rest.daly.cinema.core.HallSettings
import rest.daly.cinema.core.L
import rest.daly.cinema.hall.hallSettings
import rest.daly.cinema.hall.saveHall

internal val hallIcon get() = R.drawable.ic_hall
internal fun LazyListScope.hall(app: AppModel) { item { HallPart() } }

/** Ползунки остались в самом зале: там видно, что меняется. Здесь — готовые ступени, ближайшая к тому, что выставлено */
private fun nearest(value: Double, steps: List<Double>) = steps.minBy { abs(it - value) }

/** Те же настройки, что в панели «Экран и зал», но до фильма */
@Composable
private fun HallPart() {
    val prefs = LocalApp.current.prefs
    var s by remember { mutableStateOf(prefs.hallSettings()) }
    fun set(next: HallSettings) { s = next; prefs.saveHall(next) }
    fun screen(next: HallScreen) = set(s.copy(screen = next))
    Column {
        Toggle(L("Сразу в\u00A0кинозал"), s.auto, L("Фильм открывается на\u00A0большом экране, а\u00A0не\u00A0в\u00A0окне")) { set(s.copy(auto = it)) }
        FormHead(L("Вокруг"))
        Pick(L("Обстановка"), s.room, listOf(HallRoom.mine to L("Комната"), HallRoom.hall to L("Зал"), HallRoom.dark to L("Темнота"))) { set(s.copy(room = it)) }
        if (s.room == HallRoom.mine) {
            val dims = listOf(0.0 to L("Нет"), 0.4 to L("Слегка"), 0.7 to L("Сильно"), 1.0 to L("Полностью"))
            Pick(L("Затемнение комнаты"), nearest(s.dim, dims.map { it.first }), dims) { set(s.copy(dim = it)) }
        }
        FormHead(L("Экран"))
        val sizes = listOf(35.0 to L("Небольшой"), 50.0 to L("Средний"), 65.0 to L("Большой"), 80.0 to L("Огромный"))
        Pick(L("Размер"), nearest(s.screen.span, sizes.map { it.first }), sizes) { screen(s.screen.wide(it)) }
        Toggle(L("Изогнутый экран"), s.screen.curved) { screen(s.screen.copy(curved = it)) }
        Toggle(L("Смотреть лёжа"), s.screen.overhead, L("Экран висит над\u00A0вами")) { screen(s.screen.lying()) }
        FormHead(L("Субтитры и\u00A0звук"))
        val words = listOf(1.0 to L("Обычный"), 1.3 to L("Крупный"), 1.6 to L("Очень крупный"))
        Pick(L("Размер субтитров"), nearest(s.words, words.map { it.first }), words) { set(s.copy(words = it)) }
        Toggle(L("Звук от\u00A0экрана"), s.placed, L("Повернёте голову\u00A0— звук останется у\u00A0экрана")) { set(s.copy(placed = it)) }
        FormHead(L("Управление в\u00A0зале"))
        FactRow(L("Пауза"), value = L("курок или щипок"))
        FactRow(L("Перемотка на\u00A010\u00A0секунд"), value = L("стик вбок"))
        FactRow(L("Громкость"), value = L("стик вверх и\u00A0вниз"))
        FactRow(L("Передвинуть экран"), value = L("взять и\u00A0вести"))
        FactRow(L("Поставить перед собой"), value = L("нажать стик"))
        FactRow(L("Вернуться в\u00A0окно"), value = L("кнопка\u00A0B"))
        if (s != HallSettings(auto = s.auto)) FormRow(L("Вернуть как было"), { set(HallSettings(auto = s.auto)) }, arrow = false)
    }
}
