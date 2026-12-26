#if SELF_UPDATE
import Foundation

/// Файл приложения на сервере (`GET /api/apps`).
struct AppFile: Codable, Equatable, Sendable {
    var platform: String
    var version: String
    var build: String
    var sizeBytes: Int64
    var file: String
    var minOs: String?
    /// Прежний сервер её не присылает
    var sha256: String?
}
struct AppFiles: Decodable, Sendable { var apps: [AppFile] }

/// Что новее и когда спрашивать. `signature` из ответа не нужна: подпись Apple в самом файле строже.
enum UpdateRules {
    static let every: TimeInterval = 6 * 3600
    /// Больше приложение не бывает: чужой сервер не займёт весь диск
    static let limit: Int64 = 1 << 30

    /// Новее своей и подходит этой системе; из нескольких — самая новая
    static func pick(_ all: [AppFile], own: AppVersion, system: String) -> AppFile? {
        all.compactMap { f in AppVersion(f.version, f.build).map { (f, $0) } }
            .filter { f, v in f.platform == "macos" && v > own && (1...limit).contains(f.sizeBytes) && isName(f.file) && fits(f.minOs, system) }
            .max { $0.1 < $1.1 }?.0
    }
    /// Имя уходит в адрес: без папок и хитростей
    static func isName(_ s: String) -> Bool { s.wholeMatch(of: /[A-Za-z0-9][A-Za-z0-9._-]{0,200}/) != nil }
    /// Непонятное «от какой системы» не мешает: установка сверится с самим приложением
    static func fits(_ least: String?, _ system: String) -> Bool {
        guard let least, let a = AppVersion(least, "0"), let b = AppVersion(system, "0") else { return true }
        return a <= b
    }

    /// Сколько ждать до следующего вопроса. Часы перевели назад — прежняя отметка не считается
    static func wait(since last: Date?, now: Date) -> TimeInterval {
        guard let last, last <= now else { return 0 }
        return max(0, every - now.timeIntervalSince(last))
    }
}
#endif
