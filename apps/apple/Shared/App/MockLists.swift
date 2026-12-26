#if DEBUG
import Foundation

/// Импорт и экспорт встроенного сервера: каждый вопрос двигает ход дальше.
/// `-lists reading|ready|done|failed` — с чего начать.
struct MockLists {
    private static var counts: [String: Any] { ["json": 231, "mal": 96, "letterboxd": 118, "imdb": 0] }
    private static var ready: [String: Any] { [
        "state": "ready", "done": 214, "total": 214, "known": 13, "statuses": ["watching": 6, "planned": 81, "completed": 112, "paused": 9, "dropped": 4, "none": 2],
        "missing": ["Клип к забытой песне", "Очень длинное название спецвыпуска, которого нет ни в одной базе, но человек его посмотрел и поставил оценку"],
    ] }
    private static var done: [String: Any] { ready.merging(["state": "done", "result": ["moved": 201, "kept": 13, "added": 160, "lost": 4]]) { $1 } }
    private var job: [String: Any]?

    init() {
        switch UserDefaults.standard.string(forKey: "lists") {
        case "reading": job = Self.blank("anilist", "mira").merging(["done": 50, "total": 214]) { $1 }
        case "ready": job = Self.blank("letterboxd", "letterboxd-mira.zip").merging(Self.ready) { $1 }
        case "done": job = Self.blank("letterboxd", "letterboxd-mira.zip").merging(Self.done) { $1 }
        case "failed": job = Self.blank("anilist", "mira").merging(["state": "failed", "error": "такого человека на AniList нет, или его список закрыт"]) { $1 }
        default: break
        }
    }
    private static func blank(_ source: String, _ name: String) -> [String: Any] {
        ["source": source, "name": name, "state": "reading", "done": 0, "total": 0, "known": 0, "missing": [String](), "statuses": [String: Int](), "result": NSNull(), "error": NSNull()]
    }

    /// nil — запрос не о списках.
    mutating func answer(_ method: String, _ p: [String], _ q: [String: String], _ b: [String: Any]) -> Any? {
        guard p.first == "lists" else { return nil }
        switch (method, p.dropFirst().joined(separator: "/")) {
        case ("GET", "export"): return Self.counts
        case ("GET", let s) where s.hasPrefix("export/"): return ["format": "dalycinema", "titles": [Any]()]
        case ("GET", "import"):
            if var j = job, let state = j["state"] as? String, state == "reading" || state == "running", UserDefaults.standard.string(forKey: "lists") != "reading" {
                let n = (j["done"] as? Int ?? 0) + 60
                (j["done"], j["total"]) = (n, 214)
                if n >= 214 { j.merge(state == "reading" ? Self.ready : Self.done) { $1 } }
                job = j
            }
            return job ?? NSNull() as Any
        case ("POST", "import"): job = Self.blank("anilist", b["name"] as? String ?? "")
        case ("POST", "import/file"): job = Self.blank("letterboxd", q["name"] ?? "")
        case ("POST", "import/start"): job?.merge(["state": "running", "done": 0]) { $1 }
        case ("DELETE", "import"): job = nil
        default: return 404
        }
        return [String: Any]()
    }
}
#endif
