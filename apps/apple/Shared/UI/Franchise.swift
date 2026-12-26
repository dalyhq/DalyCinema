import SwiftUI

/// Порядок просмотра франшизы.
struct FranchiseShelf: View {
    let items: [FranchiseItem]
    var saga: SagaRef?
    @Environment(\.open) private var open
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ShelfHeader(title: L("Порядок просмотра"), all: items.isEmpty ? nil : saga.map { s in { open(.saga(s.id, name: s.name)) } })
            ShelfRow {
                ForEach(Array(items.enumerated()), id: \.element.id) { i, f in
                    MediaCard(image: f.backdrop, width: Metrics.still * 0.9, aspect: 16 / 9, title: f.title,
                              sub: [f.year.map(String.init), f.relation, f.current ? L("вы здесь") : f.watched ? L("просмотрено") : f.available ? nil : L("нет на сервере")].compactMap(\.self).joined(separator: " · "),
                              action: { if !f.current, f.available { open(.title(f.titleId)) } }) {
                        ZStack(alignment: .bottomLeading) {
                            LinearGradient(colors: [.black.opacity(0.7), .clear], startPoint: .bottom, endPoint: .center)
                            Text(String(i + 1)).font(.onestFixed(40, .bold)).foregroundStyle(f.current ? Color.amber : .white).padding(.horizontal, 12 * Metrics.scale).padding(.bottom, 2)
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                    }
                }
                if let saga, all {
                    Button { open(.saga(saga.id, name: saga.name)) } label: {
                        Text(L("Вся сага")).font(.onest(15, .semibold)).foregroundStyle(Color.text1)
                            .frame(width: Metrics.still * 0.9, height: Metrics.still * 0.9 * 9 / 16).background(Color.ink3)
                        #if !os(tvOS)
                            .clipShape(.rect(cornerRadius: Metrics.radius))
                        #endif
                    }
                    #if os(tvOS)
                    .buttonStyle(.card)
                    #else
                    .buttonStyle(PlainPress())
                    #endif
                    .accessibilityLabel(L("Вся сага: \(saga.name)"))
                }
            }
        }
    }
    /// Заголовок пультом не нажать, а без других частей на сервере ссылка была бы над пустотой
    private var all: Bool {
        #if os(tvOS)
        true
        #else
        items.isEmpty
        #endif
    }
}
