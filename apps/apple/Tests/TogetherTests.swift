import Foundation
import Testing

private let at = "2026-01-01T00:00:00.000Z"
private let zero = ServerTime(at)!.ms

private func room(_ state: RoomState = .playing, _ ms: Double = 1000, people: [(String, Bool)] = []) -> Room {
    let card = TitleCard(id: "t", kind: .movie, anime: false, title: "Т", genres: [], hasDub: false, hasSubs: false, inList: false, watched: false)
    return Room(id: "r", title: card, host: .init(id: "a", name: "a"), people: people.map { RoomPerson(id: $0.0, name: $0.0, ready: $0.1) }, state: state,
                positionMs: ms, at: ServerTime(ms: zero))
}

/// Плеер в воображении: идёт со своей скоростью, перемотка занимает `lag` мс.
private func play(_ drift: Double, lag: Double = 0, speed: Double = 1, ms: Int = 30_000) -> (log: [(t: Int, d: Double, rate: Double)], seeks: Int) {
    var k = Keeper(), d = drift, hold = 0.0, seeks = 0
    var log: [(t: Int, d: Double, rate: Double)] = []
    for t in stride(from: 0, to: ms, by: 250) {
        if hold > 0 { let h = min(hold, 250); hold -= h; d -= h; continue }
        let s = k.next(d, Double(t))
        if let seek = s.seek { seeks += 1; d = seek; hold = lag }
        log.append((t, d, s.rate))
        d += 250 * (s.rate * speed - 1)
    }
    return (log, seeks)
}

/// Те же проверки, что у сайта: apps/web/tests/together.test.ts.
@Suite struct TogetherTests {
    @Test func clockTrustsFastestAnswer() {
        var c = ServerClock()
        #expect(!c.known && c.now(5) == 5)
        c.pong(sent: 1000, now: 6200, got: 1400)
        c.pong(sent: 2000, now: 7010, got: 2020)
        #expect(c.known && c.now(3000) == 8000)
        // Мусор не в счёт
        c.pong(sent: 10, now: 0, got: 0)
        c.pong(sent: 0, now: .nan, got: 1)
        #expect(c.now(3000) == 8000)
    }
    @Test func clockForgetsOldAnswers() {
        var c = ServerClock()
        c.pong(sent: 0, now: 100, got: 0)
        for i in 1...8 { c.pong(sent: Double(i * 1000), now: Double(i * 1000) + 510, got: Double(i * 1000) + 20) }
        #expect(c.now(0) == 500)
    }
    @Test func serverTimeKeepsMilliseconds() throws {
        #expect(ServerTime("2026-01-01T00:00:05.010Z")!.ms - zero == 5010)
        #expect(ServerTime("2026-01-01T00:00:05Z")!.ms - zero == 5000 && ServerTime("не время") == nil)
        #expect(ServerTime("2026-01-01T03:00:00.123456+03:00")!.ms - zero == 123)
    }

    @Test func roomPosition() {
        #expect(room().position(at: zero + 2500) == 3500)
        #expect(room(.paused).position(at: zero + 2500) == 1000)
        #expect(room().position(at: zero - 400) == 1000)
        #expect(room().position(at: zero + 9e6, durationMs: 5000) == 5000)
    }

    @Test func nearIsLeftAlone() { var k = Keeper(); let s = k.next(40, 0); #expect(s == .init(rate: 1)) }
    @Test(arguments: [-250.0, -120, -61, 61, 120, 250]) func rateIsGentle(_ d: Double) {
        var k = Keeper()
        let s = k.next(d, 0)
        #expect(s.seek == nil && s.rate >= 0.97 && s.rate <= 1.03 && (1 - s.rate) * d > 0)
    }
    @Test(arguments: [-240.0, 240]) func smallDriftNeedsNoSeek(_ d: Double) {
        let r = play(d)
        #expect(r.seeks == 0 && abs(r.log.last!.d) < 60)
    }
    @Test func bigDriftIsOneSeek() {
        let r = play(4000)
        #expect(r.seeks == 1 && abs(r.log.last!.d) < 60)
    }
    @Test func slowSeekIsLearned() {
        let r = play(-9000, lag: 700)
        #expect(r.seeks == 2 && r.log.filter { $0.t > 2500 }.allSatisfy { abs($0.d) < 300 })
    }
    @Test func fastPlayerStaysClose() {
        let r = play(0, speed: 1.01, ms: 120_000)
        #expect(r.seeks == 0 && r.log.allSatisfy { abs($0.d) < Keeper.farMs })
    }
    @Test func waitsAfterForeignSeek() {
        var k = Keeper()
        k.moved(1000)
        let s = k.next(900, 1200)
        #expect(s == .init(rate: 1))
    }

    @Test func reconnectGrowsToCeiling() {
        #expect(Reconnect.delayMs(0, random: 0.5) == 500 && Reconnect.delayMs(3, random: 0.5) == 4000 && Reconnect.delayMs(20, random: 0.5) == 8000)
        #expect(Reconnect.delayMs(20, random: 1) <= 10_000)
    }
    @Test func peopleWeWaitFor() {
        #expect(room(.paused, people: [("a", false), ("b", false), ("c", true)]).waits(besides: "a") == ["b"])
        #expect(room(.playing, people: [("b", false)]).waits(besides: nil).isEmpty)
        #expect(room(people: [("a", true), ("b", true)]).joined(since: room(people: [("a", true)])) == ["b"])
    }

    @Test func jumpsPastUs() {
        var w = JumpWatch()
        func jump(_ ms: Double, _ now: Double, _ playing: Bool = true) -> Bool { w.jumped(ms, now, playing: playing) }
        #expect([jump(1000, 0), jump(1250, 250), jump(11_500, 500), jump(11_750, 750), jump(1750, 1000, false)] == [false, false, true, false, true])
        // Подгрузка и сон — не перемотка
        #expect([jump(1750, 1250), jump(90_000, 60_000)] == [false, false])
        // Вдвое быстрее — ещё не перемотка
        w.reset()
        #expect(!w.jumped(0, 0, playing: true, rate: 2) && !w.jumped(1980, 990, playing: true, rate: 2))
        w.reset()
        #expect(!jump(5, 60_250))
    }

    @Test func messages() throws {
        func json(_ m: RoomSay) throws -> NSDictionary { try JSONSerialization.jsonObject(with: Data(m.text.utf8)) as! NSDictionary }
        #expect(try json(.seek(1500.4)) == ["type": "seek", "positionMs": 1500] && json(.ready(false)) == ["type": "ready", "ready": false])
        #expect(try json(.ping(1_700_000_000_123)) == ["type": "ping", "t": 1_700_000_000_123] && json(.episode("e")) == ["type": "episode", "episodeId": "e"])

        func hear(_ s: String) throws -> RoomHear { try APIClient.decoder.decode(RoomHear.self, from: Data(s.utf8)) }
        #expect(try hear(#"{"type":"pong","t":5,"now":"2026-01-01T00:00:00.250Z"}"#) == .pong(t: 5, now: .init(ms: zero + 250)))
        #expect(try hear(#"{"type":"pong","t":5,"now":7}"#) == .pong(t: 5, now: .init(ms: 7)) && hear(#"{"type":"чат"}"#) == .unknown)
        guard case .room(let r) = try hear(#"""
        {"type":"room","room":{"id":"r","title":{"id":"t","kind":"series","title":"Т"},"episode":null,"host":{"id":"a","name":"Мира"},
         "people":[{"id":"a","name":"Мира","avatarUrl":null,"ready":true}],"state":"playing","positionMs":92000,"at":"2026-01-01T00:00:00.500Z","audio":{"id":"x","lang":"ru","studio":"Тихая студия","dubType":"multi","by":"Мира"},"rate":1.5,"rateBy":"a"}}
        """#) else { Issue.record("не комната"); return }
        #expect(r.position(at: zero + 1500) == 93_500 && r.people.first?.ready == true && r.episode == nil)
        #expect(try json(.rate(1.5)) == ["type": "rate", "rate": 1.5])
        #expect(try json(.audio("x")) == ["type": "audio", "audioTrackId": "x"])
        func track(_ id: String, _ lang: String, _ studio: String?, _ type: DubType) -> AudioTrack { AudioTrack(id: id, lang: lang, langName: lang, studioId: nil, studio: studio, dubType: type, title: nil, codec: "aac", channels: 2, external: false, offsetMs: nil, default: false) }
        let other = [track("1", "ja", nil, .original), track("2", "ru", "Другая", .multi), track("3", "ru", "Тихая студия", .multi)]
        #expect(r.audio?.same(in: other)?.id == "3" && r.audio?.same(in: [other[0]]) == nil && r.audio?.same(in: [other[1]])?.id == "2")
    }

    @Test func invites() {
        let id = "019b0000-0000-7000-8000-000000000001", base = URL(string: "http://cinema.local:8500")!
        var r = room(); r.id = id
        let link = Invite.link(r, base: base).absoluteString
        #expect(link == "http://cinema.local:8500/watch/t?room=\(id)" && Invite.parse(" \(link)\n", base: base) == .room(id))
        #expect(Invite.parse("http://cinema.local:8500/watch/t?e=1&room=\(id)", base: base) == .room(id))
        #expect(Invite.parse("https://other.example/watch/t?room=\(id)", base: base) == .otherServer)
        #expect(Invite.parse("dalycinema://watch/t?room=\(id)", base: base) == .room(id))
        #expect(Invite.parse("http://cinema.local:8500/watch/t", base: base) == nil && Invite.parse("тихий маяк", base: base) == nil)
        #expect(Invite.parse("http://cinema.local:8500/watch/t?room=../../me", base: base) == nil)
    }
}

@Suite struct CatchUpTests {
    private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T { try APIClient.decoder.decode(T.self, from: Data(json.utf8)) }

    @Test func requestAndFollowInTitle() throws {
        let t = try decode(TitleDetail.self, #"""
        {"id":"1","kind":"series","title":"Т","available":false,
         "request":{"id":"q","title":{"id":"1","kind":"series","title":"Т"},"user":{"id":"u","name":"Тимур"},"seasons":[1,2,4],"note":"С дубляжом","state":"pending","reason":null,"createdAt":"2026-12-22T10:00:00.5Z"},
         "follow":{"mode":"season","season":2,"seasons":[2,3],"action":"watch","profileId":null,"checkedAt":null,"nextAt":"2026-12-22T10:00:00Z","lastResult":null,"missing":3}}
        """#)
        #expect(t.request?.state == .pending && t.request?.user.name == "Тимур" && Format.seasons(t.request!.seasons) == "Сезоны: 1–2, 4")
        #expect(t.follow?.action == .watch && Format.follow(t.follow!, .series) == "Сезоны: 2–3 · Не\u{A0}хватает 3\u{A0}серий · скоро поищем")
        // Незнакомые отметки страницу не роняют
        let odd = try decode(TitleDetail.self, #"{"id":"1","kind":"movie","title":"Т","request":{"сломано":1},"follow":null}"#)
        #expect(odd.request == nil && odd.follow == nil)
    }
    @Test func collectionsAndNotices() throws {
        let c = try decode(CollectionDetail.self, #"{"id":"c","title":"На вечер","shared":true,"mine":false,"count":2,"posters":["/a"],"items":[{"id":"1","kind":"movie","title":"А"}]}"#)
        #expect(c.card.shared && !c.card.mine && c.card.has == nil && c.items.map(\.id) == ["1"])
        let n = try decode(NoticeList.self, #"{"unread":1,"items":[{"id":"1","kind":"новое","title":"А","text":"Б","href":"/title/1","image":null,"at":"2026-12-22T10:00:00Z","read":false}]}"#)
        #expect(n.unread == 1 && n.items[0].kind == .unknown && !n.items[0].read)
    }
    @Test func push() throws {
        let p = try decode(PushState.self, #"{"key":"k","apple":true,"devices":[{"id":"1","name":"iPhone","platform":"ios","current":true,"lastSeenAt":"2026-12-22T10:00:00Z","error":null}]}"#)
        #expect(p.apple && p.devices[0].current && p.devices[0].error == nil)
        // Виды, которых приложение не знает, при переключении остаются
        var n = try decode(NotifySettings.self, #"{"off":["friend","новое"],"quiet":{"from":"23:00","to":"08:00"}}"#)
        n.set(["friend", "advice"], on: true)
        #expect(n.off == ["новое"] && n.wants(["friend", "advice"]))
        n.set(["episode"], on: false)
        #expect(n.off == ["новое", "episode"] && !n.wants(["episode"]))
        #expect(NotifySettings.minutes("23:05") == 1385 && NotifySettings.clock(1385) == "23:05" && NotifySettings.clock(480) == "08:00")
    }
    @Test func subtitleOffset() throws {
        let s = try decode(SubtitleTrack.self, #"{"id":"1","langName":"Русский","format":"srt","uploaded":true,"offsetMs":-150}"#)
        #expect(s.uploaded && s.offsetMs == -150)
        #expect(Format.offset(-150) == "−150\u{A0}мс" && Format.offset(1250) == "+1,25\u{A0}с" && Format.offset(0) == "0")
    }
    @Test func ago() {
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        func f(_ min: Double) -> String { Format.ago(now - min * 60, now: now) }
        #expect(f(0.2) == "только что" && f(5) == "5 минут назад" && f(60) == "1 час назад" && f(1440) == "вчера")
    }

    // MARK: Разговор

    private func line(_ id: String, _ by: String = "a", _ sec: Double = 0) -> RoomLine { RoomLine(id: id, by: by, name: by, text: id, at: Date(timeIntervalSince1970: sec)) }
    @Test func chatDoesNotRepeatAfterReconnect() {
        let was = [line("1"), line("2")]
        #expect(RoomLine.adding([line("1"), line("2"), line("3")], to: was).map(\.id) == ["1", "2", "3"])
        #expect(RoomLine.adding([line("2")], to: was) == was)
        #expect(RoomLine.adding([line("2")], to: [line("3")]).map(\.id) == ["2", "3"])
    }
    @Test func nameIsShownOncePerRun() {
        let l = [line("1"), line("2"), line("3", "b"), line("4", "b", 400)]
        #expect(l.indices.map { RoomLine.starts(l, $0) } == [true, false, true, true])
    }
    @Test func chatMessages() throws {
        #expect(RoomSay.chat("да").text.contains(#""text":"да""#) && RoomSay.react("🔥").text.contains(#""type":"react""#))
        let d = #"{"type":"chat","messages":[{"id":"1","by":"a","name":"Лея","avatarUrl":null,"text":"Привет","at":"2026-01-01T00:00:00.123Z"}]}"#
        guard case .chat(let m) = try APIClient.decoder.decode(RoomHear.self, from: Data(d.utf8)) else { Issue.record("не чат"); return }
        #expect(m.first?.text == "Привет")
        #expect(try APIClient.decoder.decode(RoomHear.self, from: Data(#"{"type":"hush","text":"а"}"#.utf8)) == .hush("а"))
    }
    @Test func friendsLine() {
        let f = { (n: String, s: TitleFriend.State) in TitleFriend(id: n, name: n, state: s, liked: 0) }
        #expect(TitleFriend.line([f("Лев", .planned)]).hasPrefix("В"))
        #expect(TitleFriend.line([f("Лев", .watched), f("Вера", .planned)]) == "Лев: просмотрено")
        #expect(TitleFriend.line([f("Лев", .watched), f("Вера", .watched), f("Ян", .watched)]).hasSuffix("ещё 1"))
    }
    @Test func scores() throws {
        #expect([nil, 1, 4, 5, 7, 8, 10].map(Score.liked) == [0, -1, -1, 0, 0, 1, 1])
        #expect(Score.word(1) == "ужасно" && Score.word(10) == "шедевр")
        #expect(Score.text(ScoreFrom(source: "a", name: "A", value: 84, max: 100)) == "84\u{A0}%" && Score.text(ScoreFrom(source: "a", name: "A", value: 8.3, max: 10)) == "8,3")
        let f = { (n: String, s: Int?) in TitleFriend(id: n, name: n, state: .watched, liked: 0, score: s) }
        #expect(Score.friends([f("Лев", nil)]) == nil)
        #expect(Score.friends([f("Лев", nil), f("Ада", 6)])?.name == "Ада")
        #expect(Score.friends([f("Лев", 9), f("Ада", 6)])?.value == 7.5)
        // Прежний сервер: ни оценок служб, ни оценок друзей
        let old = try APIClient.decoder.decode(TitleDetail.self, from: Data(#"{"id":"1","kind":"movie","title":"Т"}"#.utf8))
        #expect(old.rest.ratings.isEmpty && old.card.myScore == nil)
        #expect(try APIClient.decoder.decode(TitleFriend.self, from: Data(#"{"id":"1","name":"Л","state":"watched","liked":1}"#.utf8)).score == nil)
    }
}
