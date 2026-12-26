import SwiftUI

/// Подпись карточки: закрашенный микрофон — озвучка на сервере, контурный — пока только в раздачах.
extension DubMark {
    var note: Text { Text("\(Image(systemName: here ? "mic.fill" : "mic"))\(Format.nb)\(studio)") }
}

/// До какой серии дошли любимые студии.
struct DubLines: View {
    let list: [DubReach]
    var body: some View {
        if !list.isEmpty {
            VStack(alignment: .leading, spacing: 6 * Metrics.scale) {
                ForEach(list.prefix(3)) { d in
                    if let text = d.text {
                        HStack(alignment: .firstTextBaseline, spacing: 9 * Metrics.scale) {
                            Image(systemName: "mic").foregroundStyle(Color.text3).accessibilityHidden(true)
                            Text("\(Text(d.studio).fontWeight(.semibold).foregroundStyle(Color.text1))\(Format.nb)— \(text)")
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
            }
            .font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2)
        }
    }
}

/// В «Аниме»: вход к любимым студиям.
struct DubsButton: View {
    @Environment(\.open) private var open
    var body: some View {
        Button { open(.studios) } label: { Label(L("Озвучка"), systemImage: "mic") }.buttonStyle(GhostButtonStyle(compact: true))
            .accessibilityHint(L("Выбрать любимые студии"))
    }
}

/// Любимая студия понятна из просмотров: предложим отметить её. Отказ помнит сервер.
struct DubAsk: View {
    let mine: Loader<MyDubs>
    let studio: Studio
    @Environment(AppModel.self) private var app

    var body: some View {
        VStack(alignment: .leading, spacing: (Metrics.scale > 1 ? 18 : 2)) {
            Text(L("Вы\u{00A0}часто смотрите в\u{00A0}озвучке \(studio.name). Отмечать её и\u{00A0}сообщать о\u{00A0}новых сериях?"))
                .font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2).fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 20 * Metrics.scale) {
                Button(L("Отмечать")) { answer(true) }.buttonStyle(TextButtonStyle())
                Button(L("Не\u{00A0}нужно")) { answer(false) }.buttonStyle(TextButtonStyle(quiet: true))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, Metrics.pad)
        #if os(tvOS)
        .focusSection()
        #endif
    }

    private func answer(_ yes: Bool) {
        guard let now = app.me?.settings else { return }
        mine.mutate { $0.suggest = nil }
        Task {
            await app.updateSettings(JSONBody(yes ? ["audioStudios": .strings(now.audioStudios + [studio.id])] : ["dubsDeclined": .strings((now.dubsDeclined ?? []) + [studio.id])]))
        }
    }
}

/// Любимые студии по порядку: первая есть — её и включит плеер.
struct StudiosScreen: View {
    @Environment(AppModel.self) private var app
    @State private var all = Loader<[Studio]>()
    /// Отмеченное, пока сервер не ответил
    @State private var picked: [String]?
    private var mine: [String] { picked ?? app.me?.settings.audioStudios ?? [] }

    var body: some View {
        Loadable(loader: all, retry: { Task { await load() } }) { list in
            if list.isEmpty { MessageView(symbol: "mic", title: L("Студий пока нет"), text: L("Они появятся, когда на\u{00A0}сервере найдутся озвучки")) } else {
                Form {
                    Section { ForEach(list) { row($0) } } header: { Text(L("Первую отмеченную плеер включит раньше остальных")) }.quietRows()
                }
                .quietForm(L("Любимая озвучка"))
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.page)
        .task { await load() }
    }

    private func load() async { await all.load(app) { try await $0.get("/api/studios") } }
    private func row(_ s: Studio) -> some View {
        let at = mine.firstIndex(of: s.id)
        return Button { toggle(s.id) } label: {
            HStack {
                Text(s.name)
                Spacer()
                if let at {
                    if mine.count > 1 { Text(String(at + 1)).monospacedDigit().opacity(0.6) }
                    Image(systemName: "checkmark").fontWeight(.semibold)
                }
            }
            #if !os(tvOS)
            .foregroundStyle(Color.text1).contentShape(.rect)
            #endif
        }
        #if os(macOS)
        .buttonStyle(.plain)
        #elseif os(tvOS)
        .tint(.primary)
        #endif
        .accessibilityLabel(s.name).accessibilityValue(at.map { L("\($0 + 1)-я по порядку") } ?? "").accessibilityAddTraits(at == nil ? [] : .isSelected)
    }
    private func toggle(_ id: String) {
        let next = mine.contains(id) ? mine.filter { $0 != id } : mine + [id]
        picked = next
        Task {
            await app.updateSettings(JSONBody(["audioStudios": .strings(next)]))
            // Пока сохраняли, могли отметить ещё
            if picked == next { picked = nil }
        }
    }
}
