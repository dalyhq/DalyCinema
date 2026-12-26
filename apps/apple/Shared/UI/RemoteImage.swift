import ImageIO
import SwiftUI

/// Кеш картинок: на диске ответы, в памяти — уже раскодированные кадры.
actor ImageStore {
    static let shared = ImageStore()
    private let memory = NSCache<NSURL, CGImage>()
    private var running: [URL: Task<CGImage?, Never>] = [:]
    private let session: URLSession

    private init() {
        memory.totalCostLimit = 160 << 20
        let c = URLSessionConfiguration.default
        c.urlCache = URLCache(memoryCapacity: 8 << 20, diskCapacity: 400 << 20)
        c.httpMaximumConnectionsPerHost = 8
        c.timeoutIntervalForRequest = 20
        session = URLSession(configuration: c)
    }

    func image(_ url: URL) async -> CGImage? {
        if let hit = memory.object(forKey: url as NSURL) { return hit }
        if let t = running[url] { return await t.value }
        let session = session
        let task = Task.detached(priority: .userInitiated) { () -> CGImage? in
            guard let (data, r) = try? await session.data(from: url), (r as? HTTPURLResponse)?.statusCode ?? 200 < 300 else { return nil }
            return Self.decode(data)
        }
        running[url] = task
        let image = await task.value
        running[url] = nil
        if let image { memory.setObject(image, forKey: url as NSURL, cost: image.bytesPerRow * image.height) }
        return image
    }

    private static func decode(_ data: Data) -> CGImage? {
        guard let src = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        let o: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceShouldCacheImmediately: true,
                                  kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: 3840]
        return CGImageSourceCreateThumbnailAtIndex(src, 0, o as CFDictionary)
    }
}

/// Картинка сервера, заполняющая место. Без картинки — тихая подложка со знаком.
struct RemoteImage: View {
    let path: String?
    var width: CGFloat
    var symbol = true
    var alignment: Alignment = .center
    @Environment(AppModel.self) private var app
    @Environment(\.displayScale) private var scale
    @State private var image: CGImage?

    private var url: URL? { app.api?.image(path, width: Self.step(width * scale)) }

    /// Немного постоянных ширин, чтобы кеш сервера и устройства не дробился
    static func step(_ px: CGFloat) -> Int { [160, 320, 480, 640, 960, 1280, 1920, 2560].first { CGFloat($0) >= px } ?? 3840 }

    var body: some View {
        Color.ink2
            .overlay(alignment: alignment) {
                if let image {
                    Image(decorative: image, scale: 1).resizable().scaledToFill().transition(.opacity)
                } else if symbol {
                    Glyph().fill(Color.fill1).frame(width: 40 * Metrics.scale, height: 40 * Metrics.scale)
                }
            }
            .clipped()
            .task(id: url) {
                guard let url else { image = nil; return }
                let i = await ImageStore.shared.image(url)
                if !Task.isCancelled { withAnimation(.easeOut(duration: 0.24)) { image = i } }
            }
            .accessibilityHidden(true)
    }
}
