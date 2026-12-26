import AVFoundation
import SwiftUI
import VideoToolbox

/// Что устройство играет само: от этого зависит, будет ли сервер перекодировать.
enum Caps {
    @MainActor static func current() -> ClientCaps {
        var video = ["h264", "hevc"]
        if VTIsHardwareDecodeSupported(kCMVideoCodecType_AV1) { video.append("av1") }
        #if os(tvOS)
        let platform = "tvos"
        #elseif os(visionOS)
        let platform = "visionos"
        #elseif os(macOS)
        let platform = "macos"
        #else
        let platform = UIDevice.current.userInterfaceIdiom == .pad ? "ipados" : "ios"
        #endif
        return ClientCaps(platform: platform, video: video, audio: ["aac", "ac3", "eac3", "mp3", "flac", "alac"], containers: ["mp4", "mov"],
                          hdr: AVPlayer.eligibleForHDRPlayback, maxHeight: 2160, maxChannels: 8, ass: false)
    }
}
