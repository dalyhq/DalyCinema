@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package rest.daly.cinema.hall

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.media.AudioManager
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import com.meta.spatial.compose.ComposeFeature
import com.meta.spatial.compose.ComposeViewPanelRegistration
import com.meta.spatial.core.Color4
import com.meta.spatial.core.Entity
import com.meta.spatial.core.Lut
import com.meta.spatial.core.Pose
import com.meta.spatial.core.Quaternion
import com.meta.spatial.core.SpatialFeature
import com.meta.spatial.core.Vector3
import com.meta.spatial.isdk.IsdkSystem
import com.meta.spatial.runtime.MicrogestureBits
import com.meta.spatial.runtime.PanelShapeLayerBlendType
import com.meta.spatial.runtime.PointerEvent
import com.meta.spatial.runtime.PointerEventType
import com.meta.spatial.runtime.ReferenceSpace
import com.meta.spatial.runtime.StereoMode
import com.meta.spatial.spatialaudio.AudioSessionId
import com.meta.spatial.spatialaudio.AudioType
import com.meta.spatial.spatialaudio.SpatialAudioFeature
import com.meta.spatial.toolkit.AppSystemActivity
import com.meta.spatial.toolkit.AvatarSystem
import com.meta.spatial.toolkit.Box
import com.meta.spatial.toolkit.CylinderShapeOptions
import com.meta.spatial.toolkit.DpDisplayOptions
import com.meta.spatial.toolkit.DpPerMeterDisplayOptions
import com.meta.spatial.toolkit.Equirect180ShapeOptions
import com.meta.spatial.toolkit.Equirect360ShapeOptions
import com.meta.spatial.toolkit.Hittable
import com.meta.spatial.toolkit.Material
import com.meta.spatial.toolkit.MediaPanelRenderOptions
import com.meta.spatial.toolkit.MediaPanelSettings
import com.meta.spatial.toolkit.Mesh
import com.meta.spatial.toolkit.MeshCollision
import com.meta.spatial.toolkit.MicrogesturesSystem
import com.meta.spatial.toolkit.PanelRenderMode
import com.meta.spatial.toolkit.PixelDisplayOptions
import com.meta.spatial.toolkit.QuadShapeOptions
import com.meta.spatial.toolkit.Scale
import com.meta.spatial.toolkit.Transform
import com.meta.spatial.toolkit.UIPanelRenderOptions
import com.meta.spatial.toolkit.UIPanelSettings
import com.meta.spatial.toolkit.UIPanelShapeOptions
import com.meta.spatial.toolkit.VideoSurfacePanelRegistration
import com.meta.spatial.toolkit.Visible
import com.meta.spatial.toolkit.createPanelEntity
import com.meta.spatial.vr.LocomotionSystem
import com.meta.spatial.vr.VRFeature
import kotlin.math.abs
import kotlin.math.exp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import rest.daly.cinema.App
import rest.daly.cinema.MainActivity
import rest.daly.cinema.R
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.core.HallAct
import rest.daly.cinema.core.HallAim
import rest.daly.cinema.core.HallEyes
import rest.daly.cinema.core.HallForm
import rest.daly.cinema.core.HallKey
import rest.daly.cinema.core.HallKeys
import rest.daly.cinema.core.HallRate
import rest.daly.cinema.core.HallRoom
import rest.daly.cinema.core.HallScreen
import rest.daly.cinema.core.HallSeat
import rest.daly.cinema.core.HallShape
import rest.daly.cinema.core.HallSpot
import rest.daly.cinema.player.PlayerModel

/**
 * Кинозал: тот же плеер, что и в окне, но кадр идёт прямо в слой шлема — без перерисовки в сцене, поэтому без потери чёткости.
 * Экран и панели стоят вокруг головы зрителя (`HallSeat`) и за головой не ездят: двигают их только рука, ползунок и «перед собой».
 */
class CinemaActivity : AppSystemActivity() {
    companion object {
        /** Открытый зал: для проверок по кабелю */
        internal var now: CinemaActivity? = null
            private set
        /** Точек на метр у панелей под рукой: строка в 14 sp на расстоянии панели видна под углом почти в градус */
        private const val DENSITY = 780f
        val BAR_WIDTH: Dp = 840.dp; val BAR_HEIGHT: Dp = 340.dp
        val SIDE_WIDTH: Dp = 460.dp; val SIDE_HEIGHT: Dp = 640.dp

        /** Фильм шёл, когда нажали «В кинозал»: окно могло уйти раньше, чем открылся зал, и поставить паузу */
        private var going = false

        fun open(app: AppModel, c: Context) {
            going = (app.player ?: return).isPlaying
            // Окно отдаёт фильм, только когда зал уже открылся: шлем может отложить запуск, пока ищет себя в комнате
            c.startActivity(Intent(c, CinemaActivity::class.java).setAction(Intent.ACTION_MAIN).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }

    private val app: AppModel get() = (application as App).model
    private val sound = SpatialAudioFeature()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private lateinit var player: PlayerModel
    internal lateinit var hall: Hall
        private set

    override fun registerFeatures(): List<SpatialFeature> = listOf(VRFeature(this, handMicrogestureLocomotion = false), ComposeFeature(), sound)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val p = app.player
        // Систему перезапустили, а фильма уже нет: показывать нечего
        if (p == null) { app.hall = false; finish(); return }
        player = p
        hall = Hall(app, p)
        p.session?.let(hall::meet)
        app.hall = true
        CinemaActivity.now = this
        if (going) { going = false; p.play() }
        window.addFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    }

    // ─── Сцена ───

    private var screen: Entity? = null
    private var over: Entity? = null
    private var bar: Entity? = null
    private var side: Entity? = null
    private var walls: List<Entity> = emptyList()
    private var ready = false
    /** Где зритель. Пока шлем не нашёл пол, места нет */
    private var seat: HallSeat? = null
    /** Куда экран едет и где он сейчас: рывков нет */
    private var now: HallScreen? = null

    override fun onSceneReady() {
        super.onSceneReady()
        if (!::hall.isInitialized) return
        scene.setReferenceSpace(ReferenceSpace.LOCAL_FLOOR)
        scene.setViewOrigin(0f, 0f, 0f, 0f)
        // В зале не ходят: стик занят перемоткой и громкостью
        systemManager.unregisterSystem<LocomotionSystem>()
        systemManager.registerSystem(HallInput(hall, { seat?.eye ?: scene.getViewerPose().t.point() }, { SystemClock.uptimeMillis() - aimedAt < 120 }, ::act))
        systemManager.findSystem<IsdkSystem>().registerObserver(::pointed)
        runCatching { systemManager.findSystem<MicrogesturesSystem>().addListener { bit, on -> if (on) gesture(bit) } }.onFailure { Log.i("DalyCinema", "микрожестов нет: ${it.message}") }

        ui(R.id.hall_bar, BAR_WIDTH, BAR_HEIGHT) { HallBar(hall, ::act) }
        ui(R.id.hall_side, SIDE_WIDTH, SIDE_HEIGHT) { HallPanel(hall, ::act) }
        registerPanel(ComposeViewPanelRegistration(R.id.hall_over, { _, c -> panel(c) { HallOver(hall, aspect) } }, {
            val w = 960f; val h = w / aspect.toFloat()
            UIPanelSettings(flat(1f, (1 / aspect).toFloat()), DpDisplayOptions(w, h, 240), UIPanelRenderOptions(PanelRenderMode.Layer(PanelShapeLayerBlendType.ALPHA_BLEND)))
        }) { _, p, _ -> p.layer?.setZIndex(1) })
        registerPanel(VideoSurfacePanelRegistration(R.id.hall_screen, { _, s -> player.exo.setVideoSurface(s) }, {
            val f = hall.form; val size = frame
            MediaPanelSettings(
                when (f.shape) {
                    HallShape.flat -> if (hall.settings.screen.curved) CylinderShapeOptions(CURVE, 1f, (1 / aspect).toFloat()) else QuadShapeOptions(1f, (1 / aspect).toFloat())
                    HallShape.dome -> Equirect180ShapeOptions(DOME)
                    HallShape.sphere -> Equirect360ShapeOptions(DOME)
                },
                PixelDisplayOptions(size.first, size.second),
                MediaPanelRenderOptions(stereoMode = when (f.eyes) { HallEyes.one -> StereoMode.None; HallEyes.beside -> StereoMode.LeftRight; HallEyes.above -> StereoMode.UpDown }, zIndex = 0),
            )
        }))
        bar = Entity.createPanelEntity(R.id.hall_bar, Transform(), Visible(false))
        side = Entity.createPanelEntity(R.id.hall_side, Transform(), Visible(false))
        ready = true
        follow()
    }

    /** Гнутый и плоский экран: ширина — метр, остальное даёт масштаб. Радиус больше ширины в 1,3 раза — дуга в 44°, как у широких залов */
    private val CURVE = 1.3f
    private val DOME = 60f
    private fun flat(w: Float, h: Float): UIPanelShapeOptions = if (hall.settings.screen.curved && hall.form.shape == HallShape.flat) CylinderShapeOptions(CURVE, w, h) else QuadShapeOptions(w, h)

    private fun ui(id: Int, w: Dp, h: Dp, content: @Composable () -> Unit) = registerPanel(ComposeViewPanelRegistration(id, { _, c -> panel(c, content) }, {
        UIPanelSettings(QuadShapeOptions(w.value / DENSITY, h.value / DENSITY), DpPerMeterDisplayOptions(DENSITY, 1.4f), UIPanelRenderOptions(PanelRenderMode.Layer(PanelShapeLayerBlendType.ALPHA_BLEND)))
    }) { _, p, _ -> p.layer?.setZIndex(2) })
    private fun panel(c: Context, content: @Composable () -> Unit) = ComposeView(c).apply { setContent { HallTheme(app, content) } }

    /** Размер кадра: что показывает плеер, а пока не показал — что обещал сервер */
    private val frame: Pair<Int, Int> get() {
        val v = player.exo.videoSize
        if (v.width > 0 && v.height > 0) return v.width to v.height
        val f = player.session?.version
        return (f?.width?.takeIf { it > 0 } ?: 1920) to (f?.height?.takeIf { it > 0 } ?: 1080)
    }
    /** Стороны того, что видит глаз. У полусферы и сферы реплики живут на обычном экране 16:9 */
    private val aspect: Double get() = if (hall.form.shape == HallShape.flat) frame.let { hall.form.aspect(it.first, it.second) } else 16.0 / 9

    private data class Look(val form: HallForm, val curved: Boolean, val aspect: Double)
    private var look: Look? = null
    /** Форма слоя меняется только с новым слоем: прежний убираем, кадр на это время замирает */
    private fun build() {
        val want = Look(hall.form, hall.settings.screen.curved, (aspect * 1000).toInt() / 1000.0)
        if (!ready || seat == null || want == look) return
        look = want
        screen?.let { player.exo.clearVideoSurface(); it.destroy() }
        over?.destroy()
        screen = Entity.createPanelEntity(R.id.hall_screen, Transform(), Scale(), Hittable(MeshCollision.NoCollision))
        over = Entity.createPanelEntity(R.id.hall_over, Transform(), Scale(), Hittable(MeshCollision.NoCollision))
        place(); voice()
        Log.i("DalyCinema", "экран: $want, кадр $frame")
    }

    private fun HallSpot.pose() = Pose(Vector3(at.x.toFloat(), at.y.toFloat(), at.z.toFloat()), Quaternion(-tilt.toFloat(), turn.toFloat(), 0f))
    private fun place() {
        val seat = seat ?: return; val s = now ?: return
        val flat = hall.form.shape == HallShape.flat
        val size = s.width.toFloat()
        if (flat) {
            screen?.put(seat.spot(s.aim).pose(), size, s.curved)
            // Реплики чуть ближе кадра, но на вид там же
            over?.put(seat.spot(s.aim.copy(far = s.far * 0.985)).pose(), size * 0.985f, s.curved)
        } else {
            screen?.put(HallSpot(seat.eye, seat.turn + s.side, 0.0).pose(), 1f)
            over?.put(seat.spot(HallAim(s.side, -6.0, 2.2)).pose(), 2.4f)
        }
        val shown = if (flat) s else HallScreen(width = 2.4, far = 2.2, side = s.side, up = -6.0)
        bar?.setComponent(Transform(seat.spot(shown.panel(aspect)).pose()))
        side?.setComponent(Transform(seat.spot(shown.beside()).pose()))
    }
    /** Слой-цилиндр привязан к своей оси, а не к поверхности: ось ставим ближе к зрителю на радиус */
    private fun Entity.put(p: Pose, size: Float, curved: Boolean = false) {
        setComponent(Transform(if (curved) p * Pose(Vector3(0f, 0f, -CURVE * size), Quaternion()) else p))
        setComponent(Scale(Vector3(size, size, size)))
    }

    /** «Перед собой»: где голова сейчас и куда смотрит */
    private fun sit() {
        val v = scene.getViewerPose()
        val gaze = v.q * Vector3(0f, 0f, 1f)
        seat = HallSeat.of(v.t.point(), gaze.point(), (v.q * Vector3(0f, 1f, 0f)).point())
        hall.screen { it.ahead(Math.toDegrees(kotlin.math.asin(gaze.y.toDouble().coerceIn(-1.0, 1.0)))) }
        hall.save()
        // Просили сами: экран встаёт на место сразу, а не едет через комнату
        now = hall.settings.screen
        room(); place()
    }
    override fun onRecenter(isUserInitiated: Boolean) { super.onRecenter(isUserInitiated); if (ready && seat != null) sit() }

    private var ticked = 0L
    private var frames = 0
    private var sure = false
    override fun onSceneTick() {
        super.onSceneTick()
        if (!ready) return
        val t = SystemClock.uptimeMillis(); val dt = (t - ticked).coerceIn(1, 100); ticked = t
        if (!sure) {
            // Первые кадры голова ещё в нуле, иногда и секунду-другую: экран всё равно показываем, а место уточняем, как только шлем его узнал
            val found = scene.getViewerPose().t.length() > 0.05f
            if (!found && (seat != null || frames++ < 90)) { if (seat == null) return }
            else { sure = found; sit(); build(); return }
        }
        val want = hall.settings.screen; val s = now ?: want
        if (s == want) return
        val k = 1 - exp(-dt / 70.0)
        fun near(a: Double, b: Double) = if (abs(a - b) < 0.002) b else a + (b - a) * k
        now = want.copy(width = near(s.width, want.width), far = near(s.far, want.far), side = near(s.side, want.side), up = near(s.up, want.up))
        place()
    }

    // ─── Вокруг ───

    private fun room() {
        val r = hall.settings.room
        scene.enablePassthrough(r == HallRoom.mine)
        scene.setPassthroughLUT(if (r == HallRoom.mine) Lut.fromScale((1 - hall.settings.dim).toFloat().coerceIn(0f, 1f).let { Vector3(it, it, it) }) else null)
        walls.forEach { it.destroy() }
        walls = if (r == HallRoom.hall) seat?.let(::walls).orEmpty() else emptyList()
    }
    /** Тёмный зал: стены, пол и потолок почти чёрные, без узоров — взгляду не за что зацепиться, а край света от экрана виден */
    private fun walls(seat: HallSeat): List<Entity> {
        val back = Pose(Vector3(seat.eye.x.toFloat(), 0f, seat.eye.z.toFloat()), Quaternion(0f, seat.turn.toFloat(), 0f))
        fun box(x: Float, y: Float, z: Float, w: Float, h: Float, d: Float, grey: Float) = Entity.create(
            listOf(
                Mesh("mesh://box".toUri(), hittable = MeshCollision.NoCollision), Box(Vector3(-w / 2, -h / 2, -d / 2), Vector3(w / 2, h / 2, d / 2)),
                Material().apply { baseColor = Color4(grey, grey, grey * 1.06f, 1f); unlit = true }, Transform(back * Pose(Vector3(x, y, z), Quaternion())),
            ),
        )
        val out = mutableListOf(box(0f, -0.05f, 4f, 18f, 0.1f, 22f, 0.030f), box(0f, 8f, 4f, 18f, 0.1f, 22f, 0.012f), box(0f, 4f, 15f, 18f, 8f, 0.1f, 0.016f), box(0f, 4f, -7f, 18f, 8f, 0.1f, 0.012f))
        for (x in listOf(-9f, 9f)) {
            out += box(x, 4f, 4f, 0.1f, 8f, 22f, 0.020f)
            for (i in 0..5) out += box(x * 0.985f, 4f, -5f + i * 3.6f, 0.18f, 8f, 0.5f, 0.028f)
        }
        return out
    }

    // ─── Нажатия ───

    @Volatile private var aimedAt = 0L
    private fun pointed(e: PointerEvent) {
        if (e.type == PointerEventType.Unhover.id || e.type == PointerEventType.Cancel.id) return
        aimedAt = SystemClock.uptimeMillis()
        if (e.source == bar || e.source == side) hall.show()
    }
    private fun gesture(bit: Int) {
        val k = when (bit) {
            MicrogestureBits.LeftMicrogestureSwipeLeft, MicrogestureBits.RightMicrogestureSwipeLeft -> HallKey.SwipeLeft
            MicrogestureBits.LeftMicrogestureSwipeRight, MicrogestureBits.RightMicrogestureSwipeRight -> HallKey.SwipeRight
            MicrogestureBits.LeftMicrogestureSwipeForward, MicrogestureBits.RightMicrogestureSwipeForward -> HallKey.SwipeForward
            MicrogestureBits.LeftMicrogestureSwipeBack, MicrogestureBits.RightMicrogestureSwipeBack -> HallKey.SwipeBack
            MicrogestureBits.LeftMicrogestureTapThumb, MicrogestureBits.RightMicrogestureTapThumb -> HallKey.ThumbTap
            else -> return
        }
        HallKeys.act(k, hall.held)?.let(::act)
    }
    internal fun act(a: HallAct) {
        Log.d("DalyCinema", "зал: $a")
        when (a) {
            HallAct.Toggle -> { player.toggle(); hall.show() }
            HallAct.Back10 -> { player.jump(-10); hall.show() }
            HallAct.Forward10 -> { player.jump(10); hall.show() }
            HallAct.Louder -> louder(1)
            HallAct.Quieter -> louder(-1)
            HallAct.Bigger -> hall.screen { it.copy(width = it.width * 1.012) }
            HallAct.Smaller -> hall.screen { it.copy(width = it.width / 1.012) }
            HallAct.Recenter -> sit()
            HallAct.Panel -> if (hall.bar) { hall.bar = false; hall.side = null } else hall.show()
            HallAct.Return -> if (hall.side != null) hall.side = null else leave()
        }
    }
    private fun louder(by: Int) {
        val m = getSystemService(AudioManager::class.java)
        m.adjustStreamVolume(AudioManager.STREAM_MUSIC, by, 0)
        hall.volume = m.getStreamVolume(AudioManager.STREAM_MUSIC) * 100 / m.getStreamMaxVolume(AudioManager.STREAM_MUSIC).coerceAtLeast(1)
        volumeAt++
    }
    private var volumeAt by mutableIntStateOf(0)

    // ─── Что меняется по ходу фильма ───

    private fun follow() {
        scope.launch { snapshotFlow { Triple(hall.settings.room, hall.settings.dim, seat != null) }.collect { if (seat != null) room() } }
        scope.launch { snapshotFlow { Triple(hall.settings.placed, player.audio?.channels ?: 2, player.phase) }.collect { voice() } }
        scope.launch { snapshotFlow { player.session?.id }.collect { player.session?.let(hall::meet) } }
        // Форма, изгиб и стороны кадра: размер настоящего кадра плеер узнаёт не сразу
        scope.launch { snapshotFlow { listOf(hall.form, hall.settings.screen.curved, player.pictureAspect, player.session?.id) }.collect { build() } }
        scope.launch { snapshotFlow { player.phase to player.session?.version?.id }.collect { rate() } }
        scope.launch { snapshotFlow { hall.volume to volumeAt }.collectLatest { if (it.first != null) { delay(1400); hall.volume = null } } }
        scope.launch {
            snapshotFlow { listOf(hall.wake, player.isPlaying, player.isBuffering, hall.side, hall.scrub != null) }.collectLatest {
                delay(3500)
                if (player.isPlaying && !player.isBuffering && hall.side == null && hall.scrub == null) hall.bar = false
            }
        }
        scope.launch { snapshotFlow { player.isPlaying }.collect { if (!it) hall.show() } }
        scope.launch { snapshotFlow { player.together?.room?.id }.collect { if (it != null && player.together?.isHost == true) hall.side = HallSide.Together } }
        // Пока стикер в руке, в кадр целятся
        scope.launch { snapshotFlow { player.together?.hand != null }.collect { on -> over?.setComponent(Hittable(if (on) MeshCollision.LineTest else MeshCollision.NoCollision)) } }
        scope.launch { snapshotFlow { hall.barSeen to (hall.side != null) }.collect { (b, s) -> bar?.setComponent(Visible(b)); side?.setComponent(Visible(s)); hands(b || s) } }
        // Фильм закрыли или он кончился
        scope.launch { snapshotFlow { app.playerVisible && app.player === player }.collect { if (!it) leave() } }
    }
    /** Пока смотрят, рук и контроллеров в темноте не видно */
    private fun hands(on: Boolean) = systemManager.findSystem<AvatarSystem>().run { setShowControllers(on); setShowHands(on) }

    /** Кадр фильма должен стоять целое число кадров шлема: иначе панорамы дёргаются */
    private fun rate() {
        val fps = player.exo.videoFormat?.frameRate?.takeIf { it > 0 }?.toDouble() ?: player.session?.version?.video?.fps ?: return
        val hz = HallRate.order(fps).firstOrNull { scene.requestExactDisplayRate(it.toFloat()) }
        Log.i("DalyCinema", "кадров $fps — экран $hz Гц")
    }
    internal fun tell() {
        val v = player.exo.videoFormat; val d = player.exo.videoDecoderCounters
        Log.i("DalyCinema", "зал: ${hall.settings}, форма ${hall.form}, кадр $frame, глаз видит $aspect, место $seat, сейчас $now")
        Log.i("DalyCinema", "голова ${scene.getViewerPose()}, экран на месте ${screen?.tryGetComponent<Transform>()?.transform}, пульт ${bar?.tryGetComponent<Transform>()?.transform}")
        Log.i("DalyCinema", "видео ${v?.sampleMimeType} ${v?.width}x${v?.height} ${v?.frameRate}, показано ${d?.renderedOutputBufferCount}, потеряно ${d?.droppedBufferCount}, ${player.positionMs} мс, идёт ${player.isPlaying}, экран ${scene.getConfirmedFrameRate()} Гц")
    }
    /** Моно и стерео идут от экрана; многоканальный звук не трогаем: в нём свои стороны */
    private fun voice() {
        val e = screen ?: return
        val channels = player.audio?.channels ?: 2
        if (hall.settings.placed && channels <= 2 && player.exo.audioSessionId != 0) {
            sound.registerAudioSessionId(VOICE, player.exo.audioSessionId)
            e.setComponent(AudioSessionId(VOICE, if (channels == 1) AudioType.MONO else AudioType.STEREO))
        } else e.tryRemoveComponent<AudioSessionId>() // метки может и не быть
    }
    private val VOICE = 1

    // ─── Шлем сняли, ушли, вернулись ───

    private var paused = false
    override fun onHMDUnmounted() { super.onHMDUnmounted(); Log.i("DalyCinema", "шлем сняли"); if (::player.isInitialized && player.isPlaying) { paused = true; player.pause() } }
    override fun onHMDMounted() { super.onHMDMounted(); Log.i("DalyCinema", "шлем надели"); if (::player.isInitialized && paused) { paused = false; player.play() } }

    private var left = false
    /** Обратно в окно: фильм идёт дальше с того же места */
    internal fun leave() {
        if (left) return
        left = true
        hall.save()
        clear()
        app.hall = false
        val window = PendingIntent.getActivity(applicationContext, 0, Intent(applicationContext, MainActivity::class.java).setAction(Intent.ACTION_MAIN).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        startActivity(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_HOME).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra("extra_launch_in_home_pending_intent", window))
        finish()
    }
    /** Слои убираем до выхода: с живыми система роняет приложение */
    private fun clear() {
        scope.cancel()
        ready = false
        if (screen != null) player.exo.clearVideoSurface()
        (listOf(screen, over, bar, side) + walls).forEach { it?.destroy() }
        screen = null; over = null; bar = null; side = null; walls = emptyList()
    }
    override fun onSpatialShutdown() {
        if (CinemaActivity.now === this) CinemaActivity.now = null
        // Закрыли из меню шлема, а не кнопкой
        if (::hall.isInitialized && !left) { left = true; player.pause(); hall.save(); clear(); app.hall = false }
        super.onSpatialShutdown()
    }
    /** Система просит «назад»: у зала это то же, что B */
    @Deprecated("Deprecated in Java") override fun onBackPressed() = act(HallAct.Return)
}
