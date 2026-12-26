#if DEBUG
import Foundation

/// Скачивание в `-mock`: копия «готовится» несколько вопросов, а файл — /offline.mp4 рядом с роликом (scripts/mock-video.sh).
/// `-mock offline` — сервера нет вовсе; `-keepDownloads` — не начинать с чистого листа.
struct MockCopies {
    private var asked: [String: (json: [String: Any], polls: Int)] = [:]
    private var order: [String] = []

    private func copy(_ id: String) -> [String: Any]? {
        guard let c = asked[id] else { return nil }
        var out = c.json
        // Обычная копия готова через пару вопросов
        out["state"] = c.polls >= 2 ? "ready" : c.polls == 0 ? "queued" : "preparing"
        out["progress"] = c.polls >= 2 ? 1 : 0.4 * Double(c.polls)
        return out
    }

    mutating func answer(_ method: String, _ p: [String], _ b: [String: Any], session: ([String: Any]) -> [String: Any]) -> Any? {
        switch (method, p.first ?? "") {
        case ("POST", "options"):
            let s = session(b), v = s["version"] as! [String: Any]
            let sizes = [("original", 1080, 1_460_000_000), ("720", 720, 610_000_000), ("480", 480, 290_000_000)]
            return ["audio": v["audio"]!, "audioTrackId": (s["selection"] as! [String: Any])["audioTrackId"]!, "durationMs": 180_000,
                    "qualities": sizes.map { ["quality": $0.0, "height": $0.1, "sizeBytes": $0.2] as [String: Any] }] as [String: Any]
        case ("POST", "sync"):
            // Сервер согласен со всем, что ему прислали
            return (b["items"] as? [[String: Any]] ?? []).map { i -> [String: Any] in
                var out: [String: Any] = ["titleId": i["titleId"]!, "closed": false]
                out["episodeId"] = i["episodeId"]
                if let p = i["place"] as? [String: Any] { (out["positionMs"], out["watched"], out["agoMs"]) = (p["positionMs"], p["watched"], p["agoMs"]) }
                return out
            }
        case ("POST", ""):
            let id = "copy-\(b["episodeId"] as? String ?? b["titleId"] as? String ?? "")"
            var s = session(b)
            var v = s["version"] as! [String: Any], pick = s["selection"] as! [String: Any]
            let audio = b["audioTrackId"] as? String ?? pick["audioTrackId"] as? String
            v["audio"] = (v["audio"] as! [[String: Any]]).filter { $0["id"] as? String == audio }
            pick["audioTrackId"] = audio
            (s["id"], s["url"], s["mode"], s["version"], s["versions"], s["selection"]) = (id, "/offline.mp4", "direct", v, [v], pick)
            (s["quality"], s["qualities"]) = (b["quality"] ?? "original", [b["quality"] ?? "original"])
            asked[id] = (["id": id, "titleId": b["titleId"]!, "sizeBytes": 4_000_000], 0)
            order.append(id)
            return copy(id)?.merging(["session": s]) { $1 }
        case ("GET", ""):
            for id in order { asked[id]?.polls += 1 }
            return order.compactMap(copy)
        case ("DELETE", let id):
            asked[id] = nil
            order.removeAll { $0 == id }
            return nil
        default: return 404
        }
    }
}
#endif
