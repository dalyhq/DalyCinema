#if DEBUG
import Foundation

/// Вход без сайта, удаление аккаунта, жалобы и блокировка встроенного сервера.
struct MockGate {
    /// Отказ с человеческим текстом
    struct Refusal { let status: Int; let text: String }
    /// Ещё не вошли: `-guest YES`
    private(set) var outside = UserDefaults.standard.bool(forKey: "guest")
    private var blocks: [[String: Any]] = [["id": "k", "name": "Клим"]]

    /// Что сервер рассказывает о себе вместе с человеком: `old` не знает ничего из этого
    func abilities(_ scenario: String) -> [String: Any] {
        if scenario == "old" { return [:] }
        let all = scenario != "demo"
        return ["canDelete": true, "safety": true, "problems": "developers", "language": "ru", "features": ["downloads": all, "requests": all, "catalogs": all, "anime": all]]
    }

    private static let names = ["t": "Тимур", "l": "Лея", "o": "Оскар"]
    /// nil — путь не наш; `.some(nil)` — сделано, ответа нет
    mutating func answer(_ method: String, _ p: [String], _ b: [String: Any], admin: Bool) -> Any?? {
        let id = p.last ?? ""
        switch (method, p.first ?? "", p.count) {
        case ("POST", "auth", 2) where id == "demo": outside = false; return ["token": "guest"]
        case ("POST", "auth", 2) where id == "local":
            guard b["password"] as? String == "key" else { return Refusal(status: 401, text: "Имя или пароль не подошли") }
            outside = false
            return ["token": "t"]
        case ("DELETE", "me", 1): return admin ? Refusal(status: 409, text: "Вы единственный администратор: сначала передайте права другому") : .some(nil)
        case ("POST", "reports", 1), ("POST", "problems", 1): return .some(nil)
        case ("GET", "blocks", 1): return blocks
        case ("PUT", "blocks", 2): blocks.append(["id": id, "name": Self.names[id] ?? id]); return .some(nil)
        case ("DELETE", "blocks", 2): blocks.removeAll { $0["id"] as? String == id }; return .some(nil)
        default: return nil
        }
    }
}
#endif
