#if SELF_UPDATE
import Foundation

/// Версия и сборка: 1.10 новее 1.9, 1.1 и 1.1.0 — одно и то же, при равных версиях решает сборка.
struct AppVersion: Comparable, Sendable {
    private let parts: [UInt64]
    private let build: UInt64

    init?(_ version: String, _ build: String) {
        let parts = version.split(separator: ".", omittingEmptySubsequences: false).map { Self.number($0) }
        guard parts.count <= 4, let build = Self.number(build[...]) else { return nil }
        var known = parts.compactMap(\.self)
        guard known.count == parts.count else { return nil }
        while known.last == 0 { known.removeLast() }
        (self.parts, self.build) = (known, build)
    }
    /// Из Info.plist
    init?(info: [String: Any]?) {
        guard let v = info?["CFBundleShortVersionString"] as? String, let b = info?["CFBundleVersion"] as? String else { return nil }
        self.init(v, b)
    }
    /// Только цифры и не больше восемнадцати: ни знака, ни пробела, ни переполнения
    private static func number(_ s: Substring) -> UInt64? {
        (1...18).contains(s.utf8.count) && s.utf8.allSatisfy { (0x30...0x39).contains($0) } ? UInt64(s) : nil
    }
    static func < (a: Self, b: Self) -> Bool {
        a.parts == b.parts ? a.build < b.build : a.parts.lexicographicallyPrecedes(b.parts)
    }
}

/// Почему не установлено
enum UpdateRefusal: String, Error {
    /// Файл верный, но заменить приложение здесь нельзя: чужая папка, образ диска, запрет системы
    case blocked
    /// Подпись, заверение, приложение или версия не те
    case alien
    case broken
}

/// Договор со службой: она вне песочницы и меняет приложение. Ответ — nil или `UpdateRefusal`.
/// Файл передаётся открытым: в папки приложения служба не заглядывает.
@objc protocol UpdateService {
    func install(_ image: FileHandle, answer: @escaping @Sendable (String?) -> Void)
}
#endif
