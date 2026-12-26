import Foundation

/// Полка главной или раздела: библиотеки, витрины, ряд студий или своя — сохранённый отбор.
enum HomeRow: Hashable, Sendable, Identifiable {
    case mine(Shelf), explore(ExploreShelf), brands([Brand]), sagas([Saga]), own(OwnRow)
    var id: String {
        switch self { case .mine(let s): "mine/\(s.id)"; case .explore(let s): "explore/\(s.id)"; case .brands: "brands"; case .sagas: "sagas"; case .own(let o): "own/\(o.shelf.id)" }
    }

    /// «Продолжить», что смотрят, студии, «Для вас», свои полки, а дальше полки витрины вперемежку с библиотечными.
    /// Порядок тот же, что в apps/web/app/utils/shelves.ts.
    static func mix(_ explore: Explore?, _ home: Home?, _ own: [OwnRow]? = nil) -> [HomeRow] {
        var wide = (explore?.shelves ?? []).filter { !$0.items.isEmpty }[...]
        let mine = (home?.shelves ?? []).filter { !$0.isEmpty }
        // «Для вас» и «Похоже на…» есть и там и там: про всё кино интереснее
        var rest = mine.filter { s in !s.isContinue && explore?.shelves.contains { $0.id == s.id || $0.title == s.title } != true }[...]
        if !wide.isEmpty { rest = (rest.filter { $0.id == "list" } + rest.filter { $0.id != "list" })[...] }
        var rows = mine.filter(\.isContinue).map(HomeRow.mine)
        if let first = wide.popFirst() { rows.append(.explore(first)) }
        if let b = explore?.brands, !b.isEmpty { rows.append(.brands(b)) }
        if let s = explore?.sagas, !s.isEmpty { rows.append(.sagas(s)) }
        if wide.first?.id == "for-you" { rows.append(.explore(wide.removeFirst())) }
        // Сезон короткий: пока он идёт, полка на виду
        if wide.first?.id == "season" { rows.append(.explore(wide.removeFirst())) }
        rows += (own ?? []).filter { !$0.isEmpty }.map(HomeRow.own)
        while !rest.isEmpty || !wide.isEmpty {
            if let s = rest.popFirst() { rows.append(.mine(s)) }
            if let s = wide.popFirst() { rows.append(.explore(s)) }
        }
        return rows
    }
}

/// Кадр витрины: обычно из всего кино, без него — из библиотеки.
enum Slide: Hashable, Sendable, Identifiable {
    case mine(Spotlight), wide(DiscoverItem)
    var id: String { switch self { case .mine(let s): s.id; case .wide(let d): d.key } }
    var card: TitleCard { switch self { case .mine(let s): s.card; case .wide(let d): TitleCard(d) } }

    static func all(_ explore: Explore?, _ home: Home?) -> [Slide] {
        if let s = explore?.spotlight, !s.isEmpty { return s.map(Slide.wide) }
        return (home?.spotlight ?? []).map(Slide.mine)
    }
}
