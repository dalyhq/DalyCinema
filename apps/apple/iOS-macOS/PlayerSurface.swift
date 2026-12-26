import AVKit
import MediaPlayer
import SwiftUI

/// Слой видео. Живёт в PlayerModel, а не на экране: «картинка в картинке» переживает закрытие экрана.
final class PlayerSurfaceView: PlatformView, AVPictureInPictureControllerDelegate {
    private weak var model: PlayerModel?
    private let video = AVPlayerLayer()
    private var pip: AVPictureInPictureController?
    private var restored = false
    private let better: UpscaleView

    init(model: PlayerModel) {
        better = model.upscale.view
        self.model = model
        super.init(frame: .zero)
        video.player = model.player
        video.videoGravity = .resizeAspect
        #if os(macOS)
        wantsLayer = true
        layer = CALayer()
        layer?.backgroundColor = .black
        layer?.addSublayer(video)
        #else
        backgroundColor = .black
        layer.addSublayer(video)
        #endif
        addSubview(better)
        if AVPictureInPictureController.isPictureInPictureSupported() {
            pip = AVPictureInPictureController(playerLayer: video)
            pip?.delegate = self
            #if os(iOS) || os(visionOS)
            pip?.canStartPictureInPictureAutomaticallyFromInline = true
            #endif
        }
    }
    @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }

    #if os(macOS)
    override func layout() { super.layout(); fit() }
    #else
    override func layoutSubviews() { super.layoutSubviews(); fit() }
    #endif
    private func fit() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        video.frame = bounds
        better.frame = bounds
        CATransaction.commit()
    }

    var canPiP: Bool { pip != nil }
    func startPiP() { pip?.startPictureInPicture() }
    func toggleFill() {
        video.videoGravity = video.videoGravity == .resizeAspect ? .resizeAspectFill : .resizeAspect
        model?.filled = video.videoGravity == .resizeAspectFill
        model?.upscale.refresh()
    }
    func detach() { pip?.stopPictureInPicture(); pip?.delegate = nil; video.player = nil }

    // Делегат приходит в главном потоке
    nonisolated func pictureInPictureControllerDidStartPictureInPicture(_ c: AVPictureInPictureController) {
        MainActor.assumeIsolated { restored = false; model?.pictureInPicture = true; model?.app?.playerVisible = false }
    }
    nonisolated func pictureInPictureController(_ c: AVPictureInPictureController, restoreUserInterfaceForPictureInPictureStopWithCompletionHandler done: @escaping (Bool) -> Void) {
        MainActor.assumeIsolated { restored = true; model?.app?.playerVisible = true }
        done(true)
    }
    nonisolated func pictureInPictureControllerDidStopPictureInPicture(_ c: AVPictureInPictureController) {
        MainActor.assumeIsolated {
            model?.pictureInPicture = false
            // Крестик на окошке — закрыть просмотр, разворот — вернуться к нему
            if !restored, let app = model?.app, !app.playerVisible { Task { await app.closePlayer() } }
        }
    }
}

#if os(macOS)
struct PlayerSurface: NSViewRepresentable {
    let model: PlayerModel
    func makeNSView(context: Context) -> NSView { Host(model.surface) }
    func updateNSView(_ v: NSView, context: Context) { (v as? Host)?.take(model.surface) }
    final class Host: NSView {
        init(_ v: NSView) { super.init(frame: .zero); take(v) }
        @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }
        func take(_ v: NSView) {
            guard v.superview !== self else { return }
            subviews.forEach { $0.removeFromSuperview() }
            v.frame = bounds; v.autoresizingMask = [.width, .height]; addSubview(v)
        }
    }
}
struct AirPlayButton: NSViewRepresentable {
    let player: AVPlayer
    func makeNSView(context: Context) -> AVRoutePickerView {
        let v = AVRoutePickerView()
        v.isRoutePickerButtonBordered = false
        v.setRoutePickerButtonColor(.white, for: .normal)
        v.player = player
        return v
    }
    func updateNSView(_ v: AVRoutePickerView, context: Context) {}
}
#else
struct PlayerSurface: UIViewRepresentable {
    let model: PlayerModel
    func makeUIView(context: Context) -> Host { Host(model.surface) }
    func updateUIView(_ v: Host, context: Context) { v.take(model.surface) }
    final class Host: UIView {
        init(_ v: UIView) { super.init(frame: .zero); take(v) }
        @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }
        func take(_ v: UIView) {
            guard v.superview !== self else { return }
            subviews.forEach { $0.removeFromSuperview() }
            v.frame = bounds; v.autoresizingMask = [.flexibleWidth, .flexibleHeight]; addSubview(v)
        }
    }
}
struct AirPlayButton: UIViewRepresentable {
    let player: AVPlayer
    func makeUIView(context: Context) -> AVRoutePickerView {
        let v = AVRoutePickerView()
        v.tintColor = .white
        v.activeTintColor = UIColor(Color.amber)
        v.prioritizesVideoDevices = true
        return v
    }
    func updateUIView(_ v: AVRoutePickerView, context: Context) {}
}
#endif

/// Экран блокировки, наушники, клавиши медиа.
@MainActor
final class RemoteCommands {
    private weak var model: PlayerModel?
    private var tokens: [(MPRemoteCommand, Any)] = []
    private var artworkFor: String?
    private var artwork: MPMediaItemArtwork?

    init(model: PlayerModel) {
        self.model = model
        let c = MPRemoteCommandCenter.shared()
        c.skipForwardCommand.preferredIntervals = [10]
        c.skipBackwardCommand.preferredIntervals = [10]
        on(c.playCommand) { $0.play() }
        on(c.pauseCommand) { $0.pause() }
        on(c.togglePlayPauseCommand) { $0.toggle() }
        on(c.skipForwardCommand) { $0.jump(10) }
        on(c.skipBackwardCommand) { $0.jump(-10) }
        on(c.nextTrackCommand) { m in Task { await m.playNext() } }
        let token = c.changePlaybackPositionCommand.addTarget { [weak self] e in
            guard let t = (e as? MPChangePlaybackPositionCommandEvent)?.positionTime else { return .commandFailed }
            Task { @MainActor in self?.model?.seek(to: Int(t * 1000)) }
            return .success
        }
        tokens.append((c.changePlaybackPositionCommand, token))
    }

    private func on(_ command: MPRemoteCommand, _ run: @escaping @MainActor @Sendable (PlayerModel) -> Void) {
        let token = command.addTarget { [weak self] _ in
            Task { @MainActor in if let m = self?.model { run(m) } }
            return .success
        }
        tokens.append((command, token))
    }

    func update() {
        guard let m = model, let s = m.session else { return }
        var info: [String: Any] = [
            MPMediaItemPropertyTitle: s.episode?.title ?? s.title.title,
            MPMediaItemPropertyPlaybackDuration: Double(m.durationMs) / 1000,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: Double(m.positionMs) / 1000,
            MPNowPlayingInfoPropertyPlaybackRate: m.isPlaying && !m.isBuffering ? Double(m.rate) : 0,
            MPNowPlayingInfoPropertyMediaType: MPNowPlayingInfoMediaType.video.rawValue,
        ]
        if let e = s.episode { info[MPMediaItemPropertyArtist] = L("\(s.title.title) · \(e.season) сезон, \(e.number) серия") }
        if let artwork { info[MPMediaItemPropertyArtwork] = artwork }
        let center = MPNowPlayingInfoCenter.default()
        center.nowPlayingInfo = info
        center.playbackState = m.isPlaying ? .playing : .paused
        MPRemoteCommandCenter.shared().nextTrackCommand.isEnabled = s.next?.available == true

        let path = s.title.poster ?? s.title.backdrop
        guard artworkFor != path, let url = m.api.image(path, width: 640) else { return }
        artworkFor = path
        Task { [weak self] in
            guard let image = await ImageStore.shared.image(url) else { return }
            self?.artwork = Self.wrap(image)
            self?.update()
        }
    }
    /// Обложку система просит из своего потока
    private nonisolated static func wrap(_ image: CGImage) -> MPMediaItemArtwork {
        let size = CGSize(width: image.width, height: image.height)
        #if os(macOS)
        return MPMediaItemArtwork(boundsSize: size) { @Sendable _ in NSImage(cgImage: image, size: size) }
        #else
        return MPMediaItemArtwork(boundsSize: size) { @Sendable _ in UIImage(cgImage: image) }
        #endif
    }
    func detach() {
        for (c, t) in tokens { c.removeTarget(t) }
        tokens = []
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
    }
}
