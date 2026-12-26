import SwiftUI

extension CatalogFields {
    static func explore(_ api: APIClient, _ scope: Scope, kinds: Bool) async throws -> CatalogFields {
        let section = ["section": scope.rawValue] as [String: String?], anime = api.features?.anime ?? true
        do { return CatalogFields(try await api.get("/api/explore/filters", section), scope, kinds: kinds, anime: anime) } catch let e as APIError where e.isNotFound {
            return CatalogFields(ExploreFields(genres: try await api.get("/api/explore/genres", section), countries: [], status: false), scope, kinds: kinds, anime: anime)
        }
    }
    static func library(_ api: APIClient, _ scope: Scope, base: String) async throws -> CatalogFields {
        do { return CatalogFields(try await api.get("/api/titles/facets?\(base)"), scope) } catch let e as APIError where e.isNotFound {
            let genres: [Genre] = try await api.get("/api/genres?\(base)")
            return CatalogFields(Facets(genres: genres.map { .init(value: $0.name, name: $0.name) }, countries: [], audioLangs: []), scope)
        }
    }
}

/// Фильтры над сеткой: частое — строкой, остальное — в листе «Фильтры», выбранное — метками, которые снимаются нажатием.
struct FilterHead: View {
    @Binding var filter: CatalogFilter
    let fields: CatalogFields
    let sorts: [(String, String)]
    /// Порядок, который действует, пока другой не выбран
    let usual: String
    let found: Found?
    /// Раздел, где отбор можно оставить полкой
    var section: Scope?
    var shelf: OwnShelf?
    @Binding var choosing: Bool
    @Environment(AppModel.self) private var app

    var body: some View {
        let chips = filter.chips(fields)
        VStack(alignment: .leading, spacing: (Metrics.scale > 1 ? 18 : 2)) {
            #if os(tvOS)
            FilterBar {
                kindMenu; genreMenu; yearMenu
                if !app.shelves.old {
                    FilterMenu(name: L("Оценка"), any: L("Любая оценка"), options: CatalogFields.ratings.map { ($0, L("Оценка от\u{00A0}\($0)")) }, value: $filter.minRating)
                    FilterMenu(name: L("Длина"), any: L("Любая длина"), options: options(fields.lengths), value: $filter.length)
                    if fields.status { FilterMenu(name: L("Выход"), any: L("Выходит или\u{00A0}завершён"), options: options(CatalogFields.statuses), value: $filter.status) }
                }
                FilterMenu(name: L("Порядок"), any: usual, options: sorts, value: sort, quiet: true)
                if !chips.isEmpty { Button(L("Сбросить")) { filter = filter.cleared }.buttonStyle(GhostButtonStyle(compact: true)) }
            }
            // Выбранное на виду в самих меню; строкой — то, чего пультом не выбрать
            if !chips.isEmpty {
                Text(([found?.name] + chips.map(\.name)).compactMap(\.self).joined(separator: " · ")).font(.onest(14)).foregroundStyle(Color.text3).lineLimit(1).padding(.horizontal, Metrics.pad)
            }
            #else
            // Один ряд: выбранное — метками, а пока не выбрано — быстрые меню на их месте
            FilterBar {
                if !app.shelves.old {
                    Button { choosing = true } label: {
                        HStack(spacing: 7) {
                            Image(systemName: "slider.horizontal.3").imageScale(.small)
                            if chips.isEmpty { Text(L("Фильтры")) } else { Text(String(chips.count)).monospacedDigit() }
                        }
                        .chip()
                    }
                    .buttonStyle(PlainPress()).accessibilityLabel(L("Фильтры")).accessibilityValue(chips.isEmpty ? "" : L("выбрано \(chips.count)"))
                }
                ForEach(chips) { c in
                    Button { filter = c.without } label: { HStack(spacing: 6) { Text(c.name); Image(systemName: "xmark").imageScale(.small).opacity(0.5) }.chip(on: true) }
                        .buttonStyle(PlainPress()).accessibilityLabel(L("Убрать: \(c.name)"))
                }
                if filter.kind == nil { kindMenu }
                if filter.genres.isEmpty { genreMenu }
                if filter.years == nil { yearMenu }
                if !chips.isEmpty { Button(L("Сбросить")) { filter = filter.cleared }.buttonStyle(TextButtonStyle(quiet: true)).padding(.leading, 4) }
            }
            HStack(spacing: 6) {
                if let n = found?.name { Text("\(n) ·").foregroundStyle(Color.text3) }
                Menu { Picker(L("Порядок"), selection: sort) { Text(usual).tag(String?.none); ForEach(sorts, id: \.0) { Text($0.1).tag(String?.some($0.0)) } } } label: {
                    HStack(spacing: 5) { Text(sorts.first { $0.0 == filter.sort }?.1 ?? usual); Image(systemName: "chevron.down").imageScale(.small).foregroundStyle(Color.text3) }
                        .foregroundStyle(Color.text2).frame(minHeight: 44).contentShape(.rect)
                }
                .menuStyleQuiet().accessibilityLabel(L("Порядок")).accessibilityValue(sorts.first { $0.0 == filter.sort }?.1 ?? usual)
                Spacer(minLength: 0)
                if !chips.isEmpty, let section, app.shelves.list != nil { SaveShelf(section: section, filter: filter, name: filter.title(fields), opened: shelf?.id) }
            }
            .font(.onest(14, relativeTo: .subheadline)).lineLimit(1).padding(.horizontal, Metrics.pad)
            #endif
        }
        .task(id: app.revision) { await app.shelves.refresh(app) }
        #if !os(tvOS)
        .sheet(isPresented: $choosing) { FilterSheet(filter: $filter, fields: fields, found: found) }
        #endif
    }

    @ViewBuilder private var kindMenu: some View {
        if !fields.kinds.isEmpty { FilterMenu(name: L("Тип"), any: Metrics.scale > 1 ? L("Фильмы и\u{00A0}сериалы") : L("Тип"), options: options(fields.kinds), value: $filter.kind) }
    }
    private var genreMenu: some View {
        FilterMenu(name: L("Жанр"), any: Metrics.scale > 1 ? L("Все жанры") : L("Жанр"), options: options(fields.genres), value: genre, label: filter.genres.count > 1 ? L("Жанры: \(filter.genres.count)") : nil)
    }
    private var yearMenu: some View { FilterMenu(name: L("Год"), any: Metrics.scale > 1 ? L("Любой год") : L("Год"), options: spans.map { ($0, Format.years($0)) }, value: $filter.years) }
    /// Порядок — не фильтр: «Сбросить» его не трогает
    private var sort: Binding<String?> { Binding { filter.sort } set: { (filter.sort, filter.order) = ($0, nil) } }

    private func options(_ all: [CatalogFields.Choice]) -> [(String, String)] { all.map { ($0.value, $0.name) } }
    /// Снаружи жанр один; несколько и «кроме» — в листе
    private var genre: Binding<String?> {
        Binding { filter.genres.count == 1 ? filter.genres[0] : nil } set: { v in
            filter.genres = v.map { [$0] } ?? []
            filter.without.removeAll { $0 == v }
        }
    }
    private var spans: [CatalogFilter.Years] {
        let all = CatalogFilter.spans(single: app.shelves.old)
        return all + (filter.years.map { all.contains($0) ? [] : [$0] } ?? [])
    }
}

#if !os(tvOS)
extension View {
    /// Метка каталога: выбранная — светлая с тёмным текстом.
    func chip(on: Bool = false) -> some View {
        font(.onest(14, .medium, relativeTo: .subheadline)).foregroundStyle(on ? Color.black : .text1).lineLimit(1).fixedSize()
            .padding(.horizontal, 14).frame(minHeight: 36).background(on ? Color.text1 : .fill1, in: .capsule).frame(minHeight: 44).contentShape(.capsule)
    }
}
#endif
