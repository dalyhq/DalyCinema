package rest.daly.cinema.player

import android.app.PictureInPictureParams
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.graphics.Rect
import android.os.Build
import android.provider.Settings
import android.util.Rational
import android.view.OrientationEventListener
import androidx.activity.ComponentActivity
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalView
import androidx.core.app.PictureInPictureModeChangedInfo
import androidx.core.util.Consumer
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import rest.daly.cinema.app.LocalApp
import rest.daly.cinema.ui.Metrics

/** Окно под плеером: экран не гаснет, системные полосы ушли, домой — картинка в картинке. Закрыли плеер — всё как было */
@Composable
internal fun PlayerWindow(model: PlayerModel, bars: Boolean, place: () -> Rect?) {
    val a = LocalActivity.current as? ComponentActivity ?: return
    val view = LocalView.current
    val app = LocalApp.current
    DisposableEffect(bars) {
        val c = WindowCompat.getInsetsController(a.window, view)
        c.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        if (bars) c.show(WindowInsetsCompat.Type.systemBars()) else c.hide(WindowInsetsCompat.Type.systemBars())
        onDispose { c.show(WindowInsetsCompat.Type.systemBars()) }
    }
    DisposableEffect(model.isPlaying) { view.keepScreenOn = model.isPlaying; onDispose { view.keepScreenOn = false } }

    if (Metrics.tv || Metrics.quest) {
        // Ушли на главный экран телевизора — смотреть некому; за заблокированным телефоном звук идёт дальше. Сняли шлем — пауза, надели — дальше
        DisposableEffect(model) {
            var left = false
            val l = LifecycleEventObserver { _, e ->
                // Окно закрыл собой кинозал — фильм идёт дальше там
                if (app.hall) Unit
                else if (e == Lifecycle.Event.ON_STOP) { left = model.isPlaying; model.pause() }
                else if (e == Lifecycle.Event.ON_START && left && Metrics.quest) { left = false; model.play() }
            }
            a.lifecycle.addObserver(l)
            onDispose { a.lifecycle.removeObserver(l) }
        }
        return
    }
    val can = remember { a.packageManager.hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE) }
    // В шлеме окна и так стоят рядом, а из плеера уходят в кинозал — картинке в картинке там не место
    if (!can || Metrics.quest) return
    fun params(auto: Boolean): PictureInPictureParams = PictureInPictureParams.Builder()
        // Уже и шире система не разрешает
        .setAspectRatio(Rational((model.pictureAspect.coerceIn(0.42, 2.38) * 1000).toInt(), 1000)).setSourceRectHint(place())
        .apply { if (Build.VERSION.SDK_INT >= 31) setAutoEnterEnabled(auto) }.build()
    val ready = model.isPlaying && model.phase == PlayerModel.Phase.Ready
    DisposableEffect(ready, model.pictureAspect, bars) {
        runCatching { a.setPictureInPictureParams(params(ready)) }
        onDispose { runCatching { a.setPictureInPictureParams(params(false)) } }
    }
    DisposableEffect(model) {
        val home = Runnable { if (Build.VERSION.SDK_INT < 31 && !model.stepsOut && model.isPlaying && model.phase == PlayerModel.Phase.Ready) runCatching { a.enterPictureInPictureMode(params(true)) } }
        val mode = Consumer<PictureInPictureModeChangedInfo> { i ->
            model.pictureInPicture = i.isInPictureInPictureMode
            // Окошко закрыли крестиком, а не развернули: экран при этом уже остановлен
            if (!i.isInPictureInPictureMode && a.lifecycle.currentState == Lifecycle.State.CREATED) app.go { app.closePlayer() }
        }
        val back = LifecycleEventObserver { _, e -> if (e == Lifecycle.Event.ON_RESUME) model.stepsOut = false }
        a.addOnUserLeaveHintListener(home)
        a.addOnPictureInPictureModeChangedListener(mode)
        a.lifecycle.addObserver(back)
        onDispose { a.removeOnUserLeaveHintListener(home); a.removeOnPictureInPictureModeChangedListener(mode); a.lifecycle.removeObserver(back) }
    }
}

/** «Во весь экран» и «Свернуть»: кладёт экран на бок и отпускает, как только телефон держат так же — дальше он поворачивается сам */
internal class Turn(private val a: ComponentActivity) {
    private var side = false
    private val hand = object : OrientationEventListener(a) {
        override fun onOrientationChanged(degrees: Int) {
            if (degrees == ORIENTATION_UNKNOWN) return
            val lies = degrees in 60..120 || degrees in 240..300
            val stands = degrees < 30 || degrees > 330
            if (if (side) lies else stands) release()
        }
    }
    fun to(landscape: Boolean) {
        side = landscape
        a.requestedOrientation = if (landscape) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        // Автоповорот выключен человеком: держим, пока не попросят обратно
        if (Settings.System.getInt(a.contentResolver, Settings.System.ACCELEROMETER_ROTATION, 0) == 1) hand.enable()
    }
    fun release() { hand.disable(); a.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED }
}
@Composable
internal fun turn(): Turn? {
    val a = LocalActivity.current as? ComponentActivity ?: return null
    val t = remember(a) { Turn(a) }
    DisposableEffect(t) { onDispose { t.release() } }
    return t
}
