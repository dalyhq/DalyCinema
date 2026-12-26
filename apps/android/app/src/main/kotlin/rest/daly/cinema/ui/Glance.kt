package rest.daly.cinema.ui

import androidx.annotation.OptIn
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.ui.compose.PlayerSurface
import androidx.media3.ui.compose.SURFACE_TYPE_TEXTURE_VIEW
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.RecallAsk
import rest.daly.cinema.app.Route
import rest.daly.cinema.core.*

/** Карточка, которую рассматривают, не открывая. `wide` — из всего кино: на сервере может и не быть; `target` — что запустит кнопка, если уже известно */
data class GlanceItem(val card: TitleCard, val wide: DiscoverItem? = null, val target: PlayTarget? = null)

/**
 * Долгое нажатие на карточку. `open` — раздел, из которого смотрят; `onRemove` — карточка внутри подборки: её можно оттуда убрать; `more` — ещё пункты меню.
 * `items` — своё меню вместо обычного (первый пункт со значком просмотра становится главной кнопкой), `about` — своя строка сведений
 */
class GlanceAsk(
    val item: GlanceItem, val open: Open, val onRemove: (() -> Unit)? = null, val more: List<Item> = emptyList(),
    val items: ((TitleCard) -> List<Item>)? = null, val about: String? = null,
)

fun continueItems(app: AppModel, open: Open, x: ContinueItem): List<Item> = listOfNotNull(
    Item(Format.play(x.target), Ic.play) { app.play(x.target) }, recallItem(app, x.target, x.title.title),
    Item(L("Подробнее"), Ic.info) { open(Route.Title(x.title.id, x.title)) },
    Item(L("Отметить просмотренным"), Ic.checkCircle) { app.go { app.setWatched(x.title.id, true, episodeId = x.target.episodeId) } },
    Item(L("Убрать из «Продолжить»"), Ic.xCircle) { app.go { app.hideFromContinue(x.title.id) } },
)

fun playItem(app: AppModel, id: String, target: PlayTarget?) = Item(target?.let(Format::play) ?: L("Смотреть"), Ic.play) { if (target != null) app.play(target) else app.play(PlaybackRequest(titleId = id)) }

/** Меню тайтла с сервера */
fun titleItems(app: AppModel, open: Open, c: TitleCard, target: PlayTarget? = null, onRemove: (() -> Unit)? = null): List<Item> = buildList {
    add(playItem(app, c.id, target))
    recallItem(app, target, c.title)?.let(::add)
    add(Item(L("Подробнее"), Ic.info) { open(Route.Title(c.id, c)) })
    val listed = app.inList(c); val liked = app.liked(c.id, c.liked)
    add(Item(if (listed) L("Убрать из списка") else L("В список"), if (listed) Ic.minus else Ic.plus) { app.go { app.setInList(c.id, !listed) } })
    add(Item(if (liked) L("Больше не нравится") else L("Нравится"), if (liked) Ic.likeFill else Ic.like) { app.go { app.toggleLike(GlanceItem(c), liked) } })
    add(Item(if (c.watched) L("Снять отметку о просмотре") else L("Отметить просмотренным"), if (c.watched) Ic.checkCircleFill else Ic.checkCircle) { app.go { app.setWatched(c.id, !c.watched) } })
    add(Item(L("В\u00A0подборку…"), Ic.addTo) { app.collecting = c })
    add(Item(L("Посоветовать другу…"), Ic.send) { app.advising = c })
    if (onRemove != null) add(Item(L("Убрать из\u00A0подборки"), Ic.minusCircle, run = onRemove))
}

/** Картинка, сведения, просмотр и всё, что можно сделать с карточкой: лист на телефоне, окно на планшете, меню на телевизоре */
@Composable
fun GlanceSheet(ask: GlanceAsk, onClose: () -> Unit) {
    val app = LocalApp.current
    val x = ask.item
    var glance by remember(ask) { mutableStateOf<Glance?>(null) }
    LaunchedEffect(ask) {
        val id = (if (x.wide != null) app.titleId(x.wide) else x.card.id)?.ifEmpty { null } ?: return@LaunchedEffect
        // Старый сервер не ответит — останется то, что известно и без него
        try { glance = app.api?.get("/api/titles/$id/glance") } catch (_: ApiError) {}
    }
    val card = glance?.card ?: x.card
    val target = glance?.target ?: x.target
    val menu = (ask.items?.invoke(card) ?: if (x.wide != null) discoverItems(app, ask.open, x.wide, target) else titleItems(app, ask.open, card, target, ask.onRemove)) + ask.more
    if (Metrics.tv) return Panel("", onClose) {
        // Долгое нажатие ещё держат: его повторы и отпускание — не выбор первого пункта
        var held by remember { mutableStateOf(true) }
        Column(Modifier.onPreviewKeyEvent { e ->
            val fresh = e.type == KeyEventType.KeyDown && e.nativeKeyEvent.repeatCount == 0
            if (held && fresh) held = false
            held
        }) {
            Row(Modifier.padding(start = 16.dp, bottom = 18.dp), Arrangement.spacedBy(20.dp), Alignment.CenterVertically) {
                GlanceArt(x, target, 230.dp, Modifier.clip(RoundedCornerShape(Metrics.radius)))
                GlanceFacts(card, target, ask.about, 2)
            }
            Items(menu, onClose, first = true)
        }
    }
    val main = menu.first()
    Panel("", onClose, full = true, scroll = false) {
        // Кадр во всю ширину листа: поля ему не нужны
        Column(Modifier.fillMaxWidth().weight(1f, fill = false).verticalScroll(rememberScrollState())) {
            // Телефон на боку: кадр сбоку, иначе кнопка просмотра уйдёт за край
            if (LocalSpace.current.low) Row(Modifier.padding(bottom = 16.dp), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
                GlanceArt(x, target, 200.dp, Modifier.clip(RoundedCornerShape(10.dp)), glance?.trailer)
                GlanceFacts(card, target, ask.about, 2)
            } else {
                BoxWithConstraints { GlanceArt(x, target, maxWidth, Modifier.clip(RoundedCornerShape(10.dp)), glance?.trailer) }
                Column(Modifier.padding(top = 14.dp, bottom = 16.dp)) { GlanceFacts(card, target, ask.about, 3) }
            }
            if (main.icon == Ic.play) PlayButton(main.text, { onClose(); main.run() }, icon = Ic.play, wide = true) else GhostButton(main.text, { onClose(); main.run() }, icon = main.icon, wide = true)
            // Пункты стоят вровень с текстом над ними
            Column(Modifier.padding(top = 8.dp).layout { m, c ->
                val side = 16.dp.roundToPx()
                val p = m.measure(c.copy(minWidth = c.maxWidth + side * 2, maxWidth = c.maxWidth + side * 2))
                layout(c.maxWidth, p.height) { p.place(-side, 0) }
            }) { Items(menu.drop(1), onClose) }
        }
    }
}

@Composable
private fun GlanceArt(x: GlanceItem, target: PlayTarget?, width: Dp, modifier: Modifier, trailer: Glance.Trailer? = null) = Box(modifier.size(width, minOf(width * 9 / 16, LocalSpace.current.height * 0.42f))) {
    Picture(x.card.backdrop ?: x.card.poster, width, Modifier.fillMaxSize())
    if (trailer != null && !stillMotion()) TrailerView(trailer.url)
    if (target != null && target.positionMs > 0) ProgressLine(target.progress, Modifier.align(Alignment.BottomCenter).padding(12.dp))
}

@Composable
private fun GlanceFacts(card: TitleCard, target: PlayTarget?, about: String?, lines: Int) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    Txt(card.title, 19, Semi, Modifier.semantics { heading() }, color = Color.text1, lines = 3)
    if (card.id.isNotEmpty() || card.year != null) MetaLine(card, genres = 1)
    if (about != null) Txt(about, 14, color = Color.text2)
    else if (target != null && target.positionMs > 0) Txt(listOfNotNull(Format.place(target), Format.left(target.leftMs)).joinToString(" · ").replaceFirstChar { it.uppercase() }, 14, color = Color.text2)
    card.overview?.let { Txt(it, 13, color = Color.text3, lines = lines, line = 1.4f) }
}

/** Трейлер по кругу и без звука: чужую музыку он не останавливает. До первого кадра видна картинка под ним */
@OptIn(UnstableApi::class)
@Composable
private fun TrailerView(path: String) {
    val api = LocalApp.current.api ?: return
    val context = LocalContext.current
    var shown by remember(path) { mutableStateOf(false) }
    val player = remember(path) {
        val data = OkHttpDataSource.Factory(api.http).apply { api.token?.let { setDefaultRequestProperties(mapOf("Authorization" to "Bearer $it")) } }
        ExoPlayer.Builder(context).setMediaSourceFactory(DefaultMediaSourceFactory(data)).build().apply {
            trackSelectionParameters = trackSelectionParameters.buildUpon().setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, true).build()
            repeatMode = Player.REPEAT_MODE_ONE
            addListener(object : Player.Listener { override fun onRenderedFirstFrame() { shown = true } })
            api.resolve(path)?.let { setMediaItem(MediaItem.fromUri(it.toString())); prepare(); play() }
        }
    }
    DisposableEffect(player) { onDispose { player.release() } }
    val fade by animateFloatAsState(if (shown) 1f else 0f, tween(300), label = "")
    PlayerSurface(player, Modifier.fillMaxSize().graphicsLayer { alpha = fade }.clearAndSetSemantics {}, SURFACE_TYPE_TEXTURE_VIEW)
}
