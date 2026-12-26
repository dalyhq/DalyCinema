import Foundation

/// Фильм ещё не вышел в хорошем качестве.
struct Premiere: Codable, Hashable, Sendable {
    /// Уже идёт в кино
    var showing: Bool
    /// Дни без времени: 2026-12-03
    var cinema: String
    /// nil — выпуск не объявлен
    var home: String?
    /// Просили сказать, когда выйдет
    var waiting: Bool

    /// Чего ждать: выхода, если день объявлен, иначе — премьеры
    func when(now: Date = .now) -> String {
        if let home { return L("Выйдет \(Self.day(home, now))") }
        return L("В\u{00A0}кино \(showing ? L("с\u{00A0}") : "")\(Self.day(cinema, now))")
    }
    /// Строка на странице фильма
    func line(now: Date = .now) -> String {
        [showing ? L("Пока только в\u{00A0}кино") : L("Ещё не\u{00A0}вышел"), showing && home == nil ? nil : when(now: now)].compactMap(\.self).joined(separator: " · ")
    }
    /// Год нужен, только когда день далеко
    static func day(_ s: String, _ now: Date = .now) -> String {
        let p = s.prefix(10).split(separator: "-").compactMap { Int($0) }
        guard p.count == 3, let d = Calendar.current.date(from: DateComponents(year: p[0], month: p[1], day: p[2], hour: 12)) else { return s }
        let far = abs(d.timeIntervalSince(now)) > 300 * 86400
        let style = Date.FormatStyle(locale: Lang.now.locale).day().month(.wide)
        return d.formatted(far ? style.year() : style)
    }
}

/// Другие виды одной полки: берутся по нажатию.
struct ShelfChoice: Codable, Hashable, Sendable, Identifiable { var id: String; var title: String }

struct SagaPart: Codable, Hashable, Sendable {
    var item: DiscoverItem
    var date: String?
    /// Уже вышла
    var out: Bool
    var watched: Bool
    /// 0…1 у начатой
    var progress: Double
}
/// Франшиза по порядку. total и watched считают вышедшие части.
struct Saga: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var name: String
    var posterUrl: String?
    var backdropUrl: String?
    var total: Int
    var watched: Int
    /// nil — просмотрено всё, что вышло
    var next: SagaPart?
    /// Только на странице саги
    var parts: [SagaPart]?

    var begun: Bool { watched > 0 || (next?.progress ?? 0) > 0 }
    var seen: String { begun ? L("Посмотрено \(watched) из\u{00A0}\(total)") : Format.count(total, "часть", "части", "частей") }
    /// Место следующей среди всех частей, с нуля
    var nextIndex: Int? { next.flatMap { n in parts?.firstIndex { $0.item == n.item } } }
}
struct SagaRef: Codable, Hashable, Sendable { var id: String; var name: String }
