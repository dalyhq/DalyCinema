#if DEBUG
import Foundation

/// Заявки, подборки, уведомления и слежение встроенного сервера.
struct MockSocial {
    private static let tim = ["id": "t", "name": "Тимур"], leya = ["id": "l", "name": "Лея"], me = ["id": "u", "name": "Мира"]
    let downloader: Bool
    private var requests: [[String: Any]]
    private var follows: [String: [String: Any]]
    private var collections: [[String: Any]]
    private var notices: [[String: Any]]
    private var serial = 0

    init(downloader: Bool) {
        self.downloader = downloader
        func ask(_ id: String, _ title: String, _ user: [String: Any], _ seasons: [Int], _ state: String, _ at: String, note: String? = nil, reason: String? = nil) -> [String: Any] {
            var r: [String: Any] = ["id": id, "titleId": title, "user": user, "seasons": seasons, "state": state, "createdAt": at]
            r["note"] = note; r["reason"] = reason
            return r
        }
        requests = downloader ? [
            ask("q1", "lamplighter", Self.tim, [1, 2], "pending", "2026-12-22T07:30:00Z", note: "Лучше с дубляжом"), ask("q2", "winter-garden", Self.leya, [], "pending", "2026-12-21T18:00:00Z"),
            ask("q3", "savanna", Self.leya, [], "available", "2026-12-10T18:00:00Z"),
        ] : [ask("q4", "winter-garden", Self.me, [], "pending", "2026-12-21T18:00:00Z"), ask("q5", "salt-road", Self.me, [1], "declined", "2026-12-18T18:00:00Z", reason: "Нигде нет перевода")]
        follows = downloader ? ["northern-light": ["mode": "all", "seasons": [Int](), "action": "download", "profileId": "p", "checkedAt": "2026-12-22T06:00:00Z", "nextAt": "2026-12-22T18:00:00Z", "missing": 3]] : [:]
        collections = [
            ["id": "evening", "title": "На вечер", "shared": false, "mine": true, "titles": ["saito", "last-car", "fog-river", "bench-bay", "ring-of-light"]],
            ["id": "family", "title": "Всей семьёй", "shared": true, "mine": false, "titles": ["savanna", "kodama-forest"]],
        ]
        func news(_ id: String, _ kind: String, _ title: String, _ text: String, _ href: String, _ at: String, _ read: Bool, _ img: Int? = nil) -> [String: Any] {
            var n: [String: Any] = ["id": id, "kind": kind, "title": title, "text": text, "href": href, "at": at, "read": read]
            n["image"] = img.map { MockTransport.img($0, 600, 900) }
            return n
        }
        notices = (downloader ? [news("n0", "request", "Тимур просит «Фонарщик с Верхней улицы»", "Сезоны: 1–2 · «Лучше с дубляжом»", "/requests", "2026-12-22T07:30:00Z", false),
                                 news("n4", "problem", "Источник «Полка» не отвечает", "Последние три поиска прошли без него", "/admin/sources", "2026-12-21T09:00:00Z", true)] : [])
            + [news("n1", "episode", "Северный свет", "Вышла 8 серия 2 сезона", "/title/northern-light", "2026-12-22T06:10:00Z", false, 1022),
               news("n2", "declined", "Соляная дорога", "Заявку отклонили: нигде нет перевода", "/title/salt-road", "2026-12-19T12:00:00Z", downloader, 1018),
               news("n3", "available", "Дикая планета: Саванна", "Уже на сервере, можно смотреть", "/title/savanna", "2026-12-12T12:00:00Z", true, 1024)]
    }

    private var asked: [[String: Any]] = [["id": "y", "name": "Ян", "since": "2026-12-22T07:30:00Z"]]
    private var pals: [[String: Any]] = [
        ["id": "l", "name": "Лея", "since": "2026-11-01T07:30:00Z", "here": true, "online": true], ["id": "o", "name": "Оскар", "since": "2026-11-01T07:30:00Z", "here": true, "online": false, "lastSeenAt": "2026-12-22T05:00:00Z"],
    ]
    private var people: [[String: Any]] = [["id": "s", "name": "Савва", "relation": "none"], ["id": "l", "name": "Лея", "relation": "friend"]]
    private func friends(_ card: Card) -> [String: Any] {
        let tim: [String: Any] = ["id": "t", "name": "Тимур", "since": "2026-11-01T07:30:00Z", "here": true, "online": true, "watching": ["title": card("saito"), "episode": "S2E3", "roomId": MockTransport.roomId]]
        return ["shared": "on", "provider": "daly.rest", "link": "https://example.org/friends/demo", "friends": pals + [tim], "away": [["id": "x", "name": "Тая", "since": "2026-11-01T07:30:00Z"]], "incoming": asked, "outgoing": [[String: Any]]()]
    }

    typealias Card = (String) -> [String: Any]
    /// nil — путь не наш; `.some(nil)` — сделано, ответа нет
    mutating func answer(_ method: String, _ p: [String], _ q: [String: String], _ b: [String: Any], card: Card) -> Any?? {
        let id = p.count > 1 ? p[1] : "", sub = p.count > 2 ? p[2] : ""
        switch (method, p.first ?? "", p.count) {
        case ("GET", "friends", 1): return friends(card)
        case ("GET", "friends", _) where id == "search": return people.filter { ($0["name"] as! String).lowercased().contains((q["q"] ?? "").lowercased()) }
        case ("GET", "friends", _):
            guard let f = (friends(card)["friends"] as! [[String: Any]]).first(where: { $0["id"] as? String == id }) else { return 404 }
            let open = id != "o"
            return ["friend": f, "open": open, "recent": open ? ["saito", "fog-river", "last-car", "bench-bay"].map(card) : [], "loved": open ? ["kodama-forest", "savanna"].map(card) : []] as [String: Any]
        case ("PUT", "friends", _):
            let known = asked.contains { $0["id"] as? String == id }
            if known { pals += asked.filter { $0["id"] as? String == id }.map { $0.merging(["here": true, "online": false]) { $1 } }; asked = [] }
            if let i = people.firstIndex(where: { $0["id"] as? String == id }) { people[i]["relation"] = known ? "friend" : "outgoing" }
            return ["relation": known ? "friend" : "outgoing"]
        case ("DELETE", "friends", _): pals.removeAll { $0["id"] as? String == id }; asked.removeAll { $0["id"] as? String == id }; return .some(nil)
        case ("POST", "friends", _), ("POST", "rooms", 3): return .some(nil)
        case ("GET", "titles", 3) where sub == "friends":
            let seen: [[String: Any]] = [["id": "t", "name": "Тимур", "state": "watching", "last": ["season": 1, "number": 5], "liked": 1, "score": 9], ["id": "l", "name": "Лея", "state": "watched", "liked": 0, "score": 7]]
            return id == "saito" ? seen : []
        case ("GET", "notifications", 1): return ["unread": notices.filter { $0["read"] as? Bool == false }.count, "items": notices]
        case ("POST", "notifications", _):
            let ids = b["ids"] as? [String]
            for i in notices.indices where ids?.contains(notices[i]["id"] as! String) ?? true { notices[i]["read"] = true }
            return .some(nil)
        case ("GET", "requests", 1):
            return requests.filter { r in q["state"].map { $0 == r["state"] as? String } ?? true }.sorted { ($0["state"] as? String == "pending" ? 0 : 1) < ($1["state"] as? String == "pending" ? 0 : 1) }.map { shown($0, card) }
        case ("POST", "requests", 1):
            serial += 1
            let title = b["titleId"] as? String ?? ""
            requests.removeAll { $0["titleId"] as? String == title }
            var r: [String: Any] = ["id": "new\(serial)", "titleId": title, "user": Self.me, "seasons": b["seasons"] ?? [Int](), "state": "pending", "createdAt": Date.now.ISO8601Format()]
            r["note"] = b["note"]
            requests.append(r)
            return shown(r, card)
        case ("DELETE", "requests", _): requests.removeAll { $0["id"] as? String == id }; return .some(nil)
        case ("POST", "requests", _):
            guard let i = requests.firstIndex(where: { $0["id"] as? String == id }) else { return 404 }
            requests[i]["state"] = sub == "approve" ? "approved" : "declined"
            requests[i]["reason"] = b["reason"]
            return shown(requests[i], card)
        case ("GET", "collections", 1):
            return collections.map { c in var v = head(c, card); if let t = q["title"] { v["has"] = (c["titles"] as! [String]).contains(t) }; return v }
        case ("POST", "collections", 1):
            serial += 1
            let c: [String: Any] = ["id": "c\(serial)", "title": b["title"] ?? "", "shared": b["shared"] ?? false, "mine": true, "titles": [String]()]
            collections.append(c)
            return full(c, card)
        case (_, "collections", _):
            guard let i = collections.firstIndex(where: { $0["id"] as? String == id }) else { return 404 }
            var all = collections[i]["titles"] as! [String]
            switch (method, sub) {
            case ("GET", _): return full(collections[i], card)
            case ("PATCH", _):
                if let t = b["title"] { collections[i]["title"] = t }
                if let s = b["shared"] { collections[i]["shared"] = s }
                if let o = b["order"] { collections[i]["titles"] = o }
                return full(collections[i], card)
            case ("DELETE", ""): collections.remove(at: i)
            case ("DELETE", _): all.removeAll { $0 == p[3] }; collections[i]["titles"] = all
            default: if !all.contains(p[3]) { collections[i]["titles"] = all + [p[3]] }
            }
            return .some(nil)
        case ("PUT", "titles", _) where sub == "follow":
            var f: [String: Any] = b.merging(["seasons": (b["season"] as? Int).map { [$0] } ?? [Int](), "nextAt": "2026-12-23T00:00:00Z", "missing": 6]) { $1 }
            f["checkedAt"] = nil
            follows[id] = f
            return f
        case ("DELETE", "titles", _) where sub == "follow": follows[id] = nil; return .some(nil)
        case ("POST", "titles", _) where sub == "follow":
            follows[id]?["missing"] = 0
            return ["taken": ["Mock.Title.S02"], "message": "Нашли и\u{A0}добавили 3\u{A0}серии"]
        case ("PUT", "versions", _): return .some(nil)
        default: return nil
        }
    }
    /// Отметки на странице тайтла
    func marks(_ id: String, _ card: Card) -> [String: Any] {
        var d: [String: Any] = [:]
        d["request"] = requests.first { $0["titleId"] as? String == id && (!downloader || $0["state"] as? String == "pending") }.map { shown($0, card) }
        if downloader { d["follow"] = follows[id] }
        return d
    }
    private func shown(_ r: [String: Any], _ card: Card) -> [String: Any] { r.merging(["title": card(r["titleId"] as! String)]) { $1 } }
    private func head(_ c: [String: Any], _ card: Card) -> [String: Any] {
        let t = c["titles"] as! [String]
        return c.merging(["count": t.count, "posters": t.prefix(4).compactMap { card($0)["poster"] }]) { $1 }
    }
    private func full(_ c: [String: Any], _ card: Card) -> [String: Any] { head(c, card).merging(["items": (c["titles"] as! [String]).map { card($0) }]) { $1 } }
}

/// Комната встроенного сервера: Тимур уже в ней или приходит следом. Правила сервера: ждём всех, потом играем.
struct MockRoom {
    let id: String
    let titleId: String
    let mine: Bool
    var episode: String?
    var people: [(id: String, name: String, ready: Bool)]
    private var wants: Bool
    private var positionMs: Double
    private var at = Date.now

    init(id: String, titleId: String, episode: String?, mine: Bool) {
        (self.id, self.titleId, self.episode, self.mine) = (id, titleId, episode, mine)
        people = mine ? [] : [("t", "Тимур", true)]
        (wants, positionMs) = (!mine, mine ? 0 : 64_000)
    }
    private var playing: Bool { wants && people.allSatisfy(\.ready) }
    private var now: Double { positionMs + (playing ? Date.now.timeIntervalSince(at) * 1000 : 0) }
    /// Место считается от последней перемены: сперва фиксируем его, потом меняем
    private mutating func change(_ f: (inout MockRoom) -> Void) { positionMs = min(now, 179_500); at = .now; f(&self) }

    mutating func enter(_ id: String, _ name: String, ready: Bool = false) { change { r in if !r.people.contains(where: { $0.id == id }) { r.people.append((id, name, ready)) } } }
    mutating func leave(_ id: String) { change { r in r.people.removeAll { $0.id == id } } }
    mutating func ready(_ id: String, _ on: Bool) { change { r in if let i = r.people.firstIndex(where: { $0.id == id }) { r.people[i].ready = on } } }
    mutating func hear(_ m: [String: Any]) {
        let ms = m["positionMs"] as? Double
        switch m["type"] as? String {
        case "play": change { $0.wants = true; if let ms { $0.positionMs = ms } }
        case "pause": change { $0.wants = false; if let ms { $0.positionMs = ms } }
        case "seek": change { if let ms { $0.positionMs = ms } }
        case "ready": ready("u", m["ready"] as? Bool ?? false)
        case "episode": change { $0.episode = m["episodeId"] as? String; $0.positionMs = 0; $0.wants = true; for i in $0.people.indices { $0.people[i].ready = $0.people[i].id != "u" } }
        default: break
        }
    }
    static func time() -> String { Date.now.ISO8601Format(.iso8601WithTimeZone(includingFractionalSeconds: true)) }
    func json(card: [String: Any], episode: [String: Any]?) -> [String: Any] {
        var r: [String: Any] = ["id": id, "title": card, "host": mine ? ["id": "u", "name": "Мира"] : ["id": "t", "name": "Тимур"],
                                "people": people.map { ["id": $0.id, "name": $0.name, "ready": $0.ready] as [String: Any] }, "state": playing ? "playing" : "paused", "positionMs": now, "at": Self.time()]
        r["episode"] = episode
        return r
    }
}

final class MockSocket: Socket, @unchecked Sendable {
    private let server: MockTransport
    private let out: AsyncStream<String>.Continuation
    private var inbox: AsyncStream<String>.Iterator

    init(_ server: MockTransport) {
        let (stream, out) = AsyncStream.makeStream(of: String.self)
        (self.server, self.out, inbox) = (server, out, stream.makeAsyncIterator())
        Task { await server.enter(out) }
    }
    func send(_ text: String) async throws { await server.hear(text) }
    func receive() async throws -> String {
        guard let m = await inbox.next() else { throw URLError(.networkConnectionLost) }
        return m
    }
    func close() { out.finish(); Task { [server] in await server.exit() } }
}
#endif
