import Foundation
import Security

/// Токены устройства и домашнего агента в связке ключей: по записи на адрес сервера.
enum Keychain {
    static let device = "rest.daly.cinema.token", agent = "rest.daly.cinema.agent", ownAgent = "rest.daly.cinema.own-agent"

    private static func query(_ account: String, _ service: String) -> [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: account]
    }
    static func read(_ account: String, service: String = device) -> String? {
        var q = query(account, service)
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let data = out as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }
    static func write(_ value: String?, _ account: String, service: String = device) {
        SecItemDelete(query(account, service) as CFDictionary)
        guard let value else { return }
        var q = query(account, service)
        q[kSecValueData as String] = Data(value.utf8)
        q[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
        SecItemAdd(q as CFDictionary, nil)
    }
}
