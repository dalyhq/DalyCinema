import CoreGraphics
import Foundation
import Testing

/// Те же проверки, что у сайта: apps/web/tests/stickers.test.ts.
@Suite struct StickerTests {
    @Test func pictureWithoutBars() {
        #expect(Picture.box(in: .init(width: 1600, height: 1000), aspect: 2, filled: false) == CGRect(x: 0, y: 100, width: 1600, height: 800))
        #expect(Picture.box(in: .init(width: 1600, height: 1000), aspect: 2, filled: true) == CGRect(x: -200, y: 0, width: 2000, height: 1000))
        #expect(Picture.box(in: .init(width: 1000, height: 500), aspect: 1, filled: false) == CGRect(x: 250, y: 0, width: 500, height: 500))
        #expect(Picture.box(in: .init(width: 160, height: 90), aspect: .nan, filled: false).width == 160)
    }
    @Test func samePlaceOnAnyScreen() {
        let box = Picture.box(in: .init(width: 1600, height: 1000), aspect: 2, filled: false)
        #expect(Picture.point(.init(x: 800, y: 500), in: box) == CGPoint(x: 0.5, y: 0.5))
        #expect(Picture.point(.init(x: 800, y: 50), in: box) == nil && Picture.point(.zero, in: .zero) == nil)
    }
    @Test func drawingsSitStraight() {
        let s = StickerThrow(id: "ff", by: "a", name: "Лев", sticker: Sticker.drawings[0], x: 0, y: 0, size: 0.2)
        #expect(s.tilt == 0 && s.sticker.drawing == "glasses")
        var e = s
        e.sticker = Sticker.emoji[0]
        #expect(e.tilt == Double(255 % 21 - 10))
        #expect(Sticker(id: "1", name: "Мем", imageUrl: "/api/stickers/1/image").drawing == nil)
    }
    @Test func notTooOften() {
        var t = Throttle()
        var said: [Bool] = []
        for i in 0..<7 { said.append(t.allows(Double(i) * 100)) }
        let later = t.allows(6500)
        #expect(said == [true, true, true, true, true, true, false] && later)
    }
    @Test func messages() throws {
        let said = RoomSay.sticker("glasses", .init(x: 0.5, y: 0.25, size: 0.24)).text
        #expect(said.contains(#""sticker":"glasses""#) && said.contains(#""type":"sticker""#) && said.contains(#""y":0.25"#))
        let d = #"{"type":"sticker","id":"01","by":"a","name":"Лев","sticker":{"id":"💀","name":"💀","imageUrl":null,"soundUrl":null,"width":1,"height":1,"mine":false,"by":null},"x":0.5,"y":0.5,"size":0.2}"#
        guard case .sticker(let s) = try APIClient.decoder.decode(RoomHear.self, from: Data(d.utf8)) else { Issue.record("не стикер"); return }
        #expect(s.sticker.id == "💀" && s.size == 0.2 && s.angle == nil)
        #expect(!said.contains("angle") && RoomSay.sticker("crown", .init(x: 0, y: 0, size: 0.2, angle: -90)).text.contains(#""angle":-90"#))
        var t = s
        t.angle = 180
        #expect(t.tilt == 180)
    }
    @Test func clips() throws {
        let page = #"{"result":true,"data":{"data":[{"slug":"boat","title":"Лодка","file":{"mp4":"https://static.klipy.com/a.mp4","webp":"https://static.klipy.com/a.webp"},"file_meta":{"mp4":{"width":1280,"height":592}}},{"slug":"mute","file":{"gif":"https://static.klipy.com/b.gif"}}],"has_next":false}}"#
        let g = try JSONDecoder().decode(KlipyPage.self, from: Data(page.utf8)).gifs(.clips, q: "лодка")
        #expect(g.count == 1 && g[0].clipUrl == "https://static.klipy.com/a.mp4" && g[0].id == "https://static.klipy.com/a.webp" && g[0].width == 1280)
        #expect(RoomSay.gif(g[0], .init(x: 0.5, y: 0.5, size: 0.3)).text.contains("a.mp4"))
    }
}

@Suite struct HealthTests {
    private func take(_ h: inout Health, _ now: Double, _ c: Health.Counted = .init(), drift: Double? = nil) -> [String: JSONBody.Value] {
        guard case .object(let o) = h.take(now, c, aheadMs: 9000, rate: 1, driftMs: drift, hidden: false) else { return [:] }
        return o
    }
    private func int(_ v: JSONBody.Value?) -> Int? { if case .int(let i)? = v { i } else { nil } }

    @Test func countsPlayAndStalls() {
        var h = Health(0)
        // Первая загрузка — не ожидание
        h.state(playing: false, waiting: true, 0)
        h.state(playing: true, waiting: false, 2000)
        h.state(playing: false, waiting: true, 6000)
        h.state(playing: true, waiting: false, 7500)
        let o = take(&h, 10_000, .init(dropped: 7, netBps: 5e6), drift: 12.6)
        #expect(int(o["playedMs"]) == 6500 && int(o["stalls"]) == 1 && int(o["stallMs"]) == 1500 && int(o["ms"]) == 10_000 && int(o["dropped"]) == 7)
        // Дальше — только новое
        let next = take(&h, 20_000, .init(dropped: 9))
        #expect(int(next["playedMs"]) == 10_000 && int(next["stalls"]) == 0 && int(next["dropped"]) == 2 && next["netBps"] == nil && next["driftMs"] == nil)
    }
    @Test func seekIsNotAStall() {
        var h = Health(0)
        h.state(playing: true, waiting: false, 0)
        h.seek(1000)
        h.state(playing: false, waiting: true, 1000)
        h.state(playing: true, waiting: false, 3000)
        let o = take(&h, 4000)
        #expect(int(o["seeks"]) == 1 && int(o["stalls"]) == 0 && int(o["stallMs"]) == 0 && int(o["playedMs"]) == 2000)
    }

    @Test func klipyPage() throws {
        let file = { (n: Int) in #"{"url":"https://static.klipy.com/\#(n).webp","width":200,"height":100,"size":\#(n)}"# }
        let d = #"{"result":true,"data":{"data":[{"id":7,"slug":"cat-7","title":"Кот","file":{"hd":{"webp":\#(file(9_000_000))},"md":{"webp":\#(file(500))},"xs":{"webp":\#(file(10))}}},{"id":8,"slug":"empty","file":{}}],"has_next":true}}"#
        let p = try JSONDecoder().decode(KlipyPage.self, from: Data(d.utf8))
        let g = p.gifs(.gifs, q: "кот")
        #expect(g.count == 1 && g[0].imageUrl == "https://static.klipy.com/500.webp" && g[0].gif?.thumb == "https://static.klipy.com/10.webp" && g[0].aspect == 2 && g[0].foreign)
        #expect(p.data?.hasNext == true && !Sticker.drawings[0].foreign)
        let said = RoomSay.gif(g[0], .init(x: 0.5, y: 0.5, size: 0.3)).text
        #expect(said.contains(#""type":"gif""#) && said.contains(#""name":"Кот""#) && !said.contains("slug"))
        let u = KlipyPage.url(GifAccess(api: "https://api.klipy.com/api/v1/k", who: "me", filter: "high"), .stickers, q: "", page: 2, country: "ru")?.absoluteString
        #expect(u == "https://api.klipy.com/api/v1/k/stickers/trending?page=2&per_page=24&customer_id=me&content_filter=high&locale=ru&format_filter=webp,gif")
    }
}
