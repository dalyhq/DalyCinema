import Foundation
import Testing

/// Два устройства одного человека на сервере в памяти: что выбрано на одном, сразу действует на другом.
@MainActor
@Suite(.serialized)
struct ChangesTests {
    private func pair(_ server: FakeServer) async -> (AppModel, AppModel) {
        var all: [AppModel] = []
        for i in 1...2 {
            let a = AppModel()
            await a.launch(with: APIClient(base: URL(string: "http://127.0.0.1:9")!, token: "\(i)", transport: Wire(server: server, who: i)))
            all.append(a)
        }
        return (all[0], all[1])
    }
    private func soon(_ what: String, _ ok: () -> Bool) async throws {
        for _ in 0..<60 { if ok() { return }; try await Task.sleep(for: .milliseconds(50)) }
        Issue.record("не дождались: \(what)")
    }

    @Test func oneChoiceEverywhere() async throws {
        let server = FakeServer(), (phone, tv) = await pair(server)
        let links = [phone, tv].map { a in Task { await a.listen() } }
        defer { for l in links { l.cancel() } }
        for _ in 0..<60 where await server.linked < 2 { try await Task.sleep(for: .milliseconds(50)) }
        #expect(await server.linked == 2)

        await phone.updateSettings(JSONBody(["upscale": .object(["mode": .string("fine")])]))
        try await soon("телевизор узнал об улучшении") { tv.settings?.upscale?.mode == .fine }

        // Своё в пути: видно сразу, чужое его не перебивает, а в конце сходится всё
        await server.slow(0.6)
        let own = Task { await tv.updateSettings(JSONBody(["skip": .object(["opening": .string("auto")])])) }
        try await soon("свой выбор виден до ответа") { tv.settings?.skip.opening == .auto }
        tv.hear(try #require(phone.settings))
        #expect(tv.settings?.skip.opening == .auto)
        await own.value
        await server.slow(0)
        try await soon("телефон узнал о пропуске") { phone.settings?.skip.opening == .auto && phone.settings == tv.settings }

        // Отказ — прежнее
        await server.refuse(true)
        await phone.updateSettings(JSONBody(["autoplayNext": .bool(false)]))
        #expect(phone.settings?.autoplayNext == true && phone.toast != nil)
        await server.refuse(false)

        let before = tv.version(of: "t1"), other = tv.version(of: "t2")
        await server.tell(["type": "title", "titleId": "t1"])
        await server.tell(["type": "новое"])
        try await soon("страница тайтла перечитается") { tv.version(of: "t1") > before }
        #expect(tv.version(of: "t2") == other)

        // Вернулись на экран: пока спали, связи не было
        links[1].cancel()
        for _ in 0..<60 where await server.linked > 1 { try await Task.sleep(for: .milliseconds(50)) }
        await phone.updateSettings(JSONBody(["quality": .string("720")]))
        #expect(tv.settings?.quality == .original)
        let again = Task { await tv.listen() }
        try await soon("перечитали после сна") { tv.settings?.quality == .p720 }
        again.cancel()

        await server.tell(["type": "access", "code": "session_closed", "message": "вход на этом устройстве закрыт"])
        try await soon("вход закрыт") { phone.me == nil }
    }

    /// Выбранное без сети не теряется: уходит, когда связь вернулась, и раньше, чем перечитаем настройки
    @Test func offlineChoiceIsSentLater() async throws {
        let server = FakeServer(), (phone, tv) = await pair(server)
        defer { phone.downloads.wipe() }
        let link = Task { await phone.listen() }
        for _ in 0..<60 where await server.linked < 1 { try await Task.sleep(for: .milliseconds(50)) }

        await server.cut(true)
        await phone.updateSettings(JSONBody(["upscale": .object(["mode": .string("light")])]))
        await phone.updateSettings(JSONBody(["upscale": .object(["mode": .string("fine")])]))
        #expect(phone.settings?.upscale?.mode == .fine && phone.toast == nil)
        await server.cut(false)
        // Пока телефон был без сети, на телевизоре выбрали другое
        await tv.updateSettings(JSONBody(["quality": .string("720"), "upscale": .object(["mode": .string("max")])]))
        let from = await server.asked.count
        for _ in 0..<80 where await server.linked < 1 { try await Task.sleep(for: .milliseconds(50)) }
        #expect(await server.asked.dropFirst(from) == ["PATCH", "GET"])
        #expect(phone.settings?.upscale?.mode == .fine && phone.settings?.quality == .p720)

        // Связь открыта, а просьба не дошла; вернулись из фона
        await server.cut(true)
        await phone.updateSettings(JSONBody(["autoplayNext": .bool(false)]))
        link.cancel()
        await server.cut(false)
        let again = Task { await phone.listen() }
        for _ in 0..<60 where await server.linked < 1 { try await Task.sleep(for: .milliseconds(50)) }
        await tv.reread()
        #expect(tv.settings?.autoplayNext == false && tv.settings == phone.settings)
        again.cancel()

        // Отказ после связи возвращает прежнее
        await server.cut(true)
        await phone.updateSettings(JSONBody(["autoplayNext": .bool(true)]))
        await server.cut(false)
        await server.refuse(true)
        await phone.sendWishes()
        #expect(phone.settings?.autoplayNext == false && phone.toast != nil)
    }
    /// Приложение открыли без сети: выбор ждёт входа, и ответ сервера его не затирает
    @Test func choiceBeforeSignIn() async throws {
        let server = FakeServer(), (_, tv) = await pair(server)
        await server.cut(true)
        let phone = AppModel()
        await phone.launch(with: APIClient(base: URL(string: "http://127.0.0.1:9")!, token: "1", transport: Wire(server: server, who: 1)))
        defer { phone.downloads.wipe() }
        #expect(phone.me == nil && phone.settings != nil)
        await phone.updateSettings(JSONBody(["skip": .object(["opening": .string("auto")])]))
        #expect(phone.settings?.skip.opening == .auto)
        await server.cut(false)
        await phone.loadMe()
        #expect(phone.me?.settings.skip.opening == .auto)
        await tv.reread()
        #expect(tv.settings?.skip.opening == .auto)
    }

    /// Старый сервер о переменах не говорит: стучимся один раз, а не по кругу
    @Test func oldServerIsLeftAlone() async throws {
        let server = FakeServer(old: true), (phone, _) = await pair(server)
        let link = Task { await phone.listen() }
        try await Task.sleep(for: .seconds(3))
        #expect(await server.knocks == 1)
        link.cancel()
    }
}

/// Сервер: настройки сливает по полям и рассказывает о них всем связанным.
private actor FakeServer {
    private var settings: [String: Any] = ["audioLangs": ["ru"], "audioStudios": [String](), "subtitleMode": "forced", "skip": ["recap": "ask", "opening": "ask", "ending": "ask", "credits": "ask"],
                                           "autoplayNext": true, "quality": "original", "upscale": ["mode": "off", "clean": false] as [String: Any]]
    private var lines: [Int: AsyncStream<String>.Continuation] = [:]
    private var pause = 0.0, refusing = false
    private(set) var knocks = 0
    /// Сеть пропала: ни ответов, ни связи
    private(set) var gone = false
    private(set) var asked: [String] = []
    func cut(_ on: Bool) { gone = on; if on { for l in lines.values { l.finish() }; lines = [:] } }
    let old: Bool
    init(old: Bool = false) { self.old = old }
    var linked: Int { lines.count }
    func slow(_ s: Double) { pause = s }
    func refuse(_ on: Bool) { refusing = on }
    func link(_ who: Int, _ line: AsyncStream<String>.Continuation) { knocks += 1; if old || gone { line.finish() } else { lines[who] = line } }
    func unlink(_ who: Int) { lines.removeValue(forKey: who)?.finish() }
    func tell(_ m: sending [String: Any]) { shout(m) }
    private func shout(_ m: [String: Any]) { let t = String(decoding: try! JSONSerialization.data(withJSONObject: m), as: UTF8.self); for l in lines.values { l.yield(t) } }
    func answer(_ r: URLRequest) async -> (Data, Int) {
        asked.append(r.httpMethod ?? "")
        let json = { (o: Any) in try! JSONSerialization.data(withJSONObject: o) }
        switch (r.httpMethod, r.url?.path()) {
        case ("GET", "/api/me"): return (json(["id": "u", "name": "Мира", "roles": ["viewer"], "settings": settings] as [String: Any]), 200)
        case ("PATCH", _):
            try? await Task.sleep(for: .seconds(pause))
            if refusing { return (json(["error": ["code": "bad", "message": "не вышло"]]), 400) }
            let b = r.httpBody.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] } ?? [:]
            settings.merge(b) { a, b in if let x = a as? [String: Any], let y = b as? [String: Any] { x.merging(y) { $1 } } else { b } }
            shout(["type": "settings", "settings": settings])
            return (json(settings), 200)
        default: return (Data("{}".utf8), 404)
        }
    }
}
private struct Wire: Transport {
    let server: FakeServer
    let who: Int
    func send(_ r: URLRequest) async throws -> (Data, Int) {
        if await server.gone { throw APIError.offline("Нет сети") }
        return await server.answer(r)
    }
    func socket(_: URLRequest) -> any Socket { Line(server, who) }
}
private final class Line: Socket, @unchecked Sendable {
    private let server: FakeServer, who: Int
    private let out: AsyncStream<String>.Continuation
    private var inbox: AsyncStream<String>.Iterator
    var status: Int? { server.old ? 404 : 101 }
    init(_ server: FakeServer, _ who: Int) {
        let (stream, out) = AsyncStream.makeStream(of: String.self)
        (self.server, self.who, self.out, inbox) = (server, who, out, stream.makeAsyncIterator())
        Task { await server.link(who, out) }
    }
    func send(_: String) async throws {}
    func receive() async throws -> String {
        guard let m = await inbox.next() else { throw URLError(.networkConnectionLost) }
        return m
    }
    func close() { out.finish(); Task { [server, who] in await server.unlink(who) } }
}
