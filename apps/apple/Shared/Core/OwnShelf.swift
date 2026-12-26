import Foundation

/// Своя полка: сохранённый отбор. Наполняется при каждом показе, поэтому новое подходящее появляется само.
struct OwnShelf: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var title: String
    var section: Scope
    var source: CatalogFilter.Source
    var query: String
    /// Показывать и на главной
    var home: Bool
    var filter: CatalogFilter { CatalogFilter(source, query) }
}

struct OwnRow: Decodable, Hashable, Sendable {
    enum Items: Hashable, Sendable { case titles([TitleCard]), wide([DiscoverItem]) }
    var shelf: OwnShelf
    var items: Items
    var more: Bool
    var isEmpty: Bool { switch items { case .titles(let t): t.isEmpty; case .wide(let d): d.isEmpty } }

    private enum Key: CodingKey { case shelf, items, more }
    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        shelf = try c.decode(OwnShelf.self, forKey: .shelf)
        items = try shelf.source == .server ? .titles(c.decode([TitleCard].self, forKey: .items)) : .wide(c.decode([DiscoverItem].self, forKey: .items))
        more = try c.decode(Bool.self, forKey: .more)
    }
    /// Без своих полок страница остаётся целой: ни старый сервер, ни сбой её не держат
    static func fetch(_ api: APIClient, on: String) async throws -> [OwnRow] {
        do { return try await api.get("/api/shelves/rows", ["on": on]) } catch let e as CancellationError { throw e } catch APIError.unauthorized { throw APIError.unauthorized } catch { return [] }
    }
}
