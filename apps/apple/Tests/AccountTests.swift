import Foundation
import Testing

/// Настройки общие для всех устройств: очередь своих перемен и чужие вести.
@Suite struct AccountTests {
    private static let text = #"{"audioLangs":["ru"],"audioStudios":[],"subtitleMode":"forced","skip":{"recap":"ask","opening":"ask","ending":"ask","credits":"ask"},"autoplayNext":true,"quality":"original""#
    private func settings(_ more: String = "") throws -> UserSettings { try JSONDecoder().decode(UserSettings.self, from: Data((Self.text + more + "}").utf8)) }
    private func hear(_ s: String) throws -> AccountHear { try APIClient.decoder.decode(AccountHear.self, from: Data(s.utf8)) }

    @Test func messages() throws {
        let s = try settings(#","upscale":{"mode":"fine","clean":true},"together":{"stickers":false},"player":{"rememberSpeed":true,"speed":1.25,"skipBackMs":10000}"#)
        let whole = String(decoding: try JSONEncoder().encode(s), as: UTF8.self)
        #expect(try hear(#"{"type":"settings","settings":\#(whole)}"#) == .settings(s))
        #expect(s.upscale == UpscaleSettings(mode: .fine, clean: true) && s.together?.stickers == false && s.together?.chatOver == nil && s.player?.first == 1.25)
        #expect(try hear(#"{"type":"title","titleId":"t1"}"#) == .title("t1"))
        #expect(try hear(#"{"type":"access","code":"session_closed","message":"вход на этом устройстве закрыт"}"#) == .access(code: "session_closed"))
        #expect(try hear(#"{"type":"weather","degrees":-5}"#) == .unknown)
    }
    @Test func patch() throws {
        let s = try settings(#","subtitleLang":"ru","upscale":{"mode":"fine","clean":true}"#)
        let new = s.changed(by: JSONBody(["skip": .object(["opening": .string("auto")]), "upscale": .object(["mode": .string("max")]), "subtitleLang": .null, "together": .object(["stickers": .bool(false)])]))
        #expect(new.skip == SkipSettings(opening: .auto) && new.upscale == UpscaleSettings(mode: .max, clean: true) && new.subtitleLang == nil && new.together?.stickers == false)
        #expect(new.audioLangs == ["ru"])
    }
    /// Старый сервер о приватной сессии молчит: выключенной она бы только казалась
    @Test func privateSession() throws {
        #expect(try settings().privateSession == nil)
        let off = try settings(#","privateSession":false"#), on = off.changed(by: JSONBody(["privateSession": .bool(true)]))
        #expect(off.privateSession == false && on.privateSession == true)
        var q = SettingsQueue()
        #expect(q.hear(on, over: off)?.privateSession == true)
    }
    private let auto = JSONBody(["skip": .object(["opening": .string("auto")])])
    private let single = JSONBody(["autoplayNext": .bool(false)])

    /// Пока своё в пути, чужое не применяется, а потом о нём спрашивают ещё раз
    @Test func ownIsNewer() throws {
        var q = SettingsQueue(), other = try settings()
        other.quality = .p720
        let (id, shown) = q.put(auto, over: try settings())
        #expect(shown.skip.opening == .auto && q.busy)
        let early = q.hear(other, over: shown)
        #expect(early == nil)
        var answer = try settings()
        answer.skip.opening = .auto
        let done = q.done(id, answer), r = try #require(done)
        #expect(r.shown == answer && r.ask && !q.busy)
        let late = q.hear(other, over: answer)
        #expect(late == other)
    }
    /// Эхо собственной перемены вопросов не вызывает
    @Test func echo() throws {
        var q = SettingsQueue()
        let (id, shown) = q.put(auto, over: try settings())
        _ = q.hear(shown, over: shown)
        #expect(q.done(id, shown)?.ask == false)
    }
    /// Отказ возвращает только своё: следующая перемена остаётся
    @Test func refusal() throws {
        var q = SettingsQueue()
        let (a, one) = q.put(auto, over: try settings()), (b, two) = q.put(single, over: one)
        #expect(two.skip.opening == .auto && !two.autoplayNext)
        let first = q.done(a, nil)?.shown
        #expect(first?.skip.opening == .ask && first?.autoplayNext == false)
        let second = q.done(b, nil)?.shown
        #expect(try second == settings())
    }
    /// Ответ на первую не отменяет вторую
    @Test func inOrder() throws {
        var q = SettingsQueue()
        let (a, one) = q.put(auto, over: try settings())
        _ = q.put(single, over: one)
        #expect(q.done(a, one)?.shown.autoplayNext == false)
    }
    /// Без сети выбор остаётся: у поля последнее значение, чужое ложится под него
    @Test func offline() throws {
        var q = SettingsQueue(), other = try settings()
        other.quality = .p720
        let (a, one) = q.put(auto, over: try settings())
        _ = q.next()
        let mine = q.hold(a)
        #expect(mine && q.held && one.skip.opening == .auto)
        let (b, two) = q.put(single, over: one), (c, three) = q.put(JSONBody(["skip": .object(["opening": .string("never")])]), over: two)
        #expect(three.skip.opening == .never && !three.autoplayNext)
        let heard = q.hear(other, over: three)
        #expect(heard?.quality == .p720 && heard?.skip.opening == .never && heard?.autoplayNext == false)

        // Первое значение пропуска уже не уходит
        let first = q.next()
        #expect(first?.id == b && !q.held)
        other.autoplayNext = false
        #expect(q.done(b, other)?.shown == heard)
        let second = q.next()
        #expect(second?.id == c)
        // Отказ и после связи возвращает то, что на сервере
        #expect(q.done(c, nil)?.shown == other)
        #expect(!q.busy)
    }
    /// Человек вышел: поздний ответ никому не нужен
    @Test func forgotten() throws {
        var q = SettingsQueue()
        let (a, _) = q.put(auto, over: try settings())
        q.forget()
        let (b, _) = q.put(single, over: try settings()), late = q.hold(a), answer = try q.done(a, settings())
        #expect(a != b && !late && answer == nil && q.busy)
    }
    @Test func covers() {
        let both = JSONBody(["skip": .object(["opening": .null, "ending": .string("auto")])])
        #expect(both.covers(auto) && !auto.covers(both) && !both.covers(single) && single.covers(single))
    }
    /// Старый сервер о новой настройке молчит: выбор держится до перезапуска
    @Test func oldServer() throws {
        var q = SettingsQueue()
        let (id, _) = q.put(JSONBody(["upscale": .object(["mode": .string("light"), "clean": .bool(false)])]), over: try settings())
        #expect(try q.done(id, settings())?.shown.upscale?.mode == .light)
    }
    @Test func speed() {
        #expect(SpeedSettings(rememberSpeed: true, speed: 1.5).first == 1.5)
        #expect(SpeedSettings(rememberSpeed: false, speed: 1.5).first == 1)
        #expect(SpeedSettings(rememberSpeed: true, speed: nil).first == 1 && SpeedSettings(rememberSpeed: true, speed: 90).first == 4)
    }
    @Test func ownRuleOfTitle() {
        let was = SkipSettings(), now = SkipSettings(opening: .auto, ending: .never)
        #expect(UserSettings.skip(was, was: was, now: now) == now)
        #expect(UserSettings.skip(SkipSettings(opening: .never), was: was, now: now) == SkipSettings(opening: .never, ending: .never))
    }
    @Test func pauses() {
        #expect((0..<7).map { AccountHear.wait($0) } == [2, 6, 18, 54, 162, 486, 600])
        #expect(AccountHear.wait(0, old: true) == 600)
    }
}
