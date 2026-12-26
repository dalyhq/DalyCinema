import Foundation
import Testing

/// Те же случаи, что в apps/web/tests/cookies.test.ts: сайт и приложение обязаны понимать выгрузку одинаково.
struct CookiesTests {
    private let now = APIClient.parseDate("2026-12-23T00:00:00Z")!
    private let later = APIClient.parseDate("2027-06-01T00:00:00Z")!
    private var soon: Int { Int(later.timeIntervalSince1970) }
    private func take(_ text: String, _ hosts: [String] = ["films.example"]) throws -> CookieTaken { try Cookies.take(Cookies.read(text), hosts: hosts, now: now) }
    private func line(_ text: String, _ hosts: [String] = ["films.example"]) -> String {
        do { return try take(text, hosts).line } catch { return "\(error)" }
    }
    private func at(_ domain: String, _ name: String = "sid", _ value: String = "1", _ expires: Int? = nil) -> String { "\(domain)\tTRUE\t/\tTRUE\t\(expires ?? soon)\t\(name)\t\(value)" }

    private var file: String {
        ["# Netscape HTTP Cookie File", "# http://curl.haxx.se/rfc/cookie_spec.html", "",
         ".films.example\tTRUE\t/\tTRUE\t\(soon)\tsid\tabc=1",
         "#HttpOnly_.films.example\tTRUE\t/forum/\tTRUE\t\(soon)\tsession\t0-42-x",
         ".films.example\tTRUE\t/\tFALSE\t0\tlang\tru",
         ".bank.example\tTRUE\t/\tTRUE\t\(soon)\tmoney\tsecret"].joined(separator: "\n")
    }

    @Test func cookiesTxt() throws {
        #expect(try take(file) == CookieTaken(line: "sid=abc=1; session=0-42-x; lang=ru", names: ["sid", "session", "lang"], host: "films.example", until: later, expired: 0))
        #expect(line("\u{FEFF}" + file.replacingOccurrences(of: "\n", with: "\r\n")) == "sid=abc=1; session=0-42-x; lang=ru")
        #expect(line(file.replacingOccurrences(of: "\t", with: "   ")) == "sid=abc=1; session=0-42-x; lang=ru")
    }
    @Test func json() {
        #expect(line(#"[{"domain":".films.example","name":"sid","value":"a","path":"/","expirationDate":\#(soon).5,"httpOnly":true},{"domain":"bank.example","name":"x","value":"y"}]"#) == "sid=a")
        #expect(line(#"[{"Host raw":"https://.films.example/","Name raw":"sid","Path raw":"/","Content raw":"b","Expires raw":"\#(soon)"}]"#) == "sid=b")
        #expect(line(#"{"cookies":[{"name":"sid","value":"c","domain":"www.films.example","path":"/","expires":-1}],"origins":[]}"#) == "sid=c")
        #expect(line(#"{"sid":"d","lang":"ru"}"#) == "lang=ru; sid=d")
    }
    @Test func tables() {
        #expect(line("sid\ta\t.films.example\t/\t2027-06-01T00:00:00.000Z\t4\t✓\nlang\tru\tfilms.example\t/\tSession\t6") == "sid=a; lang=ru")
        #expect(line("Domain,Name,Value,Expires\nfilms.example,sid,\"a,b\",2027-06-01") == "sid=a,b")
        #expect(line("name;value;domain\nsid;\"a\"\"b\";films.example") == "sid=a\"b")
        #expect(line("Name\tValue\tDomain\nsid\ta\tother.example") == "alien")
    }
    @Test func headers() {
        #expect(line("Cookie: sid=a; lang=ru") == "sid=a; lang=ru")
        #expect(line("sid=a=b;lang=ru;") == "sid=a=b; lang=ru")
        #expect(line("Set-Cookie: sid=a; Domain=.films.example; Path=/; HttpOnly\nset-cookie: old=1; Domain=films.example; Expires=Thu, 01 Jan 2026 00:00:00 GMT") == "sid=a")
    }
    @Test func onlyThisSite() {
        for d in ["evilfilms.example", "films.example.evil.example", "example", "a.films.example"] { #expect(line(at(d)) == "alien") }
        #expect(line(at(".films.example"), ["www.films.example"]) == "sid=1")
        #expect(line(at("a.films.example"), ["*.films.example"]) == "sid=1")
        #expect(line(at("localhost"), ["localhost:8080"]) == "sid=1")
        #expect(line([at("films.example", "sid", "a"), at("films.example", "b"), at("mirror.example", "sid", "z")].joined(separator: "\n"), ["mirror.example", "films.example"]) == "sid=a; b=1")
    }
    @Test func terms() throws {
        #expect(line(at("films.example", "sid", "1", 1000)) == "stale")
        let t = try take([at("films.example", "old", "1", 1000), at("films.example")].joined(separator: "\n"))
        #expect(t.names == ["sid"] && t.expired == 1)
        #expect(line([at("www.films.example", "sid", "near"), at(".films.example", "sid", "far")].joined(separator: "\n")) == "sid=near")
    }
    @Test func notCookies() {
        for x in ["", "просто текст", "[]", #"{"a":1}"#, "<html></html>"] { #expect(line(x) == "none") }
        #expect(line(#"[{"name":"a\r\nX: 1","value":"1"},{"name":"b","value":"1\r\nX: 1"}]"#) == "none")
    }
}

struct PluginTests {
    private func read<T: Decodable>(_ s: String) throws -> T { try APIClient.decoder.decode(T.self, from: Data(s.utf8)) }

    /// Блок из будущего и блок с ошибкой пропускаются, остальная страница видна.
    @Test func unknownBlocksAreSkipped() throws {
        let p: PluginPage = try read(#"{"title":"Т","blocks":[{"kind":"heading","text":"А"},{"kind":"hologram","x":1},{"kind":"image"},{"kind":"pager","path":"","page":2,"pages":3,"q":""}],"refreshMs":5000}"#)
        #expect(p.blocks.count == 4 && p.refreshMs == 5000)
        guard case .heading("А") = p.blocks[0], case .unknown = p.blocks[1], case .unknown = p.blocks[2], case .pager(_, 2, 3, _) = p.blocks[3] else { Issue.record("блоки прочитаны не так"); return }
    }
    @Test func formsSendOnlyWhatChanged() throws {
        let f: [PluginSetting] = try read(#"[{"key":"n","label":"","kind":"number","min":1,"max":5},{"key":"pin","label":"","kind":"secret","required":true},{"key":"on","label":"","kind":"switch","default":true},{"key":"x","label":"","kind":"text","when":{"key":"on","is":false}}]"#)
        var form = PluginForm(f, saved: ["n": .number(2)])
        #expect(form.changes.isEmpty && form.shown.map(\.key) == ["n", "pin", "on"])
        #expect(form.issue(f[1]) != nil && form.issue(f[1], kept: ["pin"]) == nil)
        form.values["n"] = .text("2,5"); form.values["on"] = .flag(false)
        #expect(Set(form.changes.keys) == ["n", "on"] && form.shown.count == 4 && form.issue(f[0]) == nil)
        form.values["n"] = .text("7")
        #expect(form.issue(f[0]) == "Не больше 5")
    }
    @Test func moods() throws {
        func p(_ state: String, _ ends: String = "null", shared: Bool = false) throws -> MyPlugin.Mood {
            let m: MyPlugin = try read(#"{"id":"1","name":"","hosts":[],"settings":[],"values":{},"hasSecrets":[],"account":{"state":"\#(state)","endsAt":\#(ends)},"shared":\#(shared),"watching":null,"ownAgent":false,"hasAgent":false}"#)
            return m.mood(APIClient.parseDate("2026-12-23T00:00:00Z")!)
        }
        #expect(try p("none") == .none && p("none", shared: true) == .shared && p("login") == .login)
        #expect(try p("connected") == .connected && p("connected", #""2026-12-25T00:00:00Z""#) == .soon)
    }

    private func mine(_ extra: String, account: String = "none", shared: Bool = false, settings: String = "[]") throws -> MyPlugin {
        try read(#"{"id":"1","name":"","hosts":[],"settings":\#(settings),"values":{},"hasSecrets":[],"account":{"state":"\#(account)"},"shared":\#(shared),"watching":null,"ownAgent":false,"hasAgent":false\#(extra)}"#)
    }
    /// Сервер постарше о своих плагинах не знает: такой плагин общий и включён.
    @Test func ownPlugins() throws {
        let old = try mine("")
        #expect(try old.update == nil && mine(#","own":true,"version":"1.0.0","update":"1.1.0""#).update == "1.1.0")
        #expect(old.own != true && old.enabled != false && old.mood() == .none && !old.asks)
        let field = #"[{"key":"password","label":"Пароль","kind":"secret"}]"#
        #expect(try mine(#","own":true,"enabled":true"#).mood() == .free)
        #expect(try mine(#","own":true,"enabled":true,"needsAccount":true"#, settings: field).mood() == .none)
        #expect(try mine(#","own":true,"enabled":false"#, account: "connected").mood() == .off)
        #expect(try mine(#","own":false,"enabled":true,"needsAccount":true"#, shared: true, settings: field).mood() == .shared)
        #expect(try mine("", account: "connected", settings: field).mood() == .connected && mine("", settings: field).asks)
    }
    @Test func catalog() throws {
        let c: MyCatalog = try read(#"{"allowed":true,"plugins":[{"key":"a","name":"А","description":"","author":"","version":"1.1.0","url":"","sha256":"","catalog":"","installed":"1.0.0","provides":["indexer","hologram"],"common":false},{"key":"b","name":"Б","description":"","version":"1.0.0"}]}"#)
        #expect(c.allowed && c.plugins[0].newer && c.plugins[0].can == "раздачи")
        #expect(!c.plugins[1].newer && c.plugins[1].installed == nil && c.plugins[1].common != true && c.plugins[1].can.isEmpty)
    }
    /// Перед установкой спрашиваем всегда, при обновлении — только о новых правах.
    @Test func offers() throws {
        let new: PluginOffer = try read(#"{"token":"t","name":"А","hosts":["*.a.org","a.org"],"access":["titles"],"newHosts":[]}"#)
        #expect(new.asks && new.rights == "Ходит на\u{00A0}a.org.\nВидит названия из\u{00A0}каталога сервера.\nРаботать будет только у\u{00A0}вас.")
        let same: PluginOffer = try read(#"{"token":"t","name":"А","hosts":["a.org"],"replaces":"1.0.0","newHosts":[]}"#)
        let wide: PluginOffer = try read(#"{"token":"t","name":"А","hosts":["a.org","b.org"],"replaces":"1.0.0","newHosts":["b.org"]}"#)
        #expect(!same.asks && wide.asks && wide.rights == "Теперь будет ходить и\u{00A0}на\u{00A0}b.org.")
    }
    @Test func silentSources() throws {
        let f: [ReleaseList.Failure] = try read(#"[{"indexer":"А","error":""},{"indexer":"Б","error":"","code":"plugin_account"},{"indexer":"В","error":"","code":"agent_offline"}]"#)
        #expect(f.map(\.mine) == [false, true, false])
    }
}
