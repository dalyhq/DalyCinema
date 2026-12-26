package rest.daly.cinema.player

import rest.daly.cinema.core.Format
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Quality

/** Что можно выбрать в «Качестве»: сами файлы и, для слабой сети, сжатие на сервере. Выбрано всегда одно */
class PictureChoice(val name: String, val meta: String?, val on: Boolean, val squeezed: Boolean, val pick: () -> Unit)

val PlayerModel.pictures: List<PictureChoice> get() {
    val s = session ?: return emptyList()
    // Один файл без сжатия: выбирать не из чего
    if (s.versions.size < 2 && s.qualities.size < 2) return emptyList()
    return s.versions.map { v ->
        PictureChoice(v.label, Format.versionMeta(v), s.quality == Quality.original && v.id == s.version.id, false) { if (v.id != s.version.id) choose(v) else if (s.quality != Quality.original) choose(Quality.original) }
    } + s.qualities.filter { it != Quality.original }.map { q -> PictureChoice(Format.quality(q), null, s.quality == q, true) { if (q != s.quality) choose(q) } }
}
val PlayerModel.picture: String get() = pictures.firstOrNull { it.on }?.name ?: ""
/** «До конца серии» — только у сериала */
val PlayerModel.sleepChoices: List<PlayerModel.Sleep> get() = PlayerModel.sleeps.filter { it != PlayerModel.Sleep.End || session?.episode != null }

fun Format.sleep(s: PlayerModel.Sleep): String = when (s) {
    PlayerModel.Sleep.Off -> L("Выключен")
    is PlayerModel.Sleep.Minutes -> L("%@\u00A0мин", s.n)
    PlayerModel.Sleep.End -> L("До конца серии")
}
