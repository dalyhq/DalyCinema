import Foundation

/// Решения плеера без самого плеера: отметки, автопропуск, следующая серия, спрайты превью.
enum Playback {
    /// Сомнительные отметки сами не пропускаются.
    static let autoConfidence = 0.8
    static let countdownMs = 10_000
    /// Сколько кнопка «Пропустить» видна без управления
    static let freshMs = 6_000

    static func marker(at ms: Int, in markers: [Marker]) -> Marker? {
        markers.first { $0.startMs <= ms && ms < $0.endMs && $0.type != .unknown }
    }

    static func mode(_ type: MarkerType, _ s: SkipSettings) -> SkipMode {
        switch type {
        case .recap: s.recap
        case .opening: s.opening
        case .ending: s.ending
        case .credits: s.credits
        case .preview, .unknown: .ask
        }
    }

    enum Offer: Equatable, Sendable {
        case none
        case skip(Marker)
        case autoSkip(Marker)
        case next(fromMs: Int)
    }

    /// Что предложить в этот момент.
    static func offer(at ms: Int, markers: [Marker], skip: SkipSettings, durationMs: Int, hasNext: Bool) -> Offer {
        if hasNext, let from = tailStart(markers, durationMs: durationMs), ms >= from { return .next(fromMs: from) }
        guard let m = marker(at: ms, in: markers) else { return .none }
        // Конец фильма или последней серии: пропускать титры некуда
        if durationMs - m.endMs < 2_000, m.type != .opening, m.type != .recap { return .none }
        switch mode(m.type, skip) {
        case .never: return .none
        case .ask: return .skip(m)
        case .auto: return m.verified || m.confidence >= autoConfidence ? .autoSkip(m) : .skip(m)
        }
    }

    /// Откуда до конца серии идут только титры и анонс. Сцена после титров «хвостом» не считается:
    /// там предлагаем пропустить эндинг, а не уйти на следующую серию. Без отметок — последние 15 с.
    static func tailStart(_ markers: [Marker], durationMs: Int) -> Int? {
        guard durationMs > 60_000 else { return nil }
        let tail = markers.filter { [.ending, .credits, .preview].contains($0.type) }.sorted { $0.startMs > $1.startMs }
        var from = durationMs
        for m in tail where from - m.endMs <= 15_000 { from = min(from, m.startMs) }
        if from < durationMs { return from }
        return tail.isEmpty ? durationMs - 15_000 : nil
    }

    /// Плитка спрайта для момента: номер листа и место в нём.
    static func tile(_ s: Storyboard, at ms: Int) -> (sheet: Int, column: Int, row: Int)? {
        let per = s.columns * s.rows
        guard per > 0, s.intervalMs > 0, s.count > 0 else { return nil }
        let i = min(s.count - 1, max(0, ms / s.intervalMs))
        return (i / per, i % per % s.columns, i % per / s.columns)
    }

    /// Дорожка плеера для дорожки сервера: по имени (NAME = id), иначе по порядку.
    static func audioIndex(_ id: String, tracks: [AudioTrack], options: [String]) -> Int? {
        if let i = options.firstIndex(of: id) { return i }
        guard let i = tracks.firstIndex(where: { $0.id == id }), options.count == tracks.count else { return nil }
        return i
    }
}

/// Подменяет в master.m3u8 служебные NAME на подписи: системное меню Apple TV показывает их человеку.
enum MasterPlaylist {
    static func rewrite(_ text: String, base: URL, names: [String: String]) -> String {
        text.split(separator: "\n", omittingEmptySubsequences: false).map { raw -> String in
            var line = String(raw)
            if line.hasPrefix("#") {
                for (id, name) in names {
                    let safe = name.replacingOccurrences(of: "\"", with: "'")
                    line = line.replacingOccurrences(of: "NAME=\"\(id)\"", with: "NAME=\"\(safe)\"")
                }
                if let m = line.firstMatch(of: /URI="([^"]+)"/), let u = URL(string: String(m.1), relativeTo: base) {
                    line = line.replacingOccurrences(of: "URI=\"\(m.1)\"", with: "URI=\"\(u.absoluteString)\"")
                }
                return line
            }
            guard !line.trimmingCharacters(in: .whitespaces).isEmpty, let u = URL(string: line, relativeTo: base) else { return line }
            return u.absoluteString
        }.joined(separator: "\n")
    }
}
