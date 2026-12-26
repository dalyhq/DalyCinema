import Foundation

/// Озвучка студии, которую человек любит или выбрал для самого тайтла.
struct DubMark: Codable, Hashable, Sendable {
    var studio: String
    /// Уже на сервере; иначе только в раздачах
    var here: Bool
    var label: String { here ? L("есть озвучка \(studio)") : L("озвучка \(studio) есть в раздачах") }
}

// Синтезированный Codable выбирает эту перегрузку: без раздач остаётся только то, что на сервере
extension KeyedDecodingContainer {
    func decodeIfPresent(_ type: DubMark.Type, forKey key: Key) throws -> DubMark? {
        guard contains(key), try !decodeNil(forKey: key) else { return nil }
        let from = try superDecoder(forKey: key), mark = try DubMark(from: from)
        return mark.here || from.has(\.downloads) ? mark : nil
    }
}

/// До какой серии дошла студия.
struct DubReach: Codable, Hashable, Sendable, Identifiable {
    /// У фильма номеров нет
    struct Place: Codable, Hashable, Sendable {
        var season: Int?
        var episode: Int?
        var text: String { L("\(episode ?? 0)-й серии") + ((season ?? 1) > 1 ? L(" \(season!)-го сезона") : "") }
    }
    var studioId: String
    var studio: String
    var here: Place?
    /// Только если в раздачах озвучено дальше, чем на сервере
    var release: Place?
    /// Озвучено всё, что вышло
    var all: Bool
    var id: String { studioId }
    /// Без того, что нашлось только в раздачах
    var onServer: DubReach? {
        guard here != nil else { return nil }
        var d = self
        if d.release != nil { (d.release, d.all) = (nil, false) }
        return d
    }

    var text: String? {
        guard let p = here ?? release else { return nil }
        if p.episode == nil { return here != nil ? L("озвучка есть") : L("озвучка есть в\u{00A0}раздачах") }
        if let here, let release { return L("озвучено до \(here.text), в\u{00A0}раздачах\u{00A0}— до \(release.text)") }
        if all { return here != nil ? L("озвучено всё, что вышло") : L("в\u{00A0}раздачах озвучено всё, что вышло") }
        return here != nil ? L("озвучено до \(p.text)") : L("в\u{00A0}раздачах озвучено до \(p.text)")
    }
}

struct Studio: Codable, Hashable, Sendable, Identifiable { var id: String; var name: String }

/// Любимые студии и та, в чьей озвучке человек и так смотрит.
struct MyDubs: Codable, Sendable { var studios: [Studio]; var suggest: Studio? }
