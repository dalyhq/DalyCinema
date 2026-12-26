package rest.daly.cinema.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.Loader
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.Route
import rest.daly.cinema.app.act
import rest.daly.cinema.core.*

suspend fun myShows(api: Api, scope: Scope): List<MyShow> = try { api.get("/api/watching", "section" to scope.name) } catch (e: ApiError) {
    // Старый сервер этого не умеет
    if (e.isNotFound) emptyList() else throw e
}
/** Отложенное и брошенное уходят из «Моих сериалов» и «Продолжить» */
private suspend fun AppModel.shelve(id: String, status: String) = act { it.call("PUT", "/api/titles/$id/status", body("status" to status)) }

/** «Мои сериалы» сверху раздела */
@Composable
fun MyShowsRow(shows: List<MyShow>) = Shelf(L("Мои сериалы"), still = true) { cards(shows, { it.id }) { MyShowCard(it) } }

@Composable
fun MyShowCard(show: MyShow) {
    val app = LocalApp.current
    val open = LocalOpen.current
    val text = Format.show(show)
    val t = show.target
    val info = { open(Route.Title(show.id, show.title)) }
    MediaCard(
        show.still ?: show.title.backdrop ?: show.title.poster, Metrics.still, 16f / 9, show.title.title, Format.brief(show), { if (t != null) app.play(t) else info() },
        label = (if (t == null) "" else L("Смотреть, ")) + "${show.title.title}, ${text.sub}, ${text.note}",
        onLong = {
            app.glancing = GlanceAsk(GlanceItem(show.title, target = t), open, about = "${text.sub}\n${text.note}", items = { _ ->
                listOfNotNull(
                    t?.let { Item(Format.play(it), Ic.play) { app.play(it) } }, recallItem(app, t, show.title.title), Item(L("Подробнее"), Ic.info, run = info),
                    t?.episodeId?.let { Item(L("Отметить серию просмотренной"), Ic.checkCircle) { app.go { app.setWatched(show.id, true, episodeId = it) } } },
                    Item(L("Отложить"), Ic.pauseCircle) { app.go { app.shelve(show.id, "paused") } }, Item(L("Бросить"), Ic.xCircle) { app.go { app.shelve(show.id, "dropped") } },
                )
            })
        },
    ) {
        // Чего включить нельзя, то тише
        if (t == null) Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.45f))) else PlayMark(t)
    }
}

// Озвучка в «Аниме»

/** Вход к любимым студиям: на телевизоре — в шапке раздела */
@Composable
fun DubsButton() { val open = LocalOpen.current; Chip(L("Озвучка"), { open(Route.Studios) }, icon = Ic.mic, selected = null) }

/** Любимая студия понятна из просмотров: предложим отметить её. Отказ помнит сервер */
@Composable
fun DubAsk(mine: Loader<MyDubs>, studio: Studio) {
    val app = LocalApp.current
    fun answer(yes: Boolean) {
        val now = app.me?.settings ?: return
        mine.mutate { it.copy(suggest = null) }
        app.updateSettings(if (yes) body("audioStudios" to now.audioStudios + studio.id) else body("dubsDeclined" to now.dubsDeclined.orEmpty() + studio.id))
    }
    Column(Modifier.padding(horizontal = Metrics.pad).widthIn(max = Metrics.column)) {
        Txt(L("Вы\u00A0часто смотрите в\u00A0озвучке %@. Отмечать её и\u00A0сообщать о\u00A0новых сериях?", studio.name), 14, color = Color.text2)
        Row(Modifier.padding(top = if (Metrics.tv) 6.dp else 0.dp).offset(x = if (Metrics.tv) (-14).dp else 0.dp), Arrangement.spacedBy(if (Metrics.tv) 4.dp else 20.dp)) {
            TextButton(L("Отмечать"), { answer(true) })
            TextButton(L("Не\u00A0нужно"), { answer(false) }, quiet = true)
        }
    }
}
