import Foundation

/// Cookie из браузера → одна строка для сервера. То же, что `apps/web/app/utils/cookies.ts`, и с теми же случаями в тестах:
/// расширения выгружают их по-разному и часто сразу со всех сайтов, а с устройства должно уйти только нужное.
struct Cookie: Equatable {
    var name: String
    var value: String
    /// Без точки в начале; nil — в тексте сайт не назван
    var domain: String?
    var path = "/"
    var expires: Date?
}
struct CookieTaken: Equatable {
    var line: String
    var names: [String]
    var host: String?
    /// Самый поздний срок из взятых
    var until: Date?
    var expired: Int
}
enum CookieProblem: Error, Equatable {
    /// Их здесь нет; есть, но других сайтов; у всех вышел срок
    case none, alien, stale
}

enum Cookies {
    private enum Field { case name, value, domain, path, expires }
    private typealias Cells = [Field: String]

    private static func site(_ s: String?) -> String? {
        guard var x = s?.trimmingCharacters(in: .whitespaces).lowercased() else { return nil }
        x = x.replacing(/^[a-z]+:\/\//, with: "").replacing(/[\/:].*$/, with: "").replacing(/^\.+/, with: "")
        return x.isEmpty ? nil : x
    }
    private static func when(_ s: String?) -> Date? {
        guard let t = s?.trimmingCharacters(in: .whitespaces), !t.isEmpty else { return nil }
        if let n = Double(t) { return n > 0 ? Date(timeIntervalSince1970: n > 1e11 ? n / 1000 : n) : nil }
        if let d = APIClient.parseDate(t) { return d }
        for f in ["yyyy-MM-dd", "EEE, dd MMM yyyy HH:mm:ss zzz", "EEE, dd-MMM-yyyy HH:mm:ss zzz"] {
            let p = DateFormatter()
            (p.locale, p.timeZone, p.dateFormat) = (Locale(identifier: "en_US_POSIX"), .gmt, f)
            if let d = p.date(from: t) { return d }
        }
        return nil
    }
    private static func made(_ c: Cells) -> Cookie? {
        let name = (c[.name] ?? "").trimmingCharacters(in: .whitespacesAndNewlines), value = (c[.value] ?? "").trimmingCharacters(in: .whitespaces)
        // Перевод строки или «;» внутри значения подделал бы заголовок
        guard name.wholeMatch(of: /[^\s;,="()<>@:\\\/\[\]?{}]+/) != nil,
              value.unicodeScalars.allSatisfy({ $0 != ";" && $0.value >= 32 && $0.value != 127 }) else { return nil }
        let path = (c[.path] ?? "").trimmingCharacters(in: .whitespaces)
        return Cookie(name: name, value: value, domain: site(c[.domain]), path: path.isEmpty ? "/" : path, expires: when(c[.expires]))
    }

    /// «Host raw», «expirationDate» и «Domain» — у каждого расширения свои названия одного и того же
    private static func field(_ s: String) -> Field? {
        switch s.lowercased().replacing(/raw$/, with: "").replacing(/[^a-z]/, with: "") {
        case "name", "key": .name
        case "value", "content": .value
        case "domain", "host", "url": .domain
        case "path": .path
        case "expires", "expiration", "expirationdate", "expiry", "expiresmaxage": .expires
        default: nil
        }
    }

    private static func fromJSON(_ text: String) -> [Cookie]? {
        guard let data = try? JSONSerialization.jsonObject(with: Data(text.utf8)) else { return nil }
        let object = data as? [String: Any]
        guard let list = data as? [Any] ?? object?["cookies"] as? [Any] else {
            let plain = object?["cookies"] as? [String: Any] ?? object ?? [:]
            // Порядок ключей JSON теряет: возьмём алфавитный, чтобы строка не менялась от раза к разу
            return plain.sorted { $0.key < $1.key }.compactMap { k, v in (v as? String).flatMap { made([.name: k, .value: $0]) } }
        }
        return list.compactMap { item in
            guard let o = item as? [String: Any] else { return nil }
            var cells: Cells = [:]
            for (k, v) in o.sorted(by: { $0.key < $1.key }) where !(v is NSNull) {
                if let f = field(k), cells[f] == nil { cells[f] = (v as? String) ?? (v as? NSNumber)?.stringValue }
            }
            return made(cells)
        }
    }
    /// Строка cookies.txt: сайт, поддомены, путь, https, срок, имя, значение. Вместо табуляции после копирования бывают пробелы
    private static func netscape(_ line: String) -> Cookie? {
        let row = line.replacing(/^(?i)#HttpOnly_/, with: "")
        let c = row.contains("\t") ? row.components(separatedBy: "\t") : row.split(whereSeparator: \.isWhitespace).map(String.init)
        guard c.count >= 6, flag(c[1]), flag(c[3]), Double(c[4]) != nil else { return nil }
        return made([.name: c[5], .value: c.dropFirst(6).joined(separator: " "), .domain: c[0], .path: c[2], .expires: c[4]])
    }
    private static func flag(_ s: String) -> Bool { ["true", "false"].contains(s.lowercased()) }

    /// Столбцы строки; разделитель внутри кавычек — часть значения
    private static func cells(_ line: String, _ by: Character) -> [String] {
        var out = [""], quoted = false
        let s = Array(line)
        var i = 0
        while i < s.count {
            let c = s[i], last = out.count - 1
            if c == "\"", quoted, i + 1 < s.count, s[i + 1] == "\"" { out[last].append("\""); i += 1 } else if c == "\"", quoted || out[last].allSatisfy(\.isWhitespace) { quoted.toggle() } else if c == by, !quoted { out.append("") } else { out[last].append(c) }
            i += 1
        }
        return out.map { $0.trimmingCharacters(in: .whitespaces) }
    }
    /// Таблица из инструментов разработчика или CSV. Без шапки порядок столбцов — как в Chrome
    private static func fromTable(_ lines: [String]) -> [Cookie] {
        for by in ["\t", ",", ";", "|"] as [Character] {
            let head = cells(lines[0], by).map(field)
            guard head.contains(.name), head.contains(.value) else { continue }
            return lines.dropFirst().compactMap { l in
                var c: Cells = [:]
                for (f, v) in zip(head, cells(l, by)) { if let f { c[f] = v } }
                return made(c)
            }
        }
        return lines.compactMap { l in
            let c = cells(l, "\t")
            guard c.count >= 3, c[2].wholeMatch(of: /\.?[\w-]+(\.[\w-]+)*/) != nil else { return nil }
            return made([.name: c[0], .value: c[1], .domain: c[2], .path: c.count > 3 ? c[3] : "", .expires: c.count > 4 ? c[4] : ""])
        }
    }
    private static func pair(_ s: some StringProtocol) -> (String, String)? {
        guard let at = s.firstIndex(of: "="), at > s.startIndex else { return nil }
        return (s[..<at].trimmingCharacters(in: .whitespaces), s[s.index(after: at)...].trimmingCharacters(in: .whitespaces))
    }
    private static func fromSetCookie(_ line: String) -> Cookie? {
        let parts = line.replacing(/^(?i)set-cookie:/, with: "").split(separator: ";")
        guard let first = parts.first.flatMap(pair) else { return nil }
        let own = Dictionary(parts.dropFirst().compactMap(pair).map { ($0.0.lowercased(), $0.1) }) { a, _ in a }
        return made([.name: first.0, .value: first.1, .domain: own["domain"] ?? "", .path: own["path"] ?? "", .expires: own["expires"] ?? ""])
    }

    /// Все cookie из текста, в каком бы виде их ни выгрузили
    static func read(_ text: String) -> [Cookie] {
        let clean = text.replacing(/^\u{FEFF}/, with: "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return [] }
        if let json = fromJSON(clean) { return json }
        let lines = clean.split(whereSeparator: \.isNewline).map(String.init).filter { !$0.allSatisfy(\.isWhitespace) }
        let file = lines.filter { !$0.hasPrefix("#") || $0.lowercased().hasPrefix("#httponly_") }.compactMap(netscape)
        if !file.isEmpty { return file }
        let set = lines.filter { $0.lowercased().hasPrefix("set-cookie:") }
        if !set.isEmpty { return set.compactMap(fromSetCookie) }
        let table = fromTable(lines)
        guard table.isEmpty else { return table }
        return clean.replacing(/^(?i)cookie:/, with: "").split { $0 == ";" || $0.isNewline }.compactMap { pair($0).flatMap { made([.name: $0.0, .value: $0.1]) } }
    }

    /// Отправил бы браузер cookie этого домена на адрес из правила: `films.example`, `*.films.example`, `films.example:8080`
    private static func suits(_ domain: String, _ rule: String) -> Bool {
        let wide = rule.hasPrefix("*."), host = plain(rule).replacing(/:\d+$/, with: "")
        if domain == host || domain == "www.\(host)" { return true }
        // Домен из одного слова («com») не может быть общим для сайтов
        return (domain.contains(".") && host.hasSuffix(".\(domain)")) || (wide && domain.hasSuffix(".\(host)"))
    }
    private static func plain(_ rule: String) -> String { rule.hasPrefix("*.") ? String(rule.dropFirst(2)) : rule }

    /// Только нужное этому сайту. У зеркал cookie разные, смешивать их нельзя: берутся те, которых больше
    static func take(_ all: [Cookie], hosts: [String], now: Date = .now) throws(CookieProblem) -> CookieTaken {
        guard !all.isEmpty else { throw .none }
        let alive = { (c: Cookie) in c.expires.map { $0 > now } ?? true }
        var best: (host: String, list: [Cookie])?
        for host in hosts {
            let list = all.filter { c in c.domain.map { suits($0, host) } ?? false }
            if !list.isEmpty, list.count(where: alive) > best?.list.count(where: alive) ?? -1 { best = (host, list) }
        }
        let list = best?.list ?? all.filter { $0.domain == nil }
        guard !list.isEmpty else { throw .alien }
        let good = list.filter(alive)
        guard !good.isEmpty else { throw .stale }
        // Одно имя дважды: ближе к сайту та, у которой точнее домен, потом путь
        let near = { (c: Cookie) in (c.domain?.count ?? 0) * 1000 + c.path.count }
        var taken: [Cookie] = []
        for c in good {
            if let i = taken.firstIndex(where: { $0.name == c.name }) { if near(c) >= near(taken[i]) { taken[i] = c } } else { taken.append(c) }
        }
        return CookieTaken(line: taken.map { "\($0.name)=\($0.value)" }.joined(separator: "; "), names: taken.map(\.name), host: best.map { plain($0.host) },
                           until: taken.compactMap(\.expires).max(), expired: list.count - good.count)
    }
}
