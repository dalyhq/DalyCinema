import SwiftUI

/// Все фильтры каталога. Чего провайдер не умеет, того здесь нет; сетка под листом меняется сразу.
struct FilterSheet: View {
    @Binding var filter: CatalogFilter
    let fields: CatalogFields
    let found: Found?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Panel(title: L("Фильтры")) {
            VStack(alignment: .leading, spacing: 26) {
                if !fields.kinds.isEmpty { group(L("Тип")) { one(fields.kinds, $filter.kind) } }
                if !fields.genres.isEmpty {
                    group(L("Жанры")) {
                        Wrap(spacing: 8, line: 0) { ForEach(fields.genres, id: \.self) { g in PickChip(text: g.name, on: filter.genres.contains(g.value)) { filter.toggle(genre: g.value) } } }
                        many(L("Кроме"), L("Кроме жанров"), fields.genres, filter.without) { filter.toggle(without: $0) }
                    }
                }
                group(L("Годы")) {
                    HStack(spacing: 10) {
                        year(L("С"), \.from)
                        Text("—").foregroundStyle(Color.text3).accessibilityHidden(true)
                        year(L("По"), \.to)
                    }
                }
                group(L("Оценка не\u{00A0}ниже")) { one(CatalogFields.ratings.map { .init(value: $0, name: $0) }, $filter.minRating) }
                group(fields.episodes ? L("Длина серии") : L("Длина")) { one(fields.lengths, $filter.length) }
                if fields.status { group(L("Выход")) { one(CatalogFields.statuses, $filter.status) } }
                if !fields.countries.isEmpty {
                    group(L("Страна")) {
                        FilterMenu(name: L("Страна"), any: L("Любая страна"), options: fields.countries.map { ($0.value, $0.name) },
                                   value: Binding { filter.countries.first } set: { filter.countries = $0.map { [$0] } ?? [] }).menuStyleQuiet()
                    }
                }
                if fields.dubbed {
                    group(L("Озвучка")) {
                        Wrap(spacing: 8, line: 0) { PickChip(text: L("Есть озвучка"), on: filter.dubbed) { filter.dubbed.toggle() } }
                        if !fields.langs.isEmpty { many(L("Язык озвучки"), L("Язык озвучки"), fields.langs, filter.langs) { CatalogFilter.toggle(&filter.langs, $0) } }
                    }
                }
                group(L("Просмотренное")) { Wrap(spacing: 8, line: 0) { PickChip(text: L("Не\u{00A0}начинали"), on: filter.unseen) { filter.unseen.toggle() } } }
            }
        }
        .pinned(spacing: 0) {
            HStack(spacing: 14) {
                Button(found?.show ?? L("Показать")) { dismiss() }.buttonStyle(PlayButtonStyle(wide: true))
                if !filter.isEmpty { Button(L("Сбросить")) { filter = filter.cleared }.buttonStyle(TextButtonStyle(quiet: true)) }
            }
            .padding(.horizontal, 20).padding(.vertical, 12).background(Color.ink1)
        }
        .presentationDetents([.large])
    }

    private func group(_ name: String, @ViewBuilder _ content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(name).font(.onest(15, .semibold)).foregroundStyle(Color.text1).accessibilityAddTraits(.isHeader)
            content()
        }
    }
    /// Одно из нескольких: повторное нажатие снимает
    private func one(_ all: [CatalogFields.Choice], _ value: Binding<String?>) -> some View {
        Wrap(spacing: 8, line: 0) { ForEach(all, id: \.self) { c in PickChip(text: c.name, on: value.wrappedValue == c.value) { value.wrappedValue = value.wrappedValue == c.value ? nil : c.value } } }
    }
    private func many(_ name: String, _ empty: String, _ all: [CatalogFields.Choice], _ on: [String], _ toggle: @escaping (String) -> Void) -> some View {
        let picked = all.filter { on.contains($0.value) }.map(\.name)
        return Menu {
            ForEach(all, id: \.self) { c in Toggle(c.name, isOn: Binding { on.contains(c.value) } set: { _ in toggle(c.value) }) }
        } label: { FilterLabel(text: picked.isEmpty ? empty : "\(name): \(picked.joined(separator: ", "))", active: !picked.isEmpty) }
        #if os(iOS) || os(visionOS)
            .menuActionDismissBehavior(.disabled)
        #endif
            .menuStyleQuiet().accessibilityLabel(empty).accessibilityValue(picked.joined(separator: ", "))
    }

    private var now: Int { Calendar.current.component(.year, from: .now) }
    private func year(_ name: String, _ key: WritableKeyPath<CatalogFilter.Years, Int?>) -> some View {
        FilterMenu(name: name, any: key == \.from ? L("С\u{00A0}любого") : L("По\u{00A0}любой"), options: (1900...now).reversed().map { ($0, String($0)) }, value: Binding { filter.years?[keyPath: key] } set: { v in
            var y = filter.years ?? .init()
            y[keyPath: key] = v
            // Края не перекрещиваются: второй идёт за первым
            if let a = y.from, let b = y.to, a > b { if key == \.from { y.to = a } else { y.from = b } }
            filter.years = y == .init() ? nil : y
        }).menuStyleQuiet()
    }
}

struct PickChip: View {
    let text: String
    let on: Bool
    let action: () -> Void
    var body: some View {
        Button(action: action) {
            Text(text).chip(on: on)
        }
        .buttonStyle(PlainPress()).accessibilityAddTraits(on ? .isSelected : [])
    }
}
