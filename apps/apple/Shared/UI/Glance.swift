import AVFoundation
import SwiftUI

/// Карточка, которую рассматривают, не открывая.
struct GlanceItem: Hashable {
    var card: TitleCard
    /// Из всего кино: на сервере может и не быть
    var wide: DiscoverItem?
    /// Что запустит кнопка, если уже известно
    var target: PlayTarget?
}

extension View {
    /// Долгое нажатие: меню, а на iPhone и iPad ещё и предпросмотр. На Mac карточка вдобавок разворачивается под курсором.
    func glance(_ item: GlanceItem, @ViewBuilder menu: () -> some View) -> some View { modifier(GlanceModifier(item: item, menu: menu())) }
}

private struct GlanceModifier<M: View>: ViewModifier {
    let item: GlanceItem
    let menu: M
    @Environment(AppModel.self) private var app
    func body(content: Content) -> some View {
        #if os(iOS) || os(visionOS)
        // Предпросмотр живёт в своём окне: окружение туда не переходит
        content.contextMenu { menu } preview: { GlancePreview(item: item).environment(app).preferredColorScheme(.dark) }.tint(.text1)
        #elseif os(macOS)
        content.contextMenu { menu }.modifier(GlanceHover(item: item, menu: AnyView(menu)))
        #else
        content.contextMenu { menu }
        #endif
    }
}

#if !os(tvOS)
/// Кадр, сведения и описание; кнопки — в меню под ним.
private struct GlancePreview: View {
    let item: GlanceItem
    @Environment(AppModel.self) private var app
    @State private var glance: Glance?
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            GlanceArt(item: item, glance: glance, width: 340)
            GlanceFacts(item: item, glance: glance).padding(16)
        }
        .frame(width: 340, alignment: .leading).background(Color.ink2)
        .task { glance = await app.glance(item) }
    }
}

extension AppModel {
    /// Старый сервер не ответит — останется то, что известно и без него
    func glance(_ item: GlanceItem) async -> Glance? {
        guard let id = item.wide.map(titleId) ?? item.card.id else { return nil }
        return try? await api?.get("/api/titles/\(id)/glance")
    }
}

struct GlanceArt: View {
    let item: GlanceItem
    let glance: Glance?
    let width: CGFloat
    @Environment(AppModel.self) private var app
    @Environment(\.accessibilityReduceMotion) private var calm
    private var target: PlayTarget? { glance?.target ?? item.target }
    var body: some View {
        RemoteImage(path: item.card.backdrop ?? item.card.poster, width: width)
            .overlay {
                if !calm, let t = glance?.trailer, let api = app.api, let url = api.resolve(t.url) { TrailerView(url: url, token: api.token).transition(.opacity) }
            }
            .frame(width: width, height: width * 9 / 16).clipped()
            .overlay(alignment: .bottomLeading) {
                VStack(alignment: .leading, spacing: 10) {
                    if item.card.logo != nil { TitleHeading(card: item.card, size: 20, logo: CGSize(width: width * 0.55, height: 56)) }
                    if let target, target.positionMs > 0 { ProgressLine(value: target.progress) }
                }
                .padding(12)
            }
    }
}

struct GlanceFacts: View {
    let item: GlanceItem
    let glance: Glance?
    private var card: TitleCard { glance?.card ?? item.card }
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if item.card.logo == nil { Text(card.title).font(.onest(18, .semibold, relativeTo: .headline)).foregroundStyle(Color.text1).lineLimit(2) }
            MetaLine(card: card, genres: 1)
            if let t = glance?.target ?? item.target, t.positionMs > 0 {
                Text([Format.place(t), Format.left(t.leftMs)].compactMap(\.self).joined(separator: " · ")).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2)
            }
            if let o = card.overview { Text(o).font(.onest(13, relativeTo: .footnote)).lineSpacing(2).foregroundStyle(Color.text3).lineLimit(3) }
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}

/// Трейлер по кругу и без звука. До первого кадра слой прозрачен: под ним остаётся картинка.
private struct TrailerView: View {
    let url: URL
    let token: String?
    @State private var player = AVQueuePlayer()
    @State private var looper: AVPlayerLooper?
    var body: some View {
        TrailerLayer(player: player).allowsHitTesting(false).accessibilityHidden(true)
            .task {
                guard let item = await silent() else { return }
                player.isMuted = true
                #if !os(visionOS)
                player.preventsDisplaySleepDuringVideoPlayback = false
                #endif
                looper = AVPlayerLooper(player: player, templateItem: item)
                player.play()
            }
            .onDisappear { looper?.disableLooping(); player.removeAllItems() }
    }

    /// Только картинка: дорожка звука, даже выключенная, остановила бы чужую музыку
    private func silent() async -> AVPlayerItem? {
        var options: [String: Any] = [AVURLAssetAllowsConstrainedNetworkAccessKey: false]
        if let token, let host = url.host(), let c = HTTPCookie(properties: [.name: "dc_session", .value: token, .domain: host, .path: "/"]) {
            options[AVURLAssetHTTPCookiesKey] = [c]
        }
        let asset = AVURLAsset(url: url, options: options), film = AVMutableComposition()
        guard let video = try? await asset.loadTracks(withMediaType: .video).first,
              let (range, turn) = try? await video.load(.timeRange, .preferredTransform), !Task.isCancelled,
              let track = film.addMutableTrack(withMediaType: .video, preferredTrackID: kCMPersistentTrackID_Invalid) else { return nil }
        try? track.insertTimeRange(range, of: video, at: .zero)
        track.preferredTransform = turn
        return AVPlayerItem(asset: film)
    }
}

#if os(macOS)
private struct TrailerLayer: NSViewRepresentable {
    let player: AVPlayer
    func makeNSView(context: Context) -> NSView {
        let v = NSView(), l = AVPlayerLayer(player: player)
        l.videoGravity = .resizeAspectFill
        v.layer = l
        v.wantsLayer = true
        return v
    }
    func updateNSView(_ v: NSView, context: Context) {}
}
#else
private struct TrailerLayer: UIViewRepresentable {
    final class Surface: UIView { override class var layerClass: AnyClass { AVPlayerLayer.self } }
    let player: AVPlayer
    func makeUIView(context: Context) -> Surface {
        let v = Surface(), l = v.layer as! AVPlayerLayer
        l.player = player
        l.videoGravity = .resizeAspectFill
        return v
    }
    func updateUIView(_ v: Surface, context: Context) {}
}
#endif
#endif
