package rest.daly.cinema.ui

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.graphics.SurfaceTexture
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.ImageReader
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import android.util.Size
import android.view.Surface
import android.view.TextureView
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LifecycleResumeEffect
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.core.DevicePass
import rest.daly.cinema.core.L
import rest.daly.cinema.core.QrScan

private const val LOOK = "horizonos.permission.HEADSET_CAMERA"

/** Камера, которая видит комнату: у Quest 3 и 3S. Пока человек не разрешил, система может её и не показать */
private object RoomCamera {
    private val names = listOf("com.meta.extra_metadata.camera_source", "com.meta.extra_metadata.position")
    /** Тип поля в разных версиях Horizon OS разный */
    private fun CameraCharacteristics.number(name: String): Int? =
        runCatching { get(CameraCharacteristics.Key(name, Int::class.java)) }.getOrNull() ?: runCatching { get(CameraCharacteristics.Key(name, Byte::class.java))?.toInt() }.getOrNull()
    fun find(c: Context): String? = runCatching {
        val m = c.getSystemService(CameraManager::class.java)
        val all = m.cameraIdList.associateWith { id -> runCatching { m.getCameraCharacteristics(id).let { x -> names.map { x.number(it) } } }.getOrElse { listOf(null, null) } }
        Log.i("DalyCinema", "камеры: $all")
        all.filterValues { it[0] == 0 }.minByOrNull { it.value[1] ?: 9 }?.key
    }.onFailure { Log.w("DalyCinema", "камеры: $it") }.getOrNull()
    fun expected(c: Context) = Build.MODEL.startsWith("Quest 3") || find(c) != null
}

@Composable
internal fun canScan(): Boolean { val c = LocalContext.current; return remember { RoomCamera.expected(c) } }

/** Вход без набора: посмотрел на QR-код с сайта — адрес и вход уже на месте */
@Composable
internal fun ScanGate(back: String, onBack: () -> Unit) {
    val c = LocalContext.current
    val app = LocalApp.current
    var allowed by remember { mutableStateOf(c.checkSelfPermission(LOOK) == PackageManager.PERMISSION_GRANTED) }
    var refused by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    /** Код, который уже не подошёл: пока он перед глазами, сервер не дёргаем */
    var tried by remember { mutableStateOf<String?>(null) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed = it; refused = !it }
    Column(Modifier.widthIn(max = 440.dp).verticalScroll(rememberScrollState()).padding(24.dp), Arrangement.spacedBy(16.dp)) {
        Logo(22, Modifier.padding(bottom = 8.dp))
        Txt(L("Посмотрите на\u00A0QR-код"), 30, Bold)
        Txt(L("На\u00A0телефоне или компьютере откройте сайт своего DalyCinema: «Настройки», «Устройства», «Подключить шлем»."), 16, color = Color.text2)
        if (allowed) Box(Modifier.fillMaxWidth().aspectRatio(4f / 3).clip(RoundedCornerShape(14.dp)).background(Color.fill1), Alignment.Center) {
            if (busy) Txt(L("Входим…"), 17, Semi)
            else RoomView({ problem = it }) { text ->
                val pass = DevicePass.parse(text)
                if (text != tried && !busy) {
                    tried = text
                    if (pass == null) problem = L("Это другой код. Нужен тот, что\u00A0показывает ваш DalyCinema.")
                    else { busy = true; problem = null; app.go { problem = app.enter(pass); busy = false } }
                }
            }
        }
        (problem ?: if (refused) L("Без камеры код не\u00A0прочитать. Её можно разрешить в\u00A0настройках шлема или ввести адрес руками.") else null)?.let { Txt(it, 14) }
        if (!allowed) PlayButton(L("Войти по\u00A0QR-коду"), { ask.launch(LOOK) }, wide = true)
        TextButton(back, onBack, quiet = true, enabled = !busy)
    }
}

/** Что видит камера, и текст кода, как только он попался */
@Composable
private fun RoomView(onFail: (String) -> Unit, onText: (String) -> Unit) {
    val c = LocalContext.current
    val eye = remember { Eye(c.applicationContext) }
    eye.onText = onText
    eye.onFail = { onFail(L("Камера шлема не\u00A0отвечает. Закройте другие приложения или введите адрес руками.")) }
    // Сняли шлем или ушли в другое окно — камера не работает
    LifecycleResumeEffect(eye) { eye.wake(); onPauseOrDispose { eye.sleep() } }
    DisposableEffect(eye) { onDispose { eye.close() } }
    AndroidView({ TextureView(it).apply { surfaceTextureListener = eye } }, Modifier.fillMaxSize())
}

private class Eye(private val c: Context) : TextureView.SurfaceTextureListener {
    var onText: (String) -> Unit = {}
    var onFail: () -> Unit = {}
    private val main = Handler(c.mainLooper)
    private val thread = HandlerThread("qr").apply { start() }
    private val work = Handler(thread.looper)
    private val id = RoomCamera.find(c)
    private val size: Size = runCatching {
        c.getSystemService(CameraManager::class.java).getCameraCharacteristics(id!!).get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)!!
            .getOutputSizes(ImageFormat.YUV_420_888).filter { it.width * 3 == it.height * 4 && it.width <= 1600 }.maxBy { it.width }
    }.getOrDefault(Size(1280, 960))
    private var texture: SurfaceTexture? = null
    private var awake = false
    private var camera: CameraDevice? = null
    private var opening = false
    private var reader: ImageReader? = null
    private var luma = ByteArray(0)

    fun wake() { awake = true; start() }
    fun sleep() { awake = false; stop() }
    fun close() { sleep(); texture = null; work.post { thread.quitSafely() } }
    private fun fail(why: Any) { Log.w("DalyCinema", "камера: $why"); stop(); main.post { if (awake) onFail() } }

    @SuppressLint("MissingPermission")
    private fun start() {
        val texture = texture ?: return
        if (!awake || opening || camera != null) return
        if (id == null) return fail("no camera")
        opening = true
        try {
            c.getSystemService(CameraManager::class.java).openCamera(id, object : CameraDevice.StateCallback() {
                override fun onOpened(d: CameraDevice) { opening = false; if (!awake) return d.close(); camera = d; runCatching { show(d, texture) }.onFailure { fail(it) } }
                override fun onDisconnected(d: CameraDevice) { opening = false; d.close(); fail("taken") }
                override fun onError(d: CameraDevice, e: Int) { opening = false; d.close(); fail("error $e") }
            }, main)
        } catch (e: Exception) { opening = false; fail(e) }
    }
    private fun show(d: CameraDevice, texture: SurfaceTexture) {
        texture.setDefaultBufferSize(size.width, size.height)
        val seen = Surface(texture)
        val r = ImageReader.newInstance(size.width, size.height, ImageFormat.YUV_420_888, 2).also { reader = it }
        r.setOnImageAvailableListener({ from ->
            // Читаем дольше, чем камера снимает: берём свежий кадр, старые пропускаем
            val text = runCatching {
                from.acquireLatestImage()?.use { image ->
                    val p = image.planes[0]
                    val n = p.buffer.remaining()
                    if (luma.size != n) luma = ByteArray(n)
                    p.buffer.get(luma)
                    QrScan.read(luma, image.width, image.height, p.rowStride)
                }
            }.getOrNull()
            if (text != null) main.post { if (awake) onText(text) }
        }, work)
        val outputs = listOf(OutputConfiguration(seen), OutputConfiguration(r.surface))
        d.createCaptureSession(SessionConfiguration(SessionConfiguration.SESSION_REGULAR, outputs, main::post, object : CameraCaptureSession.StateCallback() {
            override fun onConfigured(s: CameraCaptureSession) {
                if (camera !== d) return
                runCatching {
                    s.setRepeatingRequest(d.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW).apply { addTarget(seen); addTarget(r.surface); set(CaptureRequest.CONTROL_MODE, CaptureRequest.CONTROL_MODE_AUTO) }.build(), null, main)
                    Log.i("DalyCinema", "камера: $size")
                }.onFailure { fail(it) }
            }
            override fun onConfigureFailed(s: CameraCaptureSession) = fail("not configured")
        }))
    }
    private fun stop() {
        camera?.close(); camera = null
        // Кадр может ещё читаться: закрываем там же, где читаем
        reader?.let { r -> work.post { r.close() } }; reader = null
    }

    override fun onSurfaceTextureAvailable(t: SurfaceTexture, w: Int, h: Int) { texture = t; start() }
    override fun onSurfaceTextureSizeChanged(t: SurfaceTexture, w: Int, h: Int) {}
    override fun onSurfaceTextureDestroyed(t: SurfaceTexture): Boolean { texture = null; stop(); return true }
    override fun onSurfaceTextureUpdated(t: SurfaceTexture) {}
}
