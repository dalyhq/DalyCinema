import AVFoundation

/// Отдаёт AVPlayer master.m3u8 с человеческими именами дорожек; всё остальное он качает с сервера сам.
final class MasterLoader: NSObject, AVAssetResourceLoaderDelegate, Sendable {
    private static let scheme = "dcmaster"
    let asset: AVURLAsset
    private let source: URL
    private let names: [String: String]

    init?(url: URL, names: [String: String]) {
        guard var c = URLComponents(url: url, resolvingAgainstBaseURL: true) else { return nil }
        c.scheme = Self.scheme
        guard let fake = c.url else { return nil }
        source = url
        self.names = names
        asset = AVURLAsset(url: fake)
        super.init()
        asset.resourceLoader.setDelegate(self, queue: .main)
    }

    func id(for name: String) -> String? { names.first { $0.value == name }?.key }

    func resourceLoader(_ loader: AVAssetResourceLoader, shouldWaitForLoadingOfRequestedResource request: AVAssetResourceLoadingRequest) -> Bool {
        let source = source, names = names
        Task { @MainActor in
            do {
                let (data, _) = try await NetworkTransport.session.data(from: source)
                let out = Data(MasterPlaylist.rewrite(String(decoding: data, as: UTF8.self), base: source, names: names).utf8)
                request.contentInformationRequest?.contentType = "public.m3u-playlist"
                request.contentInformationRequest?.contentLength = Int64(out.count)
                request.contentInformationRequest?.isByteRangeAccessSupported = false
                request.dataRequest?.respond(with: out)
                request.finishLoading()
            } catch { request.finishLoading(with: error) }
        }
        return true
    }
}
