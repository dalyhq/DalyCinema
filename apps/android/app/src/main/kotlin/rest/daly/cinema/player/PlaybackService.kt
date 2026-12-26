@file:androidx.annotation.OptIn(UnstableApi::class)

package rest.daly.cinema.player

import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import androidx.media3.common.PlaybackParameters
import androidx.media3.common.Player
import androidx.media3.common.ForwardingSimpleBasePlayer
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.CommandButton
import androidx.media3.session.MediaController
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import rest.daly.cinema.App
import rest.daly.cinema.MainActivity
import rest.daly.cinema.core.L

/**
 * Пока играет, держит приложение живым за заблокированным экраном и показывает плеер в шторке.
 * Сам ничего не включает: видео живёт в PlayerModel.
 */
class PlaybackService : MediaSessionService() {
    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = (application as App).model.player?.remote?.session
    /** Приложение смахнули из недавних — смотреть больше некому */
    override fun onTaskRemoved(rootIntent: Intent?) {
        (application as App).model.run { go { closePlayer() } }
        stopSelf()
    }
}

/** Экран блокировки, наушники, шторка, клавиши медиа */
class Remote(private val context: Context, private val model: PlayerModel) {
    /** Команды идут через модель: в комнате пауза и перемотка общие, а следующую серию знает только она */
    private inner class Door(p: Player) : ForwardingSimpleBasePlayer(p) {
        override fun getState(): State = super.getState().let { s ->
            s.buildUpon().setAvailableCommands(s.availableCommands.buildUpon().addIf(Player.COMMAND_SEEK_TO_NEXT, model.session?.next?.available == true).removeAll(Player.COMMAND_SEEK_TO_PREVIOUS, Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM, Player.COMMAND_STOP).build()).build()
        }
        override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> { if (playWhenReady) model.play() else model.pause(); return Futures.immediateVoidFuture() }
        override fun handleSeek(mediaItemIndex: Int, positionMs: Long, seekCommand: Int): ListenableFuture<*> {
            if (seekCommand == Player.COMMAND_SEEK_TO_NEXT || seekCommand == Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM) model.app.go { model.playNext() } else model.seek(positionMs.toInt())
            return Futures.immediateVoidFuture()
        }
        override fun handleSetPlaybackParameters(playbackParameters: PlaybackParameters): ListenableFuture<*> { model.changeRate(playbackParameters.speed); return Futures.immediateVoidFuture() }
        fun fresh() = invalidateState()
    }
    private val door = Door(model.exo)
    private fun button(icon: Int, command: Int, name: String) = CommandButton.Builder(icon).setPlayerCommand(command).setDisplayName(name)
    val session: MediaSession = MediaSession.Builder(context, door).setId("player-${System.identityHashCode(model)}")
        .setSessionActivity(PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java).setAction(Intent.ACTION_MAIN), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
        .setMediaButtonPreferences(listOf(
            button(CommandButton.ICON_SKIP_BACK_10, Player.COMMAND_SEEK_BACK, L("Назад на 10 секунд")).build(),
            button(CommandButton.ICON_SKIP_FORWARD_10, Player.COMMAND_SEEK_FORWARD, L("Вперёд на 10 секунд")).build(),
            button(CommandButton.ICON_NEXT, Player.COMMAND_SEEK_TO_NEXT, L("Следующая серия")).setSlots(CommandButton.SLOT_FORWARD_SECONDARY, CommandButton.SLOT_OVERFLOW).build(),
        )).build()
    /** Подключение к службе её и поднимает; но играющую служба запускает сама себя, поэтому гасим её отдельно */
    private val bound = MediaController.Builder(context, SessionToken(context, ComponentName(context, PlaybackService::class.java))).buildAsync()

    fun update() = door.fresh()
    fun release() { MediaController.releaseFuture(bound); session.release(); context.stopService(Intent(context, PlaybackService::class.java)) }
}
