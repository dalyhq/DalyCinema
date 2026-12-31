package rest.daly.cinema.ui

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.SurfaceTexture
import android.media.AudioAttributes
import android.media.MediaDataSource
import android.media.MediaMetadataRetriever
import android.media.MediaPlayer
import android.net.Uri
import android.provider.OpenableColumns
import android.view.Surface
import android.view.TextureView
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateRotation
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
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
import androidx.compose.ui.viewinterop.AndroidView
import coil3.SingletonImageLoader
import coil3.compose.AsyncImage
import coil3.network.NetworkHeaders
import coil3.network.httpHeaders
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import java.io.ByteArrayOutputStream
import java.io.IOException
import kotlin.math.abs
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
import rest.daly.cinema.core.body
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

    /** Сколько идёт клип, мс. null — не открылся */
    suspend fun length(url: String): Long? = withContext(Dispatchers.IO) {
        val m = MediaMetadataRetriever()
        try { m.setDataSource(url, emptyMap()); m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull()?.takeIf { it > 0 } } catch (_: RuntimeException) { null } finally { m.release() }
    }
    private var heard: MediaPlayer? = null
    /** Послушать самому: следующее прослушивание обрывает прошлое */
    suspend fun hear(app: AppModel, s: Sticker) {
        hush()
        val film = s.clipUrl?.let { app.api?.resolve(it) }?.toString() ?: return play(app, s.soundUrl, 1f) { heard = it }
        val p = MediaPlayer()
        heard = p
        try {
            p.setDataSource(film)
            p.setOnPreparedListener { it.start() }
            p.setOnErrorListener { _, _, _ -> true }
            p.prepareAsync()
        } catch (_: IOException) { hush() }
    }
    fun hush() { heard?.release(); heard = null }

    private val sounds = LinkedHashMap<String, ByteArray>()
    /** Звук мема. У остальных — тишина: на кадре их и так видно */
    suspend fun play(app: AppModel, path: String?, volume: Float, taken: ((MediaPlayer) -> Unit)? = null) {
        if (path == null || volume <= 0) return
        val data = sounds[path] ?: try { app.api?.data(path) } catch (_: ApiError) { null } ?: return
        if (sounds.size > 30) sounds.clear()
        sounds[path] = data
        val p = MediaPlayer()
        taken?.invoke(p)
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
            p.setOnCompletionListener { if (heard === it) heard = null; it.release() }
            p.setOnErrorListener { x, _, _ -> if (heard === x) heard = null; x.release(); true }
            p.prepareAsync()
        } catch (_: Exception) { p.release() }
    }
}

/** Плоские цвета под смайликами: те же, что на сайте */
private fun paint(name: String?) = Color(when (name) { "red" -> 0xFFC93B32; "orange" -> 0xFFD8701F; "yellow" -> 0xFFC99A16; "green" -> 0xFF3F8F48; "teal" -> 0xFF1F8B85; "purple" -> 0xFF7A4FC4; "pink" -> 0xFFC64A87; else -> 0xFF346FCE })
/** Значок звука: смайлик на цветном круге */
@Composable
private fun SoundIcon(icon: String?, color: String?, side: Dp, modifier: Modifier = Modifier) = Box(modifier.size(side).background(paint(color), CircleShape), Alignment.Center) {
    Txt(icon ?: Sticker.icons[0], (side.value * 0.5f).toInt().coerceAtLeast(8), modifier = Modifier.wrapContentSize(unbounded = true), fixed = true, lines = 1, line = 1.2f)
}
/** Клип на кадре: идёт один раз */
@Composable
private fun ClipView(url: String, volume: Float, modifier: Modifier) {
    val p = remember(url) { MediaPlayer() }
    var ready by remember(url) { mutableStateOf(false) }
    DisposableEffect(p) {
        try {
            p.setDataSource(url)
            p.setOnPreparedListener { ready = true; it.start() }
            p.setOnErrorListener { _, _, _ -> true }
            p.prepareAsync()
        } catch (_: IOException) {}
        onDispose { p.release() }
    }
    LaunchedEffect(volume, p) { p.setVolume(volume * 0.8f, volume * 0.8f) }
    Film(p, modifier.graphicsLayer { alpha = if (ready) 1f else 0f })
}
@Composable
private fun Film(p: MediaPlayer, modifier: Modifier) = AndroidView({ c ->
    TextureView(c).also { v ->
        v.surfaceTextureListener = object : TextureView.SurfaceTextureListener {
            private var surface: Surface? = null
            override fun onSurfaceTextureAvailable(t: SurfaceTexture, w: Int, h: Int) { surface = Surface(t).also { try { p.setSurface(it) } catch (_: IllegalStateException) {} } }
            override fun onSurfaceTextureSizeChanged(t: SurfaceTexture, w: Int, h: Int) {}
            override fun onSurfaceTextureDestroyed(t: SurfaceTexture): Boolean { surface?.release(); return true }
            override fun onSurfaceTextureUpdated(t: SurfaceTexture) {}
        }
    }
}, modifier)

/** `volume` есть — клип идёт с такой громкостью, нет — вместо видео немая картинка */
@Composable
private fun StickerFace(s: Sticker, width: Dp, small: Boolean = false, modifier: Modifier = Modifier, volume: Float? = null) {
    val app = LocalApp.current
    val film = s.clipUrl?.let { app.api?.resolve(it) }?.toString()
    if (film != null && volume != null) return Box(modifier.clip(RoundedCornerShape(8.dp))) { StickerFace(s, width, small, Modifier.fillMaxSize()); ClipView(film, volume, Modifier.fillMaxSize()) }
    val context = LocalContext.current
    if (s.imageUrl == null) return Box(modifier, Alignment.Center) { Txt(s.id, (width.value * 0.74f).toInt().coerceAtLeast(8), modifier = Modifier.wrapContentSize(unbounded = true), fixed = true, lines = 1, line = 1.2f) }
    val r = remember(s, small) { StickerStore.request(context, app, s, small) }
    AsyncImage(r, null, modifier, contentScale = ContentScale.Fit)
}

/**
 * Мемы на кадре. Пока один из них в руке, виден предпросмотр: куда ткнули или довели пальцем, туда у всех и прилетит.
 * Двумя пальцами — размер и поворот
 */
@Composable
internal fun StickerLayer(model: PlayerModel, t: Together, modifier: Modifier, aspect: Double = model.pictureAspect) = BoxWithConstraints(modifier.clipToBounds()) {
    val box = Frame.box(maxWidth.value.toDouble(), maxHeight.value.toDouble(), aspect, model.filled)
    // Имя — под последним стикером каждого: рядом они бы слиплись
    val signed = t.stuck.associate { it.by to it.id }.values
    for (s in t.stuck) key(s.id) { Thrown(s, box, s.id in signed, if (model.stickerSound.on) model.volume else 0f) }
    val hand = t.hand ?: return@BoxWithConstraints
    if (!t.sent) {
        val w = (t.handSize * box.width).dp
        val h = w / hand.aspect.toFloat()
        StickerFace(hand, w, modifier = Modifier.offset((box.x + t.spot.x * box.width).dp - w / 2, (box.y + t.spot.y * box.height).dp - h / 2).requiredSize(w, h).graphicsLayer { rotationZ = (t.turn ?: 0.0).toFloat(); alpha = 0.75f })
    }
    Box(Modifier.fillMaxSize().semantics { contentDescription = L("Приклеить посередине: %@", hand.name); onClick { t.spot = Frame.Point(0.5, 0.5); t.hurl(); true } }.pointerInput(box) {
        fun aim(p: Offset) = Frame.point(p.x.toDp().value.toDouble(), p.y.toDp().value.toDouble(), box)?.also { t.spot = it } != null
        awaitEachGesture {
            var on = aim(awaitFirstDown().position)
            // Второй палец уже крутил: отпустили — но не бросаем
            var shaped = false
            do {
                val e = awaitPointerEvent()
                if (e.changes.count { it.pressed } > 1) {
                    shaped = true
                    t.handSize *= e.calculateZoom()
                    val by = e.calculateRotation().toDouble()
                    if (by != 0.0) t.turn = (t.turn ?: 0.0) + by
                } else if (!shaped) on = aim(e.changes[0].position)
                e.changes.forEach { it.consume() }
            } while (e.changes.any { it.pressed })
            if (on && !shaped) t.hurl()
        }
    })
}
@Composable
private fun Thrown(s: StickerThrow, box: Frame.Box, signed: Boolean, volume: Float) {
    val w = (s.size * box.width).dp
    val h = w / s.sticker.aspect.toFloat()
    val land = remember { Animatable(0f) }
    val gone = remember { Animatable(1f) }
    LaunchedEffect(Unit) { land.animateTo(1f, tween(160)); delay(s.life - 400); gone.animateTo(0f, tween(200)) }
    Box(Modifier.offset((box.x + s.x * box.width).dp - w / 2, (box.y + s.y * box.height).dp - h / 2).requiredSize(w, h).graphicsLayer { val k = 1.7f - 0.7f * land.value; scaleX = k; scaleY = k; alpha = land.value * gone.value }) {
        StickerFace(s.sticker, w, modifier = Modifier.fillMaxSize().graphicsLayer { rotationZ = s.tilt.toFloat() }, volume = volume)
        if (signed) Txt(s.name, 12, Medium, Modifier.align(Alignment.BottomCenter).offset(y = 20.dp).wrapContentSize(unbounded = true).background(Color.Black.copy(alpha = 0.5f), RoundedCornerShape(4.dp)).padding(horizontal = 6.dp, vertical = 1.dp), fixed = true, lines = 1)
    }
}

/** Чем кидаться: мемы со звуком, картинки, эмодзи, клипы и гифки. Первое нажатие — мем в руке и слышен только себе; дальше ткнуть в кадр или нажать ещё раз */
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
    DisposableEffect(t) { onDispose { t.hand = null; StickerStore.hush() } }

    fun act(work: suspend (Api) -> Unit) {
        val api = app.api
        if (api == null || busy) return
        busy = true
        trouble = null
        // Плеер закрывает весь экран, поэтому об ошибке говорим здесь же
        scope.launch { try { work(api) } catch (e: ApiError) { trouble = e.words } catch (_: IOException) { trouble = L("Не удалось прочитать файл") } finally { busy = false } }
    }
    /** Новый — вперёд, прежний — на своё место; и сразу в руку */
    fun put(s: Sticker) { own = if (own.any { it.id == s.id }) own.map { if (it.id == s.id) s else it } else listOf(s) + own; t.hand = s }
    /** Звук, который заводят или правят, или длинное видео, из которого берут кусок */
    var draft by remember { mutableStateOf<SoundDraft?>(null) }
    fun send(uri: Uri, name: String?) = act { api ->
        val title = (name ?: withContext(Dispatchers.IO) { fileName(context, uri) }).take(40)
        if (context.contentResolver.getType(uri)?.startsWith("video/") != true) return@act put(api.upload("/api/stickers", withContext(Dispatchers.IO) { picture(context, uri) }, "name" to title))
        if (withContext(Dispatchers.IO) { weight(context, uri) } > Sticker.heaviest) { trouble = L("Видео\u00A0— не\u00A0больше 50\u00A0МБ"); return@act }
        val (data, long) = withContext(Dispatchers.IO) { read(context, uri) to length(context, uri) }
        if (long > Sticker.clipLong + 200) draft = SoundDraft(null, uri, data, long, title) else put(api.upload("/api/stickers", data, "name" to title))
    }
    val photo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { it?.let { u -> send(u, L("Мем")) } }
    val file = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { it?.let { u -> send(u, null) } }
    /** Готовые звуки: их кладут и на другие картинки */
    val voices = own.filter { it.soundUrl != null }
    LaunchedEffect(t.hand?.id) { draft?.to?.let { if (t.hand?.id != it.id) draft = null } }
    var voiced by remember { mutableStateOf<Sticker?>(null) }
    val sound = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { u ->
        val to = voiced
        if (u != null && to != null) act {
            val (data, long) = withContext(Dispatchers.IO) { read(context, u) to length(context, u) }
            draft = SoundDraft(to, u, data, long, to.name, Sticker.colors[(voices.size * 3 + 5) % Sticker.colors.size])
        }
    }
    fun voice(s: Sticker) { voiced = s; model.stepsOut = true; sound.launch(arrayOf("audio/*", "video/mp4", "video/quicktime")) }
    fun borrow(s: Sticker, x: Sticker) {
        if (s.gif != null) t.hand = s.voiced(x) else act { put(it.upload("/api/stickers/${s.id}/sound", ByteArray(0), "like" to x.id, "name" to s.name)) }
        scope.launch { StickerStore.hear(app, x) }
    }
    fun save(d: SoundDraft, from: Int, name: String, icon: String, color: String) = act { api ->
        when {
            d.to == null -> put(api.upload("/api/stickers", d.data ?: return@act, "name" to name, "from" to from))
            d.data != null -> put(api.upload("/api/stickers/${d.to.id}/sound", d.data, "from" to from, "name" to name, "icon" to icon, "color" to color))
            else -> put(api.send("PATCH", "/api/stickers/${d.to.id}", body("name" to name, "icon" to icon, "color" to color)))
        }
        draft = null
    }

    Column(modifier, Arrangement.spacedBy(4.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Txt(trouble ?: if (t.hand == null) L("Выберите мем") else L("Ткните в\u00A0кадр, куда приклеить, или нажмите мем ещё раз"), 13, modifier = Modifier.weight(1f), color = if (trouble == null) Color.text2 else Color.text1, lines = 2)
            if (busy) Spin(18.dp, modifier = Modifier.padding(horizontal = 8.dp))
            t.hand?.takeIf { (it.voiceable || it.mine) && (!hall || it.gif != null) && draft == null }?.let { s ->
                var open by remember { mutableStateOf(false) }
                Box {
                    SignButton(Ic.more, L("Мем: %@", s.name), { open = true }, side = 48.dp, enabled = !busy)
                    Menu(open, { open = false }, buildList {
                        if (s.voiceable && s.soundUrl == null) {
                            // Гифку службы у себя хранить нельзя, поэтому на неё ложится только готовый звук
                            if (s.gif == null) add(Item(L("Добавить звук"), Ic.music) { voice(s) })
                            else if (voices.isEmpty()) add(Item(L("Добавить звук"), Ic.music) { trouble = L("Сначала добавьте звук к\u00A0любой картинке на\u00A0вкладке «Мемы»") })
                            for (x in voices) add(Item("${x.soundIcon ?: Sticker.icons[0]} ${x.name}") { borrow(s, x) })
                        } else if (s.voiceable) {
                            add(Item(L("Послушать"), Ic.play) { scope.launch { StickerStore.hear(app, s) } })
                            if (s.gif == null) {
                                add(Item(L("Значок"), Ic.smile) { draft = SoundDraft(s) })
                                add(Item(L("Заменить звук"), Ic.music) { voice(s) })
                            }
                            add(Item(L("Убрать звук"), Ic.mute) { if (s.gif != null) t.hand = s.voiced(null) else act { put(it.send("DELETE", "/api/stickers/${s.id}/sound")) } })
                        }
                        if (s.mine) add(Item(L("Удалить мем"), Ic.trash, danger = true) { act { it.call("DELETE", "/api/stickers/${s.id}"); own = own.filter { x -> x.id != s.id }; t.hand = null } })
                    })
                }
            }
            SignButton(Ic.keyboard, L("Вернуться к чату"), { t.trayOpen = false }, side = 48.dp)
        }
        val d = draft
        if (d != null) { key(d) { SoundForm(d, busy, Modifier.weight(1f), { draft = null }) { from, name, icon, color -> save(d, from, name, icon, color) } }; return@Column }
        Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(20.dp)) {
            // Свои мемы, а с ключом службы — клипы, гифки и гифки без фона
            for ((name, k) in listOf(L("Мемы") to null) + if (gifs.access == null) emptyList() else listOf(L("Клипы") to GifKind.clips, L("Гифки") to GifKind.gifs, L("Без фона") to GifKind.stickers)) {
                val on = gifs.kind == k
                Press({ gifs.kind = k; t.hand = null; StickerStore.hush() }, selected = on, shape = RoundedCornerShape(0.dp)) {
                    Box(Modifier.height(48.dp)) {
                        Txt(name, 14, Medium, Modifier.align(Alignment.Center), color = if (on) Color.text1 else Color.text2, lines = 1)
                        if (on) Box(Modifier.matchParentSize(), Alignment.BottomCenter) { Box(Modifier.fillMaxWidth().height(2.dp).background(Color.amber, CircleShape)) }
                    }
                }
            }
        }
        val pick = { s: Sticker ->
            trouble = null
            StickerStore.hush()
            // Первое нажатие слышно только себе, второе — летит всем туда, где предпросмотр
            if (t.hand?.id == s.id) t.hurl() else { t.hand = s; if (s.loud) scope.launch { StickerStore.hear(app, s) } }
        }
        if (gifs.kind == null) LazyVerticalGrid(GridCells.Adaptive(64.dp), Modifier.fillMaxWidth().weight(1f).padding(top = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            // В кинозале чужое окно с файлами не открыть: своё добавляют в обычном окне
            if (!hall) item("add") {
                var open by remember { mutableStateOf(false) }
                Box {
                    Press({ open = true }, Modifier.fillMaxWidth(), enabled = !busy, label = L("Свой мем")) {
                        Column(Modifier.fillMaxWidth().height(64.dp).background(Color.fill1), Arrangement.spacedBy(3.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) { Sign(Ic.plus, 20.dp, alpha = 0.72f); Txt(L("Свой мем"), 11, alpha = 0.72f, fixed = true, lines = 1) }
                    }
                    Menu(open, { open = false }, listOf(
                        Item(L("Из фото"), Ic.image) { model.stepsOut = true; photo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) },
                        Item(L("Из файлов"), Ic.folder) { model.stepsOut = true; file.launch(arrayOf("image/*", "video/*")) },
                    ))
                }
            }
            items(own + Sticker.drawings + Sticker.emoji, { it.id }) { s -> Tile(t.hand?.takeIf { it.id == s.id } ?: s, t.hand?.id == s.id) { pick(s) } }
        } else {
            // Подпись поля — условие службы: её не переводим
            InputField(gifs.q, { gifs.q = it }, "Search KLIPY", action = ImeAction.Search)
            LazyVerticalGrid(GridCells.Adaptive(96.dp), Modifier.fillMaxWidth().weight(1f).padding(top = 4.dp), verticalArrangement = Arrangement.spacedBy(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(gifs.found, { it.id }) { s ->
                    if (s.id == gifs.found.lastOrNull()?.id) LaunchedEffect(s.id) { gifs.more() }
                    Tile(t.hand?.takeIf { it.id == s.id } ?: s, t.hand?.id == s.id) { pick(s) }
                }
                // Ключ у ожидания свой: иначе сетка держалась бы за конец и открывалась не с начала
                item(if (gifs.found.isEmpty()) "wait" else "end", { GridItemSpan(maxLineSpan) }) {
                    val p = gifs.trouble
                    Column(Modifier.fillMaxWidth().padding(vertical = 12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        if (p != null) { Txt(p, 13, color = Color.text2, align = TextAlign.Center); TextButton(L("Повторить"), { scope.launch { gifs.more() } }) }
                        else if (gifs.busy) Spin(24.dp) else if (gifs.found.isEmpty()) Txt(L("Ничего не нашлось"), 13, color = Color.text3)
                    }
                }
            }
        }
        // Под сеткой: сверху он сдвинул бы плитки, и второе нажатие попало бы мимо
        if (t.hand != null) Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            Sign(Ic.image, 14.dp, color = Color.text3)
            Slider(t.handSize.toFloat(), { t.handSize = it.toDouble() }, Modifier.weight(1f).height(48.dp).semantics { contentDescription = L("Размер мема") }, valueRange = Sticker.sizes.start.toFloat()..Sticker.sizes.endInclusive.toFloat(), colors = SliderDefaults.colors(Color.text1, Color.text1, inactiveTrackColor = Color.fill3))
            Sign(Ic.image, 22.dp, color = Color.text3)
            Sign(Ic.refresh, 18.dp, Modifier.padding(start = 8.dp), Color.text3)
            // К прямому углу прилипает: ровно пальцем не попасть
            Slider((t.turn ?: 0.0).toFloat(), { a -> val n = Math.round(a / 90) * 90f; t.turn = (if (abs(a - n) < 5) n else a).toDouble() }, Modifier.weight(1f).height(48.dp).semantics { contentDescription = L("Поворот") }, valueRange = -180f..180f, colors = SliderDefaults.colors(Color.text1, Color.fill3, inactiveTrackColor = Color.fill3))
        }
    }
}
@Composable
private fun Tile(s: Sticker, on: Boolean, pick: () -> Unit) = Press(pick, Modifier.fillMaxWidth(), label = if (s.by == null || s.mine) s.name else "${s.name}, ${s.by}", selected = on) {
    val side = if (s.gif == null) 64.dp else 76.dp
    Box(Modifier.fillMaxWidth().height(side).background(if (on) Color.fill2 else Color.fill1).then(if (on) Modifier.border(2.dp, Color.amber, RoundedCornerShape(10.dp)) else Modifier), Alignment.Center) {
        StickerFace(s, 44.dp, true, Modifier.fillMaxSize().padding(if (s.gif == null) 8.dp else 2.dp))
        if (s.soundIcon != null) SoundIcon(s.soundIcon, s.soundColor, 24.dp, Modifier.align(Alignment.BottomEnd).padding(2.dp))
        else if (s.loud && s.gif == null) Sign(if (s.clipUrl == null) Ic.speaker else Ic.play, 12.dp, Modifier.align(Alignment.BottomEnd).padding(4.dp), Color.text2)
    }
}

/** Нет `to` — своё видео, нет `data` — меняем только значок */
private class SoundDraft(val to: Sticker?, val uri: Uri? = null, val data: ByteArray? = null, val long: Int = 0, val name: String = "", val color: String = "blue") {
    val film get() = to == null
    val take get() = (if (film) Sticker.clipLong else Sticker.soundLong).toInt()
}
private fun length(c: Context, u: Uri): Int {
    val m = MediaMetadataRetriever()
    return try { m.setDataSource(c, u); m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toIntOrNull() ?: 0 } catch (_: RuntimeException) { 0 } finally { m.release() }
}
/** Какой кусок взять: шесть секунд звука или десять видео. У звука ещё и значок. Подвинул — сразу услышал */
@Composable
private fun SoundForm(d: SoundDraft, busy: Boolean, modifier: Modifier, cancel: () -> Unit, save: (Int, String, String, String) -> Unit) {
    val context = LocalContext.current
    var from by remember { mutableStateOf(0f) }
    var name by remember { mutableStateOf(d.to?.name ?: d.name) }
    var icon by remember { mutableStateOf(d.to?.soundIcon ?: Sticker.icons[0]) }
    var color by remember { mutableStateOf(d.to?.soundColor ?: d.color) }
    /** Каждое прослушивание — новое; null — тишина */
    var turn by remember { mutableStateOf<Any?>(null) }
    var player by remember { mutableStateOf<MediaPlayer?>(null) }
    LaunchedEffect(d) { if (d.uri != null) player = withContext(Dispatchers.IO) { MediaPlayer().let { p -> try { p.setDataSource(context, d.uri); p.prepare(); p } catch (_: Exception) { p.release(); null } } } }
    DisposableEffect(player) { onDispose { player?.release() } }
    LaunchedEffect(turn) {
        val p = player ?: return@LaunchedEffect
        if (turn == null) return@LaunchedEffect
        try { p.seekTo(from.toLong(), MediaPlayer.SEEK_CLOSEST); p.start(); delay((if (d.long > 0) minOf(d.long, d.take) else d.take).toLong()); turn = null } finally { try { p.pause() } catch (_: IllegalStateException) {} }
    }
    val words = mapOf("red" to L("Красный"), "orange" to L("Оранжевый"), "yellow" to L("Жёлтый"), "green" to L("Зелёный"), "teal" to L("Бирюзовый"), "blue" to L("Синий"), "purple" to L("Фиолетовый"), "pink" to L("Розовый"))
    Column(modifier.fillMaxWidth()) {
        LazyVerticalGrid(GridCells.Adaptive(48.dp), Modifier.fillMaxWidth().weight(1f)) {
            if (d.film) player?.let { p -> item("film", { GridItemSpan(maxLineSpan) }) { Film(p, Modifier.height(150.dp).aspectRatio(p.videoWidth.coerceAtLeast(1) / p.videoHeight.coerceAtLeast(1).toFloat(), true)) } }
            // Короткий берём целиком, выбирать в нём нечего
            if (d.long > d.take + 200) item("cut", { GridItemSpan(maxLineSpan) }) {
                Column {
                    Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                        Txt(L("Выберите до\u00A0%@\u00A0секунд", d.take / 1000), 13, color = Color.text2, lines = 1)
                        Txt("${Format.clock(from.toInt())} – ${Format.clock(from.toInt() + d.take)}", 13, lines = 1)
                    }
                    Slider(from, { from = it; turn = null }, Modifier.fillMaxWidth().height(48.dp).semantics { contentDescription = L("Выберите до\u00A0%@\u00A0секунд", d.take / 1000) }, valueRange = 0f..(d.long - d.take).toFloat(), onValueChangeFinished = { turn = Any() }, colors = SliderDefaults.colors(Color.amber, Color.amber, inactiveTrackColor = Color.fill3))
                }
            }
            if (d.film) item("name", { GridItemSpan(maxLineSpan) }) { InputField(name, { name = it }, L("Название"), hint = L("Название"), limit = 40) }
            else item("look", { GridItemSpan(maxLineSpan) }) {
                Column {
                    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
                        SoundIcon(icon, color, 44.dp)
                        // Встроенный рисунок со звуком — новый мем, ему нужно имя
                        if (d.to?.mine != true) InputField(name, { name = it }, L("Название"), Modifier.weight(1f), hint = L("Название"), limit = 40)
                    }
                    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
                        for (c in Sticker.colors) Press({ color = c }, Modifier.weight(1f), label = words[c] ?: c, selected = color == c, align = Alignment.Center) {
                            Box(Modifier.height(48.dp), Alignment.Center) { Box(Modifier.size(32.dp).then(if (color == c) Modifier.border(2.dp, Color.text1, CircleShape) else Modifier).padding(4.dp).background(paint(c), CircleShape)) }
                        }
                    }
                }
            }
            if (!d.film) items(Sticker.icons, { it }) { i ->
                Press({ icon = i }, Modifier.fillMaxWidth(), label = i, selected = icon == i, align = Alignment.Center) {
                    Box(Modifier.fillMaxWidth().height(48.dp).background(if (icon == i) Color.fill2 else Color.Transparent), Alignment.Center) { Txt(i, 24, fixed = true, lines = 1) }
                }
            }
        }
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            if (player != null) TextButton(if (turn == null) L("Послушать") else L("Остановить"), { turn = if (turn == null) Any() else null }, quiet = true)
            TextButton(L("Отмена"), cancel, quiet = true)
            Box(Modifier.weight(1f))
            TextButton(L("Сохранить"), { turn = null; save(from.toInt(), name, icon, color) }, enabled = !busy)
        }
    }
}

private fun weight(c: Context, u: Uri): Long = try { c.contentResolver.openAssetFileDescriptor(u, "r")?.use { it.length } ?: 0 } catch (_: IOException) { 0 }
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
