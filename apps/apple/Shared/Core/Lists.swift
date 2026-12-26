import Foundation

/// Во что сервер умеет выгружать списки.
enum ListKind: String, CaseIterable, Sendable {
    case json, mal, letterboxd, imdb
    var title: String { switch self { case .json: "DalyCinema"; case .mal: "MyAnimeList"; case .letterboxd: "Letterboxd"; case .imdb: "IMDb" } }
    var file: String { switch self { case .json: "dalycinema"; case .mal: "myanimelist"; case .letterboxd: "letterboxd"; case .imdb: "imdb" } }
    var note: String {
        switch self {
        case .json: L("Всё без потерь: на\u{00A0}другой сервер или про\u{00A0}запас")
        case .mal: L("Аниме: статусы, серии и\u{00A0}оценки")
        case .letterboxd: L("Просмотренные фильмы и\u{00A0}оценки")
        case .imdb: L("Просмотренные фильмы, сериалы и\u{00A0}оценки")
        }
    }
}

/// Сколько тайтлов попадёт в каждый файл.
struct ListExport: Codable, Hashable, Sendable {
    var json: Int
    var mal: Int
    var letterboxd: Int
    var imdb: Int
    subscript(_ k: ListKind) -> Int { switch k { case .json: json; case .mal: mal; case .letterboxd: letterboxd; case .imdb: imdb } }
}

/// Импорт: сервер читает список, показывает найденное и после согласия переносит.
struct ListImport: Codable, Hashable, Sendable {
    enum State: String, LenientEnum { case reading, ready, running, done, failed, unknown; static let fallback = State.unknown }
    struct Result: Codable, Hashable, Sendable { var moved: Int; var kept: Int; var added: Int; var lost: Int? }
    var source: String
    var name: String
    var state: State
    var done: Int
    var total: Int
    /// Сколько из найденного у человека уже есть
    var known: Int
    var missing: [String]
    /// Статус — сколько тайтлов; `none` — только оценка
    var statuses: [String: Int]
    var result: Result?
    var error: String?

    var going: Bool { state == .reading || state == .running }
    var same: Bool { total > 0 && known == total }
    var share: Double { total > 0 ? min(1, Double(done) / Double(total)) : 0 }
    var from: String {
        let site = source == "anilist" ? "AniList" : ListKind(rawValue: source == "dalycinema" ? "json" : source)?.title
        return [site, name.isEmpty ? nil : name].compactMap(\.self).joined(separator: ", ")
    }
    var found: [(name: String, count: Int)] {
        [("watching", L("Смотрю")), ("planned", L("В\u{00A0}планах")), ("completed", L("Просмотрено")), ("paused", L("Отложено")), ("dropped", L("Брошено")), ("none", L("Только оценка"))]
            .compactMap { k, n in statuses[k].flatMap { $0 > 0 ? (n, $0) : nil } }
    }
}
