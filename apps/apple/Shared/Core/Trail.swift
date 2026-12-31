import Foundation

/// Последние шаги для разбора проблемы: виды экранов и отказы сервера. Уходят только вместе с сообщением или сбоем.
@MainActor
enum Trail {
    struct Step: Codable, Sendable { var ago: Int; var kind: String; var what: String }
    private struct Mark: Codable { var at: Date; var kind: String; var what: String }

    private static let keep = 30
    private static let key = "trail"
    private static var marks: [Mark] = []
    /// Шаги прошлого запуска: система рассказывает о сбое только при следующем
    static let before: [Step] = {
        guard let raw = UserDefaults.standard.data(forKey: key), let old = try? JSONDecoder().decode([Mark].self, from: raw) else { return [] }
        return steps(old, to: old.last?.at ?? .now)
    }()

    static var steps: [Step] { steps(marks, to: .now) }
    private static func steps(_ m: [Mark], to end: Date) -> [Step] { m.map { Step(ago: max(0, Int(end.timeIntervalSince($0.at))), kind: $0.kind, what: $0.what) } }
    /// Экран, с которого пришли жаловаться
    static var place: String? { marks.last { $0.kind == "screen" && $0.what != "problem" }?.what }

    static func screen(_ name: String) { add("screen", name) }
    /// Поиск в адресе — это слова человека; номера уберёт сервер
    static func api(_ method: String, _ path: String, _ status: Int) { add("api", "\(method) \(path.split(separator: "?").first ?? "") \(status)") }

    private static func add(_ kind: String, _ what: String) {
        _ = before
        if marks.last?.kind == kind, marks.last?.what == what { marks.removeLast() }
        marks.append(Mark(at: .now, kind: kind, what: what))
        marks = marks.suffix(keep)
        UserDefaults.standard.set(try? JSONEncoder().encode(marks), forKey: key)
    }

    /// «pluginCatalog» → «plugin-catalog»: так же называет экраны сайт
    nonisolated static func word(_ s: String) -> String {
        s.reduce(into: "") { out, c in out += c.isUppercase ? (out.isEmpty ? "" : "-") + c.lowercased() : String(c) }
    }
}

/// Приложение и система — для сообщения о проблеме.
enum About {
    static var version: String {
        let i = Bundle.main.infoDictionary
        return "\(i?["CFBundleShortVersionString"] as? String ?? "0") (\(i?["CFBundleVersion"] as? String ?? "0"))"
    }
    static var system: String {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        #if os(macOS)
        let name = "macOS"
        #elseif os(tvOS)
        let name = "tvOS"
        #elseif os(visionOS)
        let name = "visionOS"
        #else
        let name = "iOS"
        #endif
        return "\(name) \(v.majorVersion).\(v.minorVersion)"
    }
}
