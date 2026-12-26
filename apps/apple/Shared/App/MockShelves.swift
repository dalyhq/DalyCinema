#if DEBUG
import Foundation

/// Фильтры и свои полки встроенного сервера.
struct MockShelves {
    typealias JSON = [String: Any]
    private(set) var all: [JSON] = [
        ["id": "o1", "title": "Мистика на вечер", "section": "movies", "source": "server", "query": "genres=%D0%9C%D0%B8%D1%81%D1%82%D0%B8%D0%BA%D0%B0&hdr=true", "home": true],
        ["id": "o2", "title": "Драмы с высокой оценкой", "section": "series", "source": "all", "query": "genres=\(Self.id("Драма"))&minRating=7", "home": false],
    ]
    private static let genres = Set((MockTransport.titles + MockTransport.outside).flatMap(\.genres)).sorted()
    private static func id(_ genre: String) -> String { genres.firstIndex(of: genre).map(String.init) ?? "" }
    /// Страны есть не у всех разделов: у аниме база их не отбирает
    static func fields(_ section: String?) -> JSON {
        ["genres": genres.enumerated().map { ["id": String($0.offset), "name": $0.element] }, "countries": section == "anime" ? [] : ["JP", "KR", "NO", "SU"], "status": section == "anime"]
    }
    static func facets(_ list: [MockTransport.T]) -> JSON {
        let genres = Set(list.flatMap(\.genres)).sorted().map { ["value": $0, "name": $0] }
        return ["genres": genres, "countries": [["value": "JP", "name": "JP"], ["value": "NO", "name": "NO"]], "audioLangs": [["value": "ru", "name": "ru"], ["value": "ja", "name": "ja"]]]
    }
    /// Подходит ли тайтл отбору: общие для обоих каталогов поля
    static func fits(_ t: MockTransport.T, _ q: [String: String], wide: Bool) -> Bool {
        let ids = { (k: String) in (q[k] ?? "").split(separator: ",").map { wide ? genres[Int($0)!] : String($0).removingPercentEncoding! } }
        let want = ids("genres"), not = ids("withoutGenres"), number = { (k: String) in q[k].flatMap { Double($0) } }
        return (want.isEmpty || want.contains { t.genres.contains($0) }) && !not.contains { t.genres.contains($0) }
            && Double(t.year) >= number("yearFrom") ?? 0 && Double(t.year) <= number("yearTo") ?? 9999 && t.rating >= number("minRating") ?? 0
            && Double(t.minutes) >= number("minutesFrom") ?? 0 && Double(t.minutes) <= number("minutesTo") ?? 9999
    }

    /// nil — такого адреса здесь нет
    mutating func answer(_ method: String, _ id: String?, _ b: JSON) -> Any? {
        switch (method, id) {
        case ("GET", nil): return all
        case ("POST", nil):
            let s = b.merging(["id": "o\(all.count + 1)-\(b["title"] ?? "")", "home": b["home"] ?? false]) { $1 }
            all.append(s)
            return s
        case ("PUT", "order"?):
            let ids = b["ids"] as? [String] ?? []
            all.sort { ids.firstIndex(of: $0["id"] as! String)! < ids.firstIndex(of: $1["id"] as! String)! }
            return JSON()
        case ("PATCH", let id?):
            guard let i = all.firstIndex(where: { $0["id"] as? String == id }) else { return 404 }
            all[i].merge(b) { $1 }
            return all[i]
        case ("DELETE", let id?): all.removeAll { $0["id"] as? String == id }; return JSON()
        default: return nil
        }
    }
}
#endif
