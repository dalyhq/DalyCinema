import Foundation

/// Последние досмотренные серии перед местом остановки, последняя — первой.
struct Recall: Codable, Hashable, Sendable {
    var target: PlayTarget
    var episodes: [Episode]
}

extension Format {
    /// За две недели сериал успевает забыться: кнопка становится заметнее. Порог — как на сайте (`utils/recall.ts`)
    static func longAgo(_ d: Date, now: Date = .now) -> Bool { now.timeIntervalSince(d) > 14 * 86_400 }
    static func stopped(_ t: PlayTarget) -> String {
        let place = place(t)?.replacingOccurrences(of: " · ", with: ", ") ?? ""
        return t.state == .resume ? L("Вы остановились на\u{00A0}\(t.positionMs / 60_000 + 1)-й минуте: \(place)") : L("Дальше — \(place)")
    }
    static func lastSeen(_ d: Date, now: Date = .now) -> String { L("Последний раз — \(ago(d, now: now))") }
}
