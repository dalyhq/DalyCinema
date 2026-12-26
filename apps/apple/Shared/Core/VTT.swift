import Foundation

/// Реплика субтитров: текст с курсивом и полужирным, место на кадре.
struct Cue: Hashable, Sendable {
    struct Run: Hashable, Sendable { var text: String; var italic = false; var bold = false }
    var startMs: Int
    var endMs: Int
    var runs: [Run]
    /// Песни и надписи сверху
    var top = false
    var text: String { runs.map(\.text).joined() }
}

/// Разбор WebVTT. Чужие и битые блоки пропускаются, остальные реплики живут.
enum VTT {
    static func parse(_ source: String) -> [Cue] {
        let text = source.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\r", with: "\n")
            .replacingOccurrences(of: "\u{FEFF}", with: "")
        var cues: [Cue] = []
        var lines = text.split(separator: "\n", omittingEmptySubsequences: false)[...]
        while let line = lines.popFirst() {
            guard let arrow = line.range(of: "-->"),
                  let start = time(line[..<arrow.lowerBound]) else { continue }
            let rest = line[arrow.upperBound...].split(whereSeparator: \.isWhitespace)
            guard let first = rest.first, let end = time(first) else { continue }
            var body: [Substring] = []
            while let l = lines.first, !l.allSatisfy(\.isWhitespace) { body.append(l); lines.removeFirst() }
            guard end > start else { continue }
            let runs = markup(body.joined(separator: "\n"))
            guard runs.contains(where: { !$0.text.allSatisfy(\.isWhitespace) }) else { continue }
            cues.append(Cue(startMs: start, endMs: end, runs: runs, top: isTop(rest.dropFirst())))
        }
        return cues.sorted { ($0.startMs, $0.endMs) < ($1.startMs, $1.endMs) }
    }

    /// Куски субтитров захватывают немного прошлого: повторы на стыке выбрасываются.
    static func merge(_ a: [Cue], _ b: [Cue]) -> [Cue] {
        let known = Set(a)
        return (a + b.filter { !known.contains($0) }).sorted { ($0.startMs, $0.endMs) < ($1.startMs, $1.endMs) }
    }

    /// Реплики, видимые в этот момент. Список отсортирован по началу.
    static func active(_ cues: [Cue], at ms: Int) -> [Cue] {
        var lo = 0, hi = cues.count
        while lo < hi { let m = (lo + hi) / 2; if cues[m].startMs <= ms { lo = m + 1 } else { hi = m } }
        return cues[..<lo].suffix(64).filter { $0.endMs > ms }
    }

    static func time(_ s: some StringProtocol) -> Int? {
        let parts = s.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: ",", with: ".").split(separator: ":")
        guard (2...3).contains(parts.count), let sec = Double(parts.last!) else { return nil }
        let head = parts.dropLast().map { Int($0) }
        guard !head.contains(nil) else { return nil }
        let minutes = head.compactMap(\.self).reduce(0) { $0 * 60 + $1 }
        return minutes * 60_000 + Int((sec * 1000).rounded())
    }

    private static func isTop(_ settings: ArraySlice<Substring>) -> Bool {
        for s in settings where s.hasPrefix("line:") {
            let v = s.dropFirst(5).split(separator: ",").first ?? ""
            if v.hasSuffix("%") { return (Double(v.dropLast()) ?? 100) < 50 }
            if let n = Int(v) { return n >= 0 && n < 8 }
        }
        return false
    }

    static func markup(_ s: String) -> [Cue.Run] {
        var runs: [Cue.Run] = []
        var italic = 0, bold = 0
        var buffer = ""
        func flush() {
            guard !buffer.isEmpty else { return }
            runs.append(.init(text: entities(buffer), italic: italic > 0, bold: bold > 0))
            buffer = ""
        }
        var i = s.startIndex
        while i < s.endIndex {
            if s[i] == "<", let close = s[i...].firstIndex(of: ">") {
                let tag = s[s.index(after: i)..<close].lowercased()
                switch tag.split(whereSeparator: { $0 == "." || $0 == " " }).first ?? "" {
                case "i": flush(); italic += 1
                case "/i": flush(); italic = max(0, italic - 1)
                case "b": flush(); bold += 1
                case "/b": flush(); bold = max(0, bold - 1)
                default: break
                }
                i = s.index(after: close)
            } else {
                buffer.append(s[i])
                i = s.index(after: i)
            }
        }
        flush()
        return runs
    }

    private static func entities(_ s: String) -> String {
        guard s.contains("&") else { return s }
        return [("&lt;", "<"), ("&gt;", ">"), ("&nbsp;", "\u{00A0}"), ("&lrm;", "\u{200E}"), ("&rlm;", "\u{200F}"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")]
            .reduce(s) { $0.replacingOccurrences(of: $1.0, with: $1.1) }
    }
}
