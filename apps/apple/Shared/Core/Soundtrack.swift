import Foundation

/// Саундтрек тайтла, найденный в DalyWave. Контракт — apps/web/app/api/types.ts.
struct Soundtrack: Codable, Hashable, Sendable {
    /// Ответ GET /api/titles/{id}/soundtrack: без DalyHub и без найденного альбома внутри пусто
    struct Answer: Codable, Sendable { var soundtrack: Soundtrack? }

    var id: String
    /// Плейлист, а не альбом
    var playlist: Bool?
    var title: String
    var artist: String?
    var year: Int?
    var trackCount: Int?
    var appUrl: String?
    var webUrl: String?

    // Адреса собрал другой сервер: открываем только приложение DalyWave и обычную страницу
    var app: URL? { link(appUrl, ["dalywave"]) }
    var web: URL? { link(webUrl, ["https", "http"]) }
    private func link(_ s: String?, _ schemes: [String]) -> URL? {
        s.flatMap(URL.init(string:)).flatMap { u in u.scheme.map { schemes.contains($0.lowercased()) } == true && u.host() != nil ? u : nil }
    }
    /// Какой альбом откроется
    var name: String { [title, artist].compactMap(\.self).joined(separator: " — ") }
}
