import Foundation

/// Договор с помощником `dalycinema-agent run --stdio`: строка настроек на вход, строки JSON на выход.
struct AgentConfig: Encodable, Equatable, Sendable {
    var server: String
    var token: String
    var homeNetwork: Bool
    var thisComputer: Bool
    var name: String

    var line: Data {
        let e = JSONEncoder()
        e.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        return ((try? e.encode(self)) ?? Data("{}".utf8)) + Data("\n".utf8)
    }
    static let stop = Data(#"{"type":"stop"}"#.utf8) + Data("\n".utf8)

    /// Токен по открытой сети не отправляем; сервер на этом же Mac — можно
    static func secure(_ server: URL) -> Bool {
        guard server.scheme?.lowercased() != "https" else { return true }
        let host = server.host()?.lowercased() ?? ""
        return ["localhost", "127.0.0.1", "::1", "[::1]"].contains(host)
    }
}

enum AgentReason: String, LenientEnum {
    case badToken = "bad_token", replaced, insecure, unreachable, oldAgent = "old_agent", oldServer = "old_server", unknown
    static let fallback = AgentReason.unknown
    /// Само не пройдёт. В остальных случаях помощник раз в минуту пробует снова: место освободится, сервер обновят
    var isFinal: Bool { [.badToken, .insecure, .oldAgent].contains(self) }
}

enum AgentEvent: Equatable, Sendable {
    enum State: String, Decodable, Sendable { case connecting, online, offline, refused }
    case state(State, AgentReason?)
    case request(source: String, host: String, ok: Bool)

    /// Незнакомое пропускаем: помощник может быть новее приложения.
    init?(line: String) {
        struct Raw: Decodable {
            var type: String
            var state: State?
            var reason: AgentReason?
            var source: String?
            var host: String?
            var ok: Bool?
        }
        guard let r = try? JSONDecoder().decode(Raw.self, from: Data(line.utf8)) else { return nil }
        switch r.type {
        case "state": guard let s = r.state else { return nil }; self = .state(s, r.reason)
        case "request": guard let s = r.source, let h = r.host, let ok = r.ok else { return nil }; self = .request(source: s, host: h, ok: ok)
        default: return nil
        }
    }
}

/// Режет поток на строки. Бесконечную строку выбрасывает, а не копит в памяти.
struct LineCutter {
    static let limit = 64 * 1024
    private var rest = Data()
    private var skipping = false

    mutating func add(_ data: Data) -> [String] {
        var out: [String] = []
        for byte in data {
            if byte == 0x0A {
                if !skipping, !rest.isEmpty { out.append(String(decoding: rest, as: UTF8.self)) }
                rest.removeAll(keepingCapacity: true)
                skipping = false
            } else if !skipping {
                rest.append(byte)
                if rest.count > Self.limit { rest.removeAll(); skipping = true }
            }
        }
        return out
    }
}
