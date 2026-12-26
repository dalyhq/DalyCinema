import Foundation
import Security

/// Вход, который едет за человеком через связку ключей iCloud: вошёл на iPhone — на новом устройстве остаётся нажать «Продолжить».
/// Новое устройство получает свой отдельный вход, а этим только подтверждает его.
struct Pass: Codable, Hashable, Identifiable, Sendable {
    var server: URL
    var userId: String
    var name: String
    var token: String
    var id: String { "\(server.absoluteString) \(userId)" }
    var host: String { (server.host() ?? "") + (server.port.map { ":\($0)" } ?? "") }

    private static let service = "rest.daly.cinema.pass"
    #if os(macOS)
    // На Mac общая связка требует права, которого у приложения нет
    static func all() -> [Pass] { [] }
    func keep() {}
    func drop() {}
    #else
    private static var query: [String: Any] { [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrSynchronizable as String: true] }
    static func all() -> [Pass] {
        var out: CFTypeRef?
        let q = query.merging([kSecReturnData as String: true, kSecMatchLimit as String: kSecMatchLimitAll]) { $1 }
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let list = out as? [Data] else { return [] }
        return list.compactMap { try? JSONDecoder().decode(Pass.self, from: $0) }.sorted { $0.id < $1.id }
    }
    /// Уже есть — не трогаем: иначе iPhone и iPad переписывали бы запись друг за другом
    func keep() {
        guard !Self.all().contains(where: { $0.id == id && $0.name == name }), let data = try? JSONEncoder().encode(self) else { return }
        drop()
        let q = Self.query.merging([kSecAttrAccount as String: id, kSecValueData as String: data, kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlock]) { $1 }
        SecItemAdd(q as CFDictionary, nil)
    }
    func drop() { SecItemDelete(Self.query.merging([kSecAttrAccount as String: id]) { $1 } as CFDictionary) }
    #endif
}
