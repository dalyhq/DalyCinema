package rest.daly.cinema.ui

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.MediaDataSource
import android.media.MediaMetadataRetriever
import android.media.MediaPlayer
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.SingletonImageLoader
import coil3.compose.AsyncImage
import coil3.network.NetworkHeaders
import coil3.network.httpHeaders
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import java.io.ByteArrayOutputStream
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.app.words
import rest.daly.cinema.core.Api
import rest.daly.cinema.core.ApiError
import rest.daly.cinema.core.Format
import rest.daly.cinema.core.GifKind
import rest.daly.cinema.core.L
import rest.daly.cinema.core.Picture as Frame
import rest.daly.cinema.core.Sticker
import rest.daly.cinema.core.StickerThrow
import rest.daly.cinema.player.PlayerModel
import rest.daly.cinema.player.Together

/** Картинки стикеров и звуки. Мемы лежат за входом: им нужен ключ, а чужой службе его не показываем */
object StickerStore {
    fun request(c: Context, app: AppModel, s: Sticker, small: Boolean = false): ImageRequest? {
        val path = (if (small) s.gif?.thumb ?: s.imageUrl else s.imageUrl) ?: return null
        val b = ImageRequest.Builder(c)
        if (s.drawing != null) return b.data("file:///android_asset/stickers/${s.drawing}.png").build()
        if (s.foreign) return b.data(path).build()
        val api = app.api ?: return null
        val url = api.resolve(path) ?: return null
        api.token?.takeIf { url.host == api.base.host && url.port == api.base.port }?.let { b.httpHeaders(NetworkHeaders.Builder().set("Authorization", "Bearer $it").build()) }
        return b.data(url.toString()).build()
    }
    suspend fun fetch(app: AppModel, s: Sticker): Boolean {
        val r = request(app.context, app, s) ?: return true
        return SingletonImageLoader.get(app.context).execute(r) is SuccessResult
    }

    private val sounds = LinkedHashMap<String, ByteArray>()
    /** Звук мема. У остальных — тишина: на кадре их и так видно */
    suspend fun play(app: AppModel, path: String?, volume: Float) {
        if (path == null || volume <= 0) return
        val data = sounds[path] ?: try { app.api?.data(path) } catch (_: ApiError) { null } ?: return
        if (sounds.size > 30) sounds.clear()
        sounds[path] = data
        val p = MediaPlayer()
        try {
            // Без фокуса звука: фильм из-за мема не останавливаем
            p.setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build())
            p.setDataSource(object : MediaDataSource() {
                override fun readAt(position: Long, buffer: ByteArray, offset: Int, size: Int): Int {
                    if (position >= data.size) return -1
                    val n = minOf(size, data.size - position.toInt())
                    data.copyInto(buffer, offset, position.toInt(), position.toInt() + n)
                    return n
                }
                override fun getSize() = data.size.toLong()
                override fun close() {}
            })
            p.setVolume(volume * 0.8f, volume * 0.8f)
            p.setOnPreparedListener { it.start() }
            p.setOnCompletionListener { it.release() }
            p.setOnErrorListener { x, _, _ -> x.release(); true }
            p.prepareAsync()
        } catch (_: Exception) { p.release() }
    }
}

@Composable
private fun StickerFace(s: Sticker, width: Dp, small: Boolean = false, modifier: Modifier = Modifier) {
    val app = LocalApp.current
    val context = LocalContext.current
    if (s.imageUrl == null) return Box(modifier, Alignment.Center) { Txt(s.id, (width.value * 0.74f).toInt().coerceAtLeast(8), modifier = Modifier.wrapContentSize(unbounded = true), fixed = true, lines = 1, line = 1.2f) }
    val r = remember(s, small) { StickerStore.request(context, app, s, small) }
    AsyncImage(r, null, modifier, contentScale = ContentScale.Fit)
}

/** Стикеры на кадре. Пока один из них в руке, слой ловит нажатия: куда ткнули, туда у всех и прилетит */
@Composable
internal fun StickerLayer(model: PlayerModel, t: Together, modifier: Modifier, aspect: Double = model.pictureAspect) = BoxWithConstraints(modifier.clipToBounds()) {
    val box = Frame.box(maxWidth.value.toDouble(), maxHeight.value.toDouble(), aspect, model.filled)
    // Имя — под последним стикером каждого: рядом они бы слиплись
    val signed = t.stuck.associate { it.by to it.id }.values
    for (s in t.stuck) key(s.id) { Thrown(s, box, s.id in signed) }
    val hand = t.hand
    if (hand != null) Box(Modifier.fillMaxSize().semantics { contentDescription = L("Приклеить посередине: %@", hand.name); onClick { t.hurl(0.5, 0.5); true } }
        .pointerInput(box, hand) { detectTapGestures { p -> Frame.point(p.x.toDp().value.toDouble(), p.y.toDp().value.toDouble(), box)?.let { t.hurl(it.x, it.y) } } })
}
@Composable
private fun Thrown(s: StickerThrow, box: Frame.Box, signed: Boolean) {
    val w = (s.size * box.width).dp
    val h = w / s.sticker.aspect.toFloat()
    val land = remember { Animatable(0f) }
    val gone = remember { Animatable(1f) }
    LaunchedEffect(Unit) { land.animateTo(1f, tween(160)); delay(Sticker.stick.inWholeMilliseconds - 400); gone.animateTo(0f, tween(200)) }
    Box(Modifier.offset((box.x + s.x * box.width).dp - w / 2, (box.y + s.y * box.height).dp - h / 2).requiredSize(w, h).graphicsLayer { val k = 1.7f - 0.7f * land.value; scaleX = k; scaleY = k; alpha = land.value * gone.value }) {
        StickerFace(s.sticker, w, modifier = Modifier.fillMaxSize().graphicsLayer { rotationZ = s.tilt.toFloat() })
        if (signed) Txt(s.name, 12, Medium, Modifier.align(Alignment.BottomCenter).offset(y = 20.dp).wrapContentSize(unbounded = true).background(Color.Black.copy(alpha = 0.5f), RoundedCornerShape(4.dp)).padding(horizontal = 6.dp, vertical = 1.dp), fixed = true, lines = 1)
    }
}

/** Чем кидаться: свои мемы и мемы друзей, примерка, эмодзи, гифки. Выбрать и ткнуть в кадр */
@Composable
internal fun StickerTray(model: PlayerModel, t: Together, modifier: Modifier) {
    val app = LocalApp.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val gifs = remember { GifSearch() }
    val hall = LocalStage.current != null
    var own by remember { mutableStateOf<List<Sticker>>(emptyList()) }
    var busy by remember { mutableStateOf(false) }
    var trouble by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { gifs.allow(app.api) }
    LaunchedEffect(gifs.kind, gifs.q.trim()) { gifs.look() }
    LaunchedEffect(Unit) { try { app.api?.get<List<Sticker>>("/api/stickers")?.let { own = it } } catch (_: ApiError) {} }
    DisposableEffect(t) { onDispose { t.hand = null } }

    fun act(work: suspend (Api) -> Unit) {
        val api = app.api
        if (api == null || busy) return
        busy = true
        trouble = null
        // Плеер закрывает весь экран, поэтому об ошибке говорим здесь же
        scope.launch { try { work(api) } catch (e: ApiError) { trouble = e.words } catch (_: IOException) { trouble = L("Не удалось прочитать файл") } finally { busy = false } }
    }
    fun changed(s: Sticker) { own = own.map { if (it.id == s.id) s else it }; if (t.hand?.id == s.id) t.hand = s }
    fun send(uri: Uri, name: String?) = act { api ->
        val (data, title) = withContext(Dispatchers.IO) { picture(context, uri) to (name ?: fileName(context, uri)) }
        val s: Sticker = api.upload("/api/stickers", data, "name" to title)
        own = listOf(s) + own
        t.hand = s
    }
    val photo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { it?.let { u -> send(u, L("Мем")) } }
    val file = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { it?.let { u -> send(u, null) } }
    /** Звук длиннее нужного: ждём, пока человек выберет место */
    var cut by remember { mutableStateOf<SoundCut?>(null) }
    LaunchedEffect(t.hand?.id) { if (t.hand?.id != cut?.sticker?.id) cut = null }
    /** Кому выбираем звук */
    var voiced by remember { mutableStateOf<Sticker?>(null) }
    val sound = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { u ->
        val to = voiced
        if (u != null && to != null) act { api ->
            val (data, long) = withContext(Dispatchers.IO) { read(context, u) to length(context, u) }
            // Длину не узнали — остаётся начало, как решит сервер
            if (long > SOUND_LONG + 200) cut = SoundCut(to, u, data, long) else changed(api.upload("/api/stickers/${to.id}/sound", data))
        }
    }

    Column(modifier, Arrangement.spacedBy(4.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Txt(trouble ?: if (t.hand == null) L("Выберите стикер и\u00A0ткните в\u00A0кадр") else L("Теперь ткните в\u00A0кадр"), 13, modifier = Modifier.weight(1f), color = if (trouble == null) Color.text2 else Color.text1, lines = 2)
            if (busy) Spin(18.dp, modifier = Modifier.padding(horizontal = 8.dp))
            t.hand?.takeIf { it.mine && !hall }?.let { s ->
                var open by remember { mutableStateOf(false) }
                Box {
                    SignButton(Ic.more, L("Мем: %@", s.name), { open = true }, side = 48.dp, enabled = !busy)
                    Menu(open, { open = false }, listOfNotNull(
                        if (s.soundUrl == null) Item(L("Добавить звук"), Ic.music) { voiced = s; model.stepsOut = true; sound.launch(arrayOf("audio/*", "video/mp4")) }
                        else Item(L("Послушать"), Ic.play) { scope.launch { StickerStore.play(app, s.soundUrl, 1f) } },
                        if (s.soundUrl == null) null else Item(L("Заменить звук"), Ic.music) { voiced = s; model.stepsOut = true; sound.launch(arrayOf("audio/*", "video/mp4")) },
                        if (s.soundUrl == null) null else Item(L("Убрать звук"), Ic.mute) { act { changed(it.send("DELETE", "/api/stickers/${s.id}/sound")) } },
                        Item(L("Удалить стикер"), Ic.trash, danger = true) { act { it.call("DELETE", "/api/stickers/${s.id}"); own = own.filter { x -> x.id != s.id }; t.hand = null } },
                    ))
                }
            }
            SignButton(Ic.keyboard, L("Вернуться к чату"), { t.trayOpen = false }, side = 48.dp)
        }
        if (gifs.access != null) Row(horizontalArrangement = Arrangement.spacedBy(20.dp)) {
            // Свои стикеры, гифки и гифки без фона
            for ((k, name) in listOf(null to L("Стикеры"), GifKind.gifs to L("Гифки"), GifKind.stickers to L("Без фона"))) Press({ gifs.kind = k; t.hand = null }, selected = gifs.kind == k, shape = RoundedCornerShape(0.dp)) {
                Box(Modifier.height(48.dp)) {
                    Txt(name, 14, Medium, Modifier.align(Alignment.Center), color = if (gifs.kind == k) Color.text1 else Color.text2, lines = 1)
                    if (gifs.kind == k) Box(Modifier.matchParentSize(), Alignment.BottomCenter) { Box(Modifier.fillMaxWidth().height(2.dp).background(Color.amber, CircleShape)) }
                }
            }
        }
        val c = cut
        if (c != null) key(c) { SoundCutter(c, busy, { cut = null }) { from -> act { api -> changed(api.upload("/api/stickers/${c.sticker.id}/sound", c.data, "from" to from)); cut = null } } }
        else if (t.hand != null) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            Sign(Ic.image, 14.dp, color = Color.text3)
            Slider(t.handSize.toFloat(), { t.handSize = it.toDouble() }, Modifier.weight(1f).height(48.dp).semantics { contentDescription = L("Размер стикера") }, valueRange = Sticker.sizes.start.toFloat()..Sticker.sizes.endInclusive.toFloat(), colors = SliderDefaults.colors(Color.text1, Color.text1, inactiveTrackColor = Color.fill3))
            Sign(Ic.image, 22.dp, color = Color.text3)
        }
        val pick = { s: Sticker -> trouble = null; t.hand = if (t.hand?.id == s.id) null else s }
        if (gifs.kind == null) LazyVerticalGrid(GridCells.Adaptive(64.dp), Modifier.fillMaxWidth().weight(1f).padding(top = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // В кинозале чужое окно с файлами не открыть: своё добавляют в обычном окне
            if (!hall) item("add") {
                var open by remember { mutableStateOf(false) }
                Box {
                    Press({ open = true }, Modifier.fillMaxWidth(), enabled = !busy, label = L("Свой мем")) {
                        Column(Modifier.fillMaxWidth().height(64.dp).background(Color.fill1), Arrangement.spacedBy(3.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) { Sign(Ic.plus, 20.dp, alpha = 0.72f); Txt(L("Свой мем"), 11, alpha = 0.72f, fixed = true, lines = 1) }
                    }
                    Menu(open, { open = false }, listOf(
                        Item(L("Из фото"), Ic.image) { model.stepsOut = true; photo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
                        Item(L("Из файлов"), Ic.folder) { model.stepsOut = true; file.launch(arrayOf("image/*")) },
                    ))
                }
            }
            items(own + Sticker.drawings + Sticker.emoji, { it.id }) { s -> Tile(s, t.hand?.id == s.id) { pick(s) } }
        } else {
            // Подпись поля — условие службы: её не переводим
            InputField(gifs.q, { gifs.q = it }, "Search KLIPY", action = ImeAction.Search)
            LazyVerticalGrid(GridCells.Adaptive(96.dp), Modifier.fillMaxWidth().weight(1f).padding(top = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(gifs.found, { it.id }) { s ->
                    if (s.id == gifs.found.lastOrNull()?.id) LaunchedEffect(s.id) { gifs.more() }
                    Tile(s, t.hand?.id == s.id) { pick(s) }
                }
                item("end", { GridItemSpan(maxLineSpan) }) {
                    val p = gifs.trouble
                    Column(Modifier.fillMaxWidth().padding(vertical = 12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        if (p != null) { Txt(p, 13, color = Color.text2, align = TextAlign.Center); TextButton(L("Повторить"), { scope.launch { gifs.more() } }) }
                        else if (gifs.busy) Spin(24.dp) else if (gifs.found.isEmpty()) Txt(L("Ничего не нашлось"), 13, color = Color.text3)
                    }
                }
            }
        }
    }
}
@Composable
private fun Tile(s: Sticker, on: Boolean, pick: () -> Unit) = Press(pick, Modifier.fillMaxWidth(), label = if (s.by == null || s.mine) s.name else "${s.name}, ${s.by}", selected = on) {
    val side = if (s.gif == null) 64.dp else 76.dp
    Box(Modifier.fillMaxWidth().height(side).background(if (on) Color.fill2 else Color.fill1).then(if (on) Modifier.border(2.dp, Color.amber, RoundedCornerShape(10.dp)) else Modifier), Alignment.Center) {
        StickerFace(s, 44.dp, true, Modifier.fillMaxSize().padding(if (s.gif == null) 8.dp else 2.dp))
        if (s.soundUrl != null) Sign(Ic.speaker, 12.dp, Modifier.align(Alignment.BottomEnd).padding(4.dp), Color.text2)
    }
}

/** Столько миллисекунд звука оставляет сервер */
private const val SOUND_LONG = 6000
private class SoundCut(val sticker: Sticker, val uri: Uri, val data: ByteArray, val long: Int)
private fun length(c: Context, u: Uri): Int {
    val m = MediaMetadataRetriever()
    return try { m.setDataSource(c, u); m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toIntOrNull() ?: 0 } catch (_: RuntimeException) { 0 } finally { m.release() }
}
/** Какие шесть секунд взять: подвинул — сразу услышал */
@Composable
private fun SoundCutter(c: SoundCut, busy: Boolean, cancel: () -> Unit, save: (Int) -> Unit) {
    val context = LocalContext.current
    var from by remember { mutableStateOf(0f) }
    /** Каждое прослушивание — новое; null — тишина */
    var turn by remember { mutableStateOf<Any?>(null) }
    var player by remember { mutableStateOf<MediaPlayer?>(null) }
    LaunchedEffect(c) { player = withContext(Dispatchers.IO) { MediaPlayer().let { p -> try { p.setDataSource(context, c.uri); p.prepare(); p } catch (_: Exception) { p.release(); null } } } }
    DisposableEffect(player) { onDispose { player?.release() } }
    LaunchedEffect(turn) {
        val p = player ?: return@LaunchedEffect
        if (turn == null) return@LaunchedEffect
        try { p.seekTo(from.toLong(), MediaPlayer.SEEK_CLOSEST); p.start(); delay(SOUND_LONG.toLong()); turn = null } finally { try { p.pause() } catch (_: IllegalStateException) {} }
    }
    Column(Modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
            Txt(L("Выберите до\u00A06\u00A0секунд"), 13, color = Color.text2, lines = 1)
            Txt("${Format.clock(from.toInt())} – ${Format.clock(from.toInt() + SOUND_LONG)}", 13, lines = 1)
        }
        Slider(from, { from = it; turn = null }, Modifier.fillMaxWidth().height(48.dp).semantics { contentDescription = L("Выберите до\u00A06\u00A0секунд") }, valueRange = 0f..(c.long - SOUND_LONG).toFloat(), onValueChangeFinished = { turn = Any() }, colors = SliderDefaults.colors(Color.amber, Color.amber, inactiveTrackColor = Color.fill3))
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            TextButton(if (turn == null) L("Послушать") else L("Остановить"), { turn = if (turn == null) Any() else null }, quiet = true)
            TextButton(L("Отмена"), cancel, quiet = true)
            Box(Modifier.weight(1f))
            TextButton(L("Сохранить"), { turn = null; save(from.toInt()) }, enabled = !busy)
        }
    }
}

private fun read(c: Context, u: Uri): ByteArray = c.contentResolver.openInputStream(u)?.use { it.readBytes() } ?: throw IOException()
private fun fileName(c: Context, u: Uri): String =
    c.contentResolver.query(u, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }?.substringBeforeLast('.') ?: L("Мем")
/** Сервер понимает PNG, JPEG, WebP и GIF. Остальное, например HEIC, перекладываем в JPEG */
private fun picture(c: Context, u: Uri): ByteArray {
    val data = read(c, u)
    if (c.contentResolver.getType(u) in setOf("image/png", "image/jpeg", "image/webp", "image/gif")) return data
    val b = BitmapFactory.decodeByteArray(data, 0, data.size) ?: throw IOException()
    return ByteArrayOutputStream().also { b.compress(Bitmap.CompressFormat.JPEG, 90, it) }.toByteArray()
}
