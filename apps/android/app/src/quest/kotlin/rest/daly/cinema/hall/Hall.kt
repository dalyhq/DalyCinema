package rest.daly.cinema.hall

import android.content.SharedPreferences
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import kotlinx.serialization.json.Json
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.core.HallForm
import rest.daly.cinema.core.HallScreen
import rest.daly.cinema.core.HallSettings
import rest.daly.cinema.core.Playback
import rest.daly.cinema.core.PlaybackSession
import rest.daly.cinema.player.PlayerModel

/** Что открыто справа от экрана */
enum class HallSide { Tracks, Episodes, Together, Player, Room }

private val json = Json { ignoreUnknownKeys = true; encodeDefaults = true }
private inline fun <reified T> SharedPreferences.read(key: String): T? = getString(key, null)?.let { runCatching { json.decodeFromString<T>(it) }.getOrNull() }
/** Одно и то же в зале и в разделе настроек */
internal fun SharedPreferences.hallSettings(): HallSettings = read("hall") ?: HallSettings()
internal fun SharedPreferences.saveHall(s: HallSettings) = edit { putString("hall", json.encodeToString(HallSettings.serializer(), s)) }

/** Состояние кинозала: что запомнено, что видно, что открыто. Рисуют его панели, а расставляет `CinemaActivity` */
class Hall(val app: AppModel, val player: PlayerModel) {
    var settings by mutableStateOf(app.prefs.hallSettings())
        private set
    fun change(run: (HallSettings) -> HallSettings) { settings = run(settings) }
    fun screen(run: (HallScreen) -> HallScreen) = change { it.copy(screen = run(it.screen).sane()) }
    /** Ползунок и рука меняют всё десятки раз в секунду: пишем, когда отпустили */
    fun save() = app.prefs.saveHall(settings)

    /** Каким показан кадр. Выбрал человек — помним для этого тайтла, иначе решают имя и размер файла */
    var form by mutableStateOf(HallForm())
        private set
    private fun key(s: PlaybackSession) = "hall.form.${s.title.id}"
    fun meet(s: PlaybackSession) { form = app.prefs.read(key(s)) ?: s.version.form }
    fun show(f: HallForm) {
        val s = player.session ?: return
        form = f
        app.prefs.edit { if (f == s.version.form) remove(key(s)) else putString(key(s), json.encodeToString(HallForm.serializer(), f)) }
    }

    var bar by mutableStateOf(true)
    var side by mutableStateOf<HallSide?>(null)
    /** Растёт с каждым движением: пульт гаснет, когда долго ничего не трогали */
    var wake by mutableIntStateOf(0)
        private set
    fun show() { bar = true; wake++ }
    fun open(s: HallSide) { side = if (side == s) null else s; show() }
    /** Полосу времени ведут прямо сейчас */
    var scrub by mutableStateOf<Int?>(null)
    /** Пульт на виду: сам, или в нём появилось что предложить */
    val barSeen get() = bar || volume != null || player.notice != null || player.offer is Playback.Offer.Next || player.offer is Playback.Offer.Skip && player.offerFresh || player.phase is PlayerModel.Phase.Failed
    /** Громкость, пока её меняют: 0…100 */
    var volume by mutableStateOf<Int?>(null)
    /** Экран держат рукой */
    var held by mutableStateOf(false)
}
