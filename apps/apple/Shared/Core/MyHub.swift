import Foundation

/// `GET /api/me/hub`: подключён ли сервер к DalyHub и вошёл ли человек через него.
struct MyHub: Codable, Hashable, Sendable {
    struct Computer: Codable, Hashable, Sendable { var name: String; var online: Bool }
    /// Компьютеры, через которые сейчас можно ходить: свой и тот, что работает за сервер
    struct Ready: Codable, Hashable, Sendable { var own: Computer?; var shared: Computer? }

    var connected: Bool
    var name: String?
    var url: String?
    var account: Bool
    var sub: String?
    var agent: Ready?

    /// Домашний агент — дело Хаба, а не этого сервера
    var rules: Bool { connected && account }
}
