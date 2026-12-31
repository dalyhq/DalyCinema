import Foundation

/// Ссылка `dalycinema://…` на место в приложении: с верхней полки Apple TV, из DalyHub, откуда угодно. Приглашение в комнату разбирает `Invite`.
/// Формат один на все платформы: docs/app-links.md
enum AppLink: Equatable, Sendable {
    case title(String)
    /// at — с какого места, мс; nil — с того, что помнит сервер
    case play(String, episode: String?, at: Int? = nil)
    /// Кадр витрины, которого на сервере ещё нет: `источник/вид/номер`. Приложение находит его в своей витрине
    case find(String)

    var url: URL {
        var c = URLComponents()
        c.scheme = Invite.scheme
        switch self {
        case .title(let id): (c.host, c.path) = ("title", "/\(id)")
        case .find(let key): (c.host, c.path) = ("find", "/\(key)")
        case .play(let id, let episode, let at):
            (c.host, c.path) = ("play", "/\(id)")
            let q = [episode.map { URLQueryItem(name: "episode", value: $0) }, at.map { URLQueryItem(name: "t", value: String($0 / 1000)) }].compactMap(\.self)
            if !q.isEmpty { c.queryItems = q }
        }
        return c.url!
    }
    init?(_ url: URL) {
        guard url.scheme?.lowercased() == Invite.scheme, let c = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return nil }
        let parts = c.path.split(separator: "/").map(String.init), episode = Self.value("episode", c)
        // Ссылку может прислать кто угодно, а части уходят в адреса сервера
        let plain = { (s: String) in !s.isEmpty && s.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-" || $0 == "_") } }
        guard (parts + [episode].compactMap(\.self)).allSatisfy(plain) else { return nil }
        switch (c.host, parts.count) {
        case ("title", 1): self = .title(parts[0])
        // Место бессмысленное — играем с того, что помнит сервер
        case ("play", 1): self = .play(parts[0], episode: episode, at: Self.value("t", c).flatMap(Int.init).flatMap { (0..<1_000_000).contains($0) ? $0 * 1000 : nil })
        case ("find", 3): self = .find(parts.joined(separator: "/"))
        default: return nil
        }
    }

    /// Ссылка названа для другого адреса. Это ещё не чужой сервер: дома к своему ходят и по домашнему адресу
    static func elsewhere(_ url: URL, base: URL?) -> Bool {
        guard url.scheme?.lowercased() == Invite.scheme, let c = URLComponents(url: url, resolvingAgainstBaseURL: false), let server = value("server", c) else { return false }
        // Порт по умолчанию — не порт: http и https одного сервера — один и тот же сервер
        func place(_ u: URL?) -> [String]? {
            guard let u, let host = u.host()?.lowercased(), let scheme = u.scheme?.lowercased() else { return nil }
            return [host, u.port.flatMap { $0 == ["http": 80, "https": 443][scheme] ? nil : String($0) } ?? ""]
        }
        guard let asked = place(URL(string: server)) else { return true }
        return asked != place(base)
    }
    private static func value(_ name: String, _ c: URLComponents) -> String? { c.queryItems?.first { $0.name == name }?.value }
}
