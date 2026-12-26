import AVFoundation
import Foundation
import Testing

private let env = ProcessInfo.processInfo.environment

/// Плеер на настоящем сервере, без экрана и звука: TEST_RUNNER_SERVER, TEST_RUNNER_TOKEN,
/// TEST_RUNNER_SERIES (сериал с опенингом и тремя озвучками), TEST_RUNNER_HDR (фильм с версией HDR).
@MainActor
@Suite(.serialized, .enabled(if: env["SERVER"] != nil && env["TOKEN"] != nil))
struct LivePlayerTests {
    private let api: APIClient
    init() throws {
        UserDefaults.standard.register(defaults: ["silent": true])
        api = APIClient(base: try #require(URL(string: env["SERVER"]!)), token: env["TOKEN"])
    }

    private func wait(_ seconds: Double = 15, _ what: String, _ ok: () -> Bool) async throws {
        let end = Date.now + seconds
        while !ok() {
            if Date.now > end { Issue.record("не дождались: \(what)"); throw CancellationError() }
            try await Task.sleep(for: .milliseconds(100))
        }
    }
    private func open(_ r: PlaybackRequest) async throws -> PlayerModel {
        let m = PlayerModel(api: api, request: r)
        await m.start()
        try await playing(m)
        return m
    }
    /// Поток открыт, место просмотра в буфере и кадр раскодирован. Ход времени не проверяем: на спящем Mac
    /// звуковая система не запускается и часы плеера стоят.
    private func playing(_ m: PlayerModel) async throws {
        try await wait(20, "поток готов") {
            if case .failed = m.phase { return true }
            guard m.phase == .ready, let i = m.player.currentItem else { return false }
            // Короткий файл бывает загружен целиком: тогда «хватит ли буфера» система не отвечает
            return i.loadedTimeRanges.contains { r in
                let r = r.timeRangeValue
                return r.containsTime(i.currentTime()) && (i.isPlaybackLikelyToKeepUp || r.end.seconds > Double(m.durationMs) / 1000 - 1)
            }
        }
        #expect(m.phase == .ready)
        let item = try #require(m.player.currentItem)
        #expect(item.presentationSize != .zero)
        #expect(item.errorLog() == nil, "\(item.errorLog()?.events.map { "\($0.errorStatusCode) \($0.errorComment ?? "")" } ?? [])")
        let out = AVPlayerItemVideoOutput(pixelBufferAttributes: nil)
        item.add(out)
        try await wait(8, "кадр раскодирован") { out.copyPixelBuffer(forItemTime: item.currentTime(), itemTimeForDisplay: nil) != nil }
        item.remove(out)
    }

    @Test func series() async throws {
        let id = try #require(env["SERIES"])
        let all: [Episode] = try await api.get("/api/titles/\(id)/episodes", ["season": "1"])
        let m = try await open(PlaybackRequest(titleId: id, episodeId: try #require(all.first).id))
        let s = try #require(m.session)
        let opening = try #require(s.markers.first { $0.type == .opening })
        // Каждая дорожка сервера находится в манифесте по имени
        let item = try #require(m.player.currentItem)
        let group = try #require(try await item.asset.loadMediaSelectionGroup(for: .audible))
        #expect(group.options.count == s.version.audio.count)

        // Перемотка в опенинг и пропуск
        m.seek(to: opening.startMs + 1000)
        try await wait(10, "предложили пропуск") { if case .skip(let k) = m.offer { k.id == opening.id } else { false } }
        try await playing(m)
        m.skip()
        try await playing(m)
        #expect(m.positionMs >= opening.endMs - 300)

        // Каждая озвучка переключается внутри той же сессии
        for a in s.version.audio {
            m.choose(audio: a)
            try await playing(m)
            #expect(m.audioId == a.id)
            #expect(m.session?.id == s.id, "смена озвучки не должна открывать новую сессию")
        }

        // Субтитры: все дорожки читаются и попадают в кадр
        for t in s.subtitles where t.format != .bitmap {
            let path = try #require(t.vttUrl); let url = try #require(api.resolve(path))
            let cues = VTT.parse(String(decoding: try await URLSession.shared.data(from: url).0, as: UTF8.self))
            #expect(!cues.isEmpty, "\(Format.subtitleName(t))")
            m.choose(subtitle: t)
            if let c = cues.first(where: { $0.endMs - $0.startMs > 800 }) {
                m.seek(to: c.startMs + 100)
                try await wait(10, "реплика «\(Format.subtitleName(t))»") { !m.cues.isEmpty }
            }
        }

        // «Картинка в картинке»: та же дорожка включается внутри потока и гаснет при возврате
        let now = try #require(m.player.currentItem)
        let legible = try #require(try await now.asset.loadMediaSelectionGroup(for: .legible))
        let text = s.subtitles.filter { $0.format != .bitmap }
        #expect(legible.options.count == text.count)
        #expect(now.currentMediaSelection.selectedMediaOption(in: legible) == nil)
        m.pictureInPicture = true
        try await wait(5, "субтитры в потоке") { now.currentMediaSelection.selectedMediaOption(in: legible) != nil }
        let shown = try #require(now.currentMediaSelection.selectedMediaOption(in: legible))
        let title = AVMetadataItem.metadataItems(from: shown.commonMetadata, filteredByIdentifier: .commonIdentifierTitle).first
        #expect(try await title?.load(.stringValue) == m.subtitleId)
        m.pictureInPicture = false
        try await wait(5, "субтитры снова наши") { now.currentMediaSelection.selectedMediaOption(in: legible) == nil }
        m.choose(subtitle: nil)
        try await wait(3, "реплики исчезли") { m.cues.isEmpty }

        // Следующая серия
        let next = try #require(s.next)
        await m.playNext()
        try await playing(m)
        #expect(m.session?.episode?.id == next.id)

        // Место просмотра доходит до сервера
        m.seek(to: 100_000)
        try await playing(m)
        let at = m.positionMs
        await m.close()
        let list: [Episode] = try await api.get("/api/titles/\(id)/episodes", ["season": String(next.season)])
        let saved = try #require(list.first { $0.id == next.id }?.positionMs)
        #expect(abs(saved - at) < 5000, "сохранено \(saved), было \(at)")
    }

    /// Настоящее воспроизведение со звуком, очень тихо. Только на разблокированном Mac: TEST_RUNNER_SOUND=1.
    @Test(.enabled(if: env["SOUND"] != nil)) func sound() async throws {
        UserDefaults.standard.set(false, forKey: "silent")
        defer { UserDefaults.standard.removeObject(forKey: "silent") }
        let id = try #require(env["SERIES"])
        let all: [Episode] = try await api.get("/api/titles/\(id)/episodes", ["season": "1"])
        let m = PlayerModel(api: api, request: PlaybackRequest(titleId: id, episodeId: try #require(all.first).id))
        m.volume = 0.01
        await m.start()
        try await wait(20, "поток готов") { m.phase == .ready }
        let item = try #require(m.player.currentItem)
        let group = try #require(try await item.asset.loadMediaSelectionGroup(for: .audible))
        for a in try #require(m.session).version.audio {
            m.choose(audio: a)
            try await Task.sleep(for: .seconds(2.5))
            #expect(item.currentMediaSelection.selectedMediaOption(in: group) != nil)
            let from = m.player.currentTime().seconds
            try await Task.sleep(for: .seconds(3))
            let went = m.player.currentTime().seconds - from
            #expect(abs(went - 3) < 0.6, "\(Format.audioName(a)): за 3 с прошло \(went)")
        }
        #expect(item.errorLog() == nil)
        await m.close()
    }

    @Test func versionsAndQuality() async throws {
        let id = try #require(env["HDR"])
        let m = try await open(PlaybackRequest(titleId: id))
        for v in try #require(m.session).versions {
            m.choose(version: v)
            try await wait(10, "версия \(v.label)") { m.session?.version.id == v.id }
            try await playing(m)
            let size = m.player.currentItem?.presentationSize ?? .zero
            print("ВЕРСИЯ:", v.label, v.codec, "→", Int(size.width), Int(size.height), m.session.map { "\($0.decision)" } ?? "")
        }
        let before = m.positionMs
        m.choose(quality: .p480)
        try await wait(10, "480p") { m.session?.quality == .p480 }
        try await playing(m)
        #expect(abs(m.positionMs - before) < 10_000, "качество меняется с того же места")
        await m.close()
    }

    /// Каждый тайтл демо-медиатеки открывается и идёт.
    @Test func everything() async throws {
        let page: Page<TitleCard> = try await api.get("/api/titles", ["limit": "60"])
        for t in page.items {
            do {
                let m = try await open(PlaybackRequest(titleId: t.id))
                let size = m.player.currentItem?.presentationSize ?? .zero
                print("ИДЁТ:", t.title, Int(size.width), Int(size.height), m.session.map { "\($0.decision)" } ?? "")
                if let b = m.session?.storyboard, let u = api.resolve(b.url.replacingOccurrences(of: "{n}", with: "0")) {
                    #expect(await ImageStore.shared.image(u) != nil, "спрайт: \(t.title)")
                }
                await m.close()
            } catch { Issue.record("не идёт: \(t.title)") }
        }
    }

    /// HEVC HDR10 копией: этот Mac может стоять с экраном без HDR, поэтому возможности объявляем сами.
    @Test func hdrCopy() async throws {
        let id = try #require(env["HDR"])
        let detail: TitleDetail = try await api.get("/api/titles/\(id)")
        let v = try #require(detail.rest.versions.first { $0.hdr != nil })
        var r = PlaybackRequest(titleId: id, versionId: v.id)
        r.caps = Caps.current()
        r.caps?.hdr = true
        let s: PlaybackSession = try await api.send("POST", "/api/playback", r)
        #expect(s.decision?.video == "copy")
        let item = AVPlayerItem(url: try #require(api.resolve(s.url)))
        let player = AVPlayer(playerItem: item)
        try await wait(20, "HDR готов") { item.status != .unknown }
        #expect(item.status == .readyToPlay, "\(item.error?.localizedDescription ?? "")")
        let out = AVPlayerItemVideoOutput(pixelBufferAttributes: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange])
        item.add(out)
        var frame: CVPixelBuffer?
        try await wait(10, "кадр HDR") { frame = out.copyPixelBuffer(forItemTime: item.currentTime(), itemTimeForDisplay: nil); return frame != nil }
        let f = try #require(frame)
        let transfer = CVBufferCopyAttachment(f, kCVImageBufferTransferFunctionKey, nil) as? String
        print("ВЕРСИЯ: HDR", CVPixelBufferGetWidth(f), CVPixelBufferGetHeight(f), transfer ?? "без метки")
        #expect(transfer == kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ as String)
        player.replaceCurrentItem(with: nil)
        try await api.call("POST", "/api/playback/\(s.id)/stop", JSONBody(["positionMs": .int(0)]))
    }
}
