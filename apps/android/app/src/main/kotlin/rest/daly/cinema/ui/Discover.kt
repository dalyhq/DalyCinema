package rest.daly.cinema.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.Dp
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.toggleWait
import rest.daly.cinema.app.waiting
import rest.daly.cinema.core.*

/** Карточка из всего кино; тихая отметка — «есть на сервере». telling — под названием сказать, почему советуем */
@Composable
fun DiscoverCard(item: DiscoverItem, width: Dp = Metrics.poster, still: Boolean = false, telling: Boolean = false, onFocus: BackdropFocus? = null) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val dub = item.dub?.shown(app.me?.features)
    // Подпись одна: где важна причина, там причина
    val told = if (telling) item.reason else null
    val sub = item.premiere?.date() ?: listOfNotNull(Format.kind(item.kind, item.anime), item.year?.toString()).joinToString(" · ")
    MediaCard(
        if (still) item.backdropUrl ?: item.posterUrl else item.posterUrl ?: item.backdropUrl, width, if (still) 16f / 9 else 2f / 3, item.title, told ?: if (dub == null) sub else item.year?.toString(), { open(item) },
        label = "${item.title}, $sub" + (if (item.available) L(", есть на сервере") else "") + (dub?.let { ", ${it.label}" } ?: "") + (item.why?.let { ". $it" } ?: ""), dub = dub.takeIf { told == null },
        onLong = { app.glancing = GlanceAsk(GlanceItem(TitleCard(item), item), open) }, onFocus = onFocus?.let { { it(item.backdropUrl) } },
    ) { if (item.available) CornerMark(Ic.playCircle); WaitBell(item) }
}

/** Меню карточки из всего кино */
fun discoverItems(app: AppModel, open: Open, d: DiscoverItem, target: PlayTarget? = null): List<Item> = buildList {
    val id = d.titleId
    if (d.available && id != null) add(playItem(app, id, target))
    else if (app.me?.canFind == true) add(Item(L("Найти раздачу"), Ic.search) { open(d, releases = true) })
    add(Item(L("Подробнее"), Ic.info) { open(d) })
    val listed = app.inList(d)
    add(Item(if (listed) L("Убрать из списка") else L("В список"), if (listed) Ic.minus else Ic.plus) { app.go { app.toggleList(d) } })
    d.premiere?.let { p ->
        val on = app.waiting(app.titleId(d), p)
        add(Item(if (on) L("Не\u00A0сообщать о\u00A0выходе") else L("Сообщить, когда выйдет"), if (on) Ic.bellOff else Ic.bell) { app.go { app.toggleWait(d) } })
    }
    // Почему это здесь — в самом меню: подпись под карточкой осталась бы короткой и чистой
    d.why?.let { add(Item(it, head = true)) }
    add(Item(L("Больше такого"), Ic.like) { app.go { app.answer(d, AppModel.Answer.more) } })
    add(Item(L("Меньше такого"), Ic.dislike) { app.go { app.answer(d, AppModel.Answer.less) } })
    add(Item(L("Не показывать"), Ic.eyeOff) { app.go { app.answer(d, AppModel.Answer.hide) } })
}
