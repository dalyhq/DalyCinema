import Foundation

/// Отбор каталога — «всего кино» или своего сервера. Текстом это параметры запроса, те же, что у сайта: так он и лежит в своей полке.
struct CatalogFilter: Hashable, Sendable {
    enum Source: String, Codable, Sendable { case all, server }
    struct Years: Hashable, Sendable { var from: Int?; var to: Int? }

    var source: Source
    var genres: [String] = []
    var without: [String] = []
    var countries: [String] = []
    /// Язык озвучки: его знает только свой сервер
    var langs: [String] = []
    var years: Years?
    var minRating: String?
    /// «от-до» в минутах, край бывает пустым
    var length: String?
    var status: String?
    var kind: String?
    var unseen = false
    var dubbed = false
    var sort: String?
    var order: String?
    /// Условия полки с сайта, которых в приложении не выбрать: их видно, и правка полки их не теряет
    var other: [String: String] = [:]

    init(_ source: Source, _ query: String = "") {
        self.source = source
        var q: [String: String] = [:]
        // Пробел сайт пишет и плюсом
        for i in URLComponents(string: "?" + query.replacingOccurrences(of: "+", with: "%20"))?.queryItems ?? [] { q[i.name] = i.value.flatMap { $0.isEmpty ? nil : $0 } }
        func take(_ k: String) -> String? { q.removeValue(forKey: k) }
        func list(_ k: String) -> [String] { take(k)?.split(separator: ",").map(String.init) ?? [] }
        (genres, without, countries, langs) = (list("genres"), list("withoutGenres"), list(countryKey), list("audioLang"))
        let (a, b) = (take("yearFrom").flatMap { Int($0) }, take("yearTo").flatMap { Int($0) })
        if a != nil || b != nil { years = Years(from: a, to: b) }
        let (c, d) = (take("minutesFrom") ?? "", take("minutesTo") ?? "")
        if !(c + d).isEmpty { length = "\(c)-\(d)" }
        (minRating, status, kind, sort, order) = (take("minRating"), take("status"), take("kind"), take("sort"), take("order"))
        (unseen, dubbed) = (take(unseenKey) == "true", take("dubbed") == "true")
        other = q
    }

    /// Одно и то же у двух каталогов зовётся по-разному
    private var countryKey: String { source == .all ? "country" : "countries" }
    private var unseenKey: String { source == .all ? "unseen" : "unplayed" }

    var params: [String: String] {
        var p = other
        for (k, v) in [("genres", genres), ("withoutGenres", without), (countryKey, countries), ("audioLang", langs)] where !v.isEmpty { p[k] = v.joined(separator: ",") }
        p["yearFrom"] = years?.from.map(String.init)
        p["yearTo"] = years?.to.map(String.init)
        let edges = length?.split(separator: "-", omittingEmptySubsequences: false).map(String.init) ?? []
        if edges.count == 2 { for (k, v) in zip(["minutesFrom", "minutesTo"], edges) where !v.isEmpty { p[k] = v } }
        (p["minRating"], p["status"], p["kind"], p["sort"], p["order"]) = (minRating, status, kind, sort, order)
        if unseen { p[unseenKey] = "true" }
        if dubbed { p["dubbed"] = "true" }
        return p
    }
    /// old — сервер без своих полок: он знает один жанр и один год
    func query(old: Bool = false) -> [String: String] {
        var p = params
        if old {
            p["genre"] = genres.first
            if let y = years { p["year"] = y.from == y.to ? y.from.map(String.init) : "\(y.from ?? 1880)-\(y.to ?? 2100)" }
        }
        return p
    }
    static func text(_ p: [String: String]) -> String {
        p.sorted { $0.key < $1.key }.map { "\($0.key)=\($0.value.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? "")" }.joined(separator: "&")
    }
    var text: String { Self.text(params) }

    /// Без порядка: он не отбирает
    var cleared: CatalogFilter { var f = CatalogFilter(source); (f.sort, f.order) = (sort, order); return f }
    var isEmpty: Bool { self == cleared }

    mutating func toggle(genre: String) { without.removeAll { $0 == genre }; Self.toggle(&genres, genre) }
    mutating func toggle(without genre: String) { genres.removeAll { $0 == genre }; Self.toggle(&without, genre) }
    static func toggle(_ list: inout [String], _ v: String) { if let i = list.firstIndex(of: v) { list.remove(at: i) } else { list.append(v) } }

    /// «Для вас» и «Похоже на…» собраны под человека: сервер их не фильтрует
    static func personal(_ id: String) -> Bool { ["for-you", "because", "series-whole", "movies-out", "movies-cinema"].contains(id) }
    /// На полке одного вида выбирать вид незачем
    static func anyKind(_ id: String, _ scope: Scope) -> Bool {
        scope == .all && id != "upcoming" && !["movies-", "series-", "anime-"].contains { id.hasPrefix($0) }
    }
}

/// Чем можно отобрать этот каталог. Чего провайдер не умеет, того здесь нет.
struct CatalogFields: Equatable, Sendable {
    struct Choice: Hashable, Sendable { var value: String; var name: String }
    var genres: [Choice] = []
    var countries: [Choice] = []
    var langs: [Choice] = []
    var kinds: [Choice] = []
    var status = false
    var dubbed = false
    /// Длина — у серии, а не у фильма
    var episodes = false

    static let ratings = ["6", "7", "8", "9"]
    var lengths: [Choice] { (episodes ? ["-30", "30-50", "50-"] : ["-90", "90-120", "120-"]).map { Choice(value: $0, name: Format.length($0)) } }
    static var statuses: [Choice] { [Choice(value: "continuing", name: L("Ещё выходит")), Choice(value: "ended", name: L("Завершён"))] }

    init() {}
    init(_ e: ExploreFields, _ scope: Scope, kinds: Bool, anime: Bool = true) {
        genres = e.genres.map { Choice(value: $0.id, name: $0.name) }
        countries = Self.countries(e.countries)
        status = e.status
        episodes = scope == .series || scope == .anime
        if kinds { self.kinds = [("movie", L("Фильмы")), ("series", L("Сериалы")), ("anime", L("Аниме"))].filter { anime || $0.0 != "anime" }.map { Choice(value: $0, name: $1) } }
    }
    init(_ f: Facets, _ scope: Scope) {
        // Списки идут через запятую, поэтому запятая внутри имени — %2C
        genres = f.genres.map { Choice(value: $0.value.replacingOccurrences(of: ",", with: "%2C"), name: $0.name) }
        countries = f.countries.map { Choice(value: $0.value.replacingOccurrences(of: ",", with: "%2C"), name: $0.name) }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        langs = f.audioLangs.map { Choice(value: $0.value, name: Format.language($0.value) ?? $0.name) }
        episodes = scope == .series || scope == .anime
        (status, dubbed) = (episodes, true)
    }
    private static func countries(_ codes: [String]) -> [Choice] {
        codes.map { Choice(value: $0, name: Format.country($0)) }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }
}

/// Выбранное короткой меткой. without — тот же отбор уже без неё.
struct FilterChip: Hashable, Identifiable, Sendable {
    var id: String
    var name: String
    /// Годится в название полки
    var telling = true
    var without: CatalogFilter
}

extension CatalogFilter {
    private static var site: [String: String] { ["studio": L("Студия"), "studios": L("Студия"), "hdr": "HDR", "liked": L("Понравилось"), "resolution": L("Качество"), "dub": L("Студия озвучки"), "subLang": L("Язык субтитров"),
                               "tags": L("Теги"), "ageRatings": L("Возраст"), "library": L("Медиатека"), "letter": L("Первая буква"), "inProgress": L("Начали и\u{00A0}не\u{00A0}досмотрели"), "watched": L("Просмотрено")] }

    func chips(_ fields: CatalogFields) -> [FilterChip] {
        var out: [FilterChip] = []
        func add(_ id: String, _ name: String, telling: Bool = true, _ drop: (inout CatalogFilter) -> Void) {
            var f = self
            drop(&f)
            out.append(FilterChip(id: id, name: name, telling: telling, without: f))
        }
        func name(_ v: String, _ all: [CatalogFields.Choice]) -> String { all.first { $0.value == v }?.name ?? v.replacingOccurrences(of: "%2C", with: ",") }
        if let kind { add("kind", name(kind, fields.kinds)) { $0.kind = nil } }
        for g in genres { add("g/\(g)", name(g, fields.genres)) { $0.toggle(genre: g) } }
        for g in without { add("w/\(g)", L("Кроме: \(name(g, fields.genres))"), telling: false) { $0.toggle(without: g) } }
        if let years { add("years", Format.years(years)) { $0.years = nil } }
        if let minRating { add("rating", L("Оценка от\u{00A0}\(minRating)")) { $0.minRating = nil } }
        if let length { add("length", Format.length(length)) { $0.length = nil } }
        for c in countries { add("c/\(c)", Format.country(c)) { $0.countries.removeAll { $0 == c } } }
        if let status { add("status", name(status, CatalogFields.statuses)) { $0.status = nil } }
        for l in langs { add("l/\(l)", L("Озвучка: \(name(l, fields.langs))")) { $0.langs.removeAll { $0 == l } } }
        if dubbed { add("dubbed", L("Есть озвучка"), telling: false) { $0.dubbed = false } }
        if unseen { add("unseen", L("Не\u{00A0}начинали")) { $0.unseen = false } }
        for k in other.keys.sorted() { add(k, Self.site[k] ?? k, telling: false) { $0.other[k] = nil } }
        return out
    }
    /// Название, если человек не придумает своё: «Драма, комедия, 2020-е»
    func title(_ fields: CatalogFields) -> String {
        chips(fields).filter(\.telling).prefix(3).map(\.name).enumerated().map { $0 == 0 ? $1 : $1.prefix(1).lowercased() + $1.dropFirst() }.joined(separator: ", ")
    }

    /// Готовые отрезки лет: последние годы, десятилетия и всё, что раньше. single — только по одному году
    static func spans(now: Int = Calendar.current.component(.year, from: .now), single: Bool = false) -> [Years] {
        if single { return (1950...now).reversed().map { Years(from: $0, to: $0) } }
        let decade = now / 10 * 10
        return (0..<3).map { Years(from: now - $0, to: now - $0) } + (0..<5).map { Years(from: decade - $0 * 10, to: decade - $0 * 10 + 9) } + [Years(from: 1900, to: decade - 41)]
    }
}

extension Format {
    static func years(_ y: CatalogFilter.Years) -> String {
        switch (y.from, y.to) {
        case (let a?, let b?) where a == b: String(a)
        case (let a?, let b?) where a == 1900: L("До\u{00A0}\(b)")
        case (let a?, let b?) where a % 10 == 0 && b == a + 9: L("\(a < 2000 ? a - 1900 : a)-е")
        case (let a?, let b?): "\(a)–\(b)"
        case (let a?, nil): L("С\u{00A0}\(a)")
        case (nil, let b?): L("До\u{00A0}\(b)")
        case (nil, nil): L("Любой год")
        }
    }
    static func length(_ span: String) -> String {
        let p = span.split(separator: "-", omittingEmptySubsequences: false)
        guard p.count == 2 else { return span }
        return p[0].isEmpty ? L("До\u{00A0}\(p[1])\u{00A0}мин") : p[1].isEmpty ? L("От\u{00A0}\(p[0])\u{00A0}мин") : L("\(p[0])–\(p[1])\u{00A0}мин")
    }
    private static var ru: Locale { Lang.now.locale }
    static func country(_ code: String) -> String { code == "SU" ? L("СССР") : ru.localizedString(forRegionCode: code) ?? code }
    static func language(_ code: String) -> String? { ru.localizedString(forLanguageCode: code).map { $0.prefix(1).uppercased() + $0.dropFirst() } }
}

/// Сколько нашлось. Точное число знает только провайдер, а мы часть убираем: большое округляем, чтобы не обещать лишнего.
struct Found: Hashable, Sendable {
    var n: Int
    var exact: Bool
    private var about: String { let step = n > 1000 ? 100 : n > 100 ? 10 : 1; return ((n + step / 2) / step * step).formatted(.number.locale(Lang.now.locale)) }
    var name: String? { n == 0 ? nil : exact ? Format.titles(n) : L("Около\u{00A0}\(about)") }
    var show: String { n == 0 ? (exact ? L("Ничего не\u{00A0}нашлось") : L("Показать")) : exact ? L("Показать \(Format.titles(n))") : L("Показать около\u{00A0}\(about)") }
}
