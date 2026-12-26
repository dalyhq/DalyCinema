import Foundation

/// Оценка службы: TMDB, IMDb, плагин.
struct ScoreFrom: Codable, Hashable, Sendable {
    var source: String
    var name: String
    var value: Double
    var max: Double
}
/// Ответ на «Статус» и «Оценку». Прежний сервер `liked` не присылает
struct Marks: Codable, Hashable, Sendable { var myStatus: WatchStatus?; var myScore: Int?; var inList: Bool; var liked: Int? }

/// Своя оценка 1…10. С «нравится» это одно мнение: от восьми — нравится, до четырёх — нет.
enum Score {
    static let all = 1...10
    private static var words: [String] { [L("ужасно"), L("очень плохо"), L("плохо"), L("слабо"), L("средне"), L("неплохо"), L("хорошо"), L("очень хорошо"), L("отлично"), L("шедевр")] }
    static func word(_ n: Int) -> String { words[min(max(n, 1), 10) - 1] }
    static func liked(_ n: Int?) -> Int { n.map { $0 >= 8 ? 1 : $0 <= 4 ? -1 : 0 } ?? 0 }
    static func text(_ r: ScoreFrom) -> String { r.max == 100 ? "\(Int(r.value.rounded()))\(Format.nb)%" : Format.rating(r.value) }
    /// Имя есть, когда оценил один. Средняя среди друзей, которые показывают, что смотрят: остальных сервер не присылает
    static func friends(_ list: [TitleFriend]) -> (value: Double, name: String?)? {
        let rated = list.filter { $0.score != nil }
        guard let first = rated.first else { return nil }
        return (Double(rated.compactMap(\.score).reduce(0, +)) / Double(rated.count), rated.count == 1 ? first.name : nil)
    }
}
