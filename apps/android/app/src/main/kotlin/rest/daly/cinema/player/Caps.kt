@file:androidx.annotation.OptIn(UnstableApi::class)

package rest.daly.cinema.player

import android.content.Context
import android.hardware.display.DisplayManager
import android.media.AudioFormat
import android.media.MediaCodecInfo
import android.media.MediaCodecInfo.CodecProfileLevel
import android.media.MediaCodecList
import android.os.Build
import android.view.Display
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.audio.AudioCapabilities
import rest.daly.cinema.app.AppModel
import rest.daly.cinema.core.ClientCaps

/** Что устройство играет само: от этого зависит, будет ли сервер перекодировать */
fun capsNow(app: AppModel): ClientCaps {
    // Экран, наушники и приёмник меняются на ходу, а набор декодеров — нет
    val out = AudioCapabilities.getCapabilities(app.context, AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), null)
    fun passes(vararg e: Int) = e.any(out::supportsEncoding)
    return ClientCaps(
        platform = app.platform, video = Decoders.video,
        audio = (Decoders.audio + listOfNotNull(
            "ac3".takeIf { passes(AudioFormat.ENCODING_AC3) }, "eac3".takeIf { passes(AudioFormat.ENCODING_E_AC3, AudioFormat.ENCODING_E_AC3_JOC) },
            "dts".takeIf { passes(AudioFormat.ENCODING_DTS) }, "truehd".takeIf { passes(AudioFormat.ENCODING_DOLBY_TRUEHD) },
        )).distinct(),
        containers = listOf("mp4", "webm"), hdr = Decoders.hdr && screenHdr(app.context), maxHeight = Decoders.height, maxChannels = 8, ass = false,
    )
}

private fun screenHdr(c: Context): Boolean {
    val d = (c.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager).getDisplay(Display.DEFAULT_DISPLAY) ?: return false
    if (Build.VERSION.SDK_INT >= 34) return d.mode.supportedHdrTypes.isNotEmpty()
    @Suppress("DEPRECATION") return d.isHdr && d.hdrCapabilities?.supportedHdrTypes?.isNotEmpty() == true
}

private object Decoders {
    private val all = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter { !it.isEncoder }
    private fun of(mime: String) = all.mapNotNull { i -> runCatching { i to i.getCapabilitiesForType(mime) }.getOrNull() }
    /** Объявить кодек мало: полный кадр он должен успевать */
    private fun plays(mime: String, w: Int = 1920, h: Int = 1080, ok: (MediaCodecInfo, MediaCodecInfo.CodecCapabilities) -> Boolean = { _, _ -> true }) =
        of(mime).any { (i, c) -> c.videoCapabilities?.areSizeAndRateSupported(w, h, 24.0) == true && ok(i, c) }
    /** Программный AV1 греет телефон и роняет кадры: такой оставляем серверу */
    private val chip = { i: MediaCodecInfo, _: MediaCodecInfo.CodecCapabilities -> Build.VERSION.SDK_INT < 29 || i.isHardwareAccelerated }

    val video = listOfNotNull(
        // H.264 до 1080p есть у каждого Android
        "h264",
        // Аниме и 4K чаще всего в 10 битах: без них HEVC серверу не обещаем
        "hevc".takeIf { plays("video/hevc") { _, c -> c.profileLevels.any { it.profile == CodecProfileLevel.HEVCProfileMain10 } } },
        "av1".takeIf { plays("video/av01", ok = chip) },
        "vp9".takeIf { plays("video/x-vnd.on2.vp9", ok = chip) },
    )
    val audio = listOf("aac" to "audio/mp4a-latm", "ac3" to "audio/ac3", "eac3" to "audio/eac3", "mp3" to "audio/mpeg", "flac" to "audio/flac", "opus" to "audio/opus", "vorbis" to "audio/vorbis", "alac" to "audio/alac")
        .filter { (_, mime) -> of(mime).isNotEmpty() }.map { it.first }
    val height = if (listOf("video/hevc", "video/avc", "video/av01").any { plays(it, 3840, 2160) }) 2160 else 1080
    val hdr = plays("video/hevc") { _, c -> c.profileLevels.any { it.profile == CodecProfileLevel.HEVCProfileMain10HDR10 || it.profile == CodecProfileLevel.HEVCProfileMain10HDR10Plus || it.profile == CodecProfileLevel.HEVCProfileMain10 } }
}
