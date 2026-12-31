import AVFoundation
import Testing

private let env = ProcessInfo.processInfo.environment

/// Настоящая сеть, у которой можно выдернуть провод.
private final class Wire: Transport, @unchecked Sendable {
    private let net = NetworkTransport()
    private(set) var last: (any Socket)?
    private(set) var opened = 0
    func send(_ request: URLRequest) async throws -> (Data, Int) { try await net.send(request) }
    func socket(_ request: URLRequest) -> any Socket { let s = net.socket(request); last = s; opened += 1; return s }
}

/// Два плеера в одной комнате настоящего сервера: TEST_RUNNER_SERVER, TEST_RUNNER_TOKEN, TEST_RUNNER_ROOM —
/// сериал, у которого есть первые две серии. Место просмотра первой серии возвращается, комната закрывается.
@MainActor
@Suite(.serialized, .enabled(if: env["SERVER"] != nil && env["TOKEN"] != nil && env["ROOM"] != nil))
struct LiveRoomTests {
    private func client(_ t: any Transport) throws -> APIClient { APIClient(base: try #require(URL(string: env["SERVER"]!)), token: env["TOKEN"], transport: t) }
    private func wait(_ what: String, _ seconds: Double = 20, _ ok: () -> Bool) async throws {
        let end = Date.now + seconds
        while !ok() {
            if Date.now > end { Issue.record("не дождались: \(what)"); throw CancellationError() }
            try await Task.sleep(for: .milliseconds(50))
        }
    }
    /// Расхождение двух картинок: места снимаются подряд, между ними микросекунды.
    private func steady(_ a: PlayerModel, _ b: PlayerModel, _ seconds: Double, _ what: String) async throws {
        var out: [Double] = []
        let end = Date.now + seconds
        while Date.now < end { out.append(b.exactMs - a.exactMs); try await Task.sleep(for: .milliseconds(100)) }
        let abs = out.map(Swift.abs).sorted()
        print("РАСХОЖДЕНИЕ \(what): медиана \(Int(abs[abs.count / 2])) мс, 95 % — \(Int(abs[abs.count * 95 / 100])) мс, худшее \(Int(abs.last!)) мс, замеров \(abs.count)")
        #expect(abs.last! < 250, "\(what)")
    }

    @Test func twoPlayers() async throws {
        // Без дорожки звука (`silent`) плеер Mac в тестах не трогается с места: оставляем её, но без звука
        UserDefaults.standard.register(defaults: ["silent": false])
        let (one, two) = (Wire(), Wire())
        let api = try client(one)
        let id = try #require(env["ROOM"])
        let episodes: [Episode] = try await api.get("/api/titles/\(id)/episodes", ["season": "1"])
        let (first, second) = (try #require(episodes.first), try #require(episodes.dropFirst().first))
        let r: Room = try await api.send("POST", "/api/rooms", JSONBody(["titleId": .string(id), "episodeId": .string(first.id)]))
        let a = PlayerModel(api: api, request: PlaybackRequest(titleId: id, episodeId: first.id))
        let b = PlayerModel(api: try client(two), request: PlaybackRequest(titleId: id, episodeId: first.id))
        for m in [a, b] { m.player.isMuted = true }
        do {
            await a.start(room: (r.id, true))
            try await wait("первый пошёл") { a.running && a.together?.room?.state == .playing }
            await b.start(room: (r.id, false))
            try await wait("второй пошёл") { a.running && b.running }
            try await Task.sleep(for: .seconds(4))
            try await steady(a, b, 20, "ровный ход")

            // Стикер у обоих — в одной точке картинки
            a.together?.hand = Sticker.drawings[0]
            a.together?.spot = CGPoint(x: 0.4, y: 0.3)
            a.together?.turn = 180
            a.together?.hurl()
            try await wait("стикер долетел", 5) { a.together?.stuck.count == 1 && b.together?.stuck == a.together?.stuck }
            #expect(b.together?.stuck.first?.x == 0.4 && b.together?.stuck.first?.tilt == 180 && b.pictureAspect == a.pictureAspect)

            b.seek(to: 120_000)
            try await wait("оба на новом месте") { a.running && b.running && a.exactMs > 119_000 && b.exactMs > 119_000 }
            try await Task.sleep(for: .seconds(4))
            try await steady(a, b, 10, "после перемотки")

            a.pause()
            try await wait("оба встали") { a.halted && b.halted }
            try await Task.sleep(for: .seconds(1))
            #expect(abs(a.exactMs - b.exactMs) < 150, "на паузе \(abs(a.exactMs - b.exactMs)) мс")
            print("РАСХОЖДЕНИЕ на паузе: \(Int(abs(a.exactMs - b.exactMs))) мс")

            // Наушники и «картинка в картинке» трогают плеер мимо нас: комната должна это понять
            b.player.play()
            try await wait("пуск мимо приложения", 6) { a.running && b.running }
            try await Task.sleep(for: .seconds(1.5))

            // Связь пропала: видео идёт само, потом догоняет комнату
            let before = two.opened
            two.last?.close()
            try await wait("обрыв замечен", 3) { b.together?.linked == false }
            #expect(!b.halted)
            try await wait("связь вернулась") { two.opened > before && b.together?.linked == true }
            try await Task.sleep(for: .seconds(4))
            try await steady(a, b, 10, "после обрыва")

            await a.play(second)
            try await wait("обе серии сменились") { a.session?.episode?.id == second.id && b.session?.episode?.id == second.id && a.running && b.running }
            try await Task.sleep(for: .seconds(4))
            try await steady(a, b, 8, "новая серия")
        } catch {
            for m in [a, b] { print("ПЛЕЕР", m.phase, m.player.reasonForWaitingToPlay as Any, m.running, m.halted, m.canRun, m.seeking, m.exactMs, m.together?.linked as Any, m.together?.room?.state as Any, m.together?.room?.people.map(\.ready) as Any) }
            Issue.record("\(error)")
        }

        try await api.call("DELETE", "/api/rooms/\(r.id)")
        try await wait("закрытие комнаты дошло", 12) { a.together == nil && b.together == nil }
        await b.close()
        await a.close()
        // Убираем за собой: вторая серия — не начата, первая — там, где была
        try await api.call("PUT", "/api/titles/\(id)/watched", JSONBody(["watched": .bool(second.watched), "episodeId": .string(second.id)]))
        let s: PlaybackSession = try await api.send("POST", "/api/playback", PlaybackRequest(titleId: id, episodeId: first.id, caps: Caps.current()))
        try await api.call("POST", "/api/playback/\(s.id)/stop", JSONBody(["positionMs": .int(first.positionMs ?? 0)]))
    }
}
