import SwiftUI

/// «Напомнить, что было»: по какому тайтлу.
struct RecallAsk: Hashable, Identifiable {
    var id: String
    var title: String
}

/// Под кнопкой просмотра: какая серия и «Напомнить, что было». После долгого перерыва — ещё и как давно это было.
struct NowLine: View {
    let target: PlayTarget
    let title: String
    @Environment(AppModel.self) private var app
    var body: some View {
        let long = target.recall.map { Format.longAgo($0) } ?? false
        let name = target.state != .rewatch && !app.hides(target) ? target.episodeTitle.map { L("«\($0)»") } : nil
        let words = long ? target.recall.map { Format.lastSeen($0) } : name
        if words != nil || target.recall != nil {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 14 * Metrics.scale) { note(words); button }
                VStack(alignment: .leading, spacing: 0) { note(words); button }
            }
        }
    }
    @ViewBuilder private func note(_ text: String?) -> some View {
        if let text { Text(text).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2).lineLimit(1) }
    }
    @ViewBuilder private var button: some View {
        if target.recall != nil {
            Button(L("Напомнить, что было")) { app.recalling = RecallAsk(id: target.titleId, title: title) }.buttonStyle(TextButtonStyle()).fixedSize()
        }
    }
}

/// То же в меню карточки.
struct RecallMenuButton: View {
    let target: PlayTarget?
    let title: String
    @Environment(AppModel.self) private var app
    var body: some View {
        if let target, target.recall != nil {
            Button(L("Напомнить, что было"), systemImage: "clock.arrow.circlepath") { app.recalling = RecallAsk(id: target.titleId, title: title) }
        }
    }
}

extension View {
    /// Окно одно на всё приложение: его открывают и страница тайтла, и меню карточки
    func recalling() -> some View { modifier(RecallHost()) }
}

private struct RecallHost: ViewModifier {
    @Environment(AppModel.self) private var app
    /// Плеер открывается, когда окно закрылось: два окна сразу система не покажет
    @State private var next: PlaybackRequest?
    func body(content: Content) -> some View {
        let ask = Binding { app.recalling } set: { app.recalling = $0 }
        let play = { (id: String, episode: String?) in next = PlaybackRequest(titleId: id, episodeId: episode); app.recalling = nil }
        let closed = { if let next { app.play(next) }; next = nil }
        #if os(tvOS)
        content.fullScreenCover(item: ask, onDismiss: closed) { RecallScreen(ask: $0, play: play) }
        #else
        content.sheet(item: ask, onDismiss: closed) { RecallScreen(ask: $0, play: play) }
        #endif
    }
}

private struct RecallScreen: View {
    let ask: RecallAsk
    let play: (String, String?) -> Void
    @Environment(AppModel.self) private var app
    @State private var recall = Loader<Recall>()

    var body: some View {
        Panel(title: ask.title, full: true) {
            Loadable(loader: recall, retry: { Task { await load() } }) { r in
                #if os(tvOS)
                HStack(alignment: .top, spacing: 60) {
                    VStack(alignment: .leading, spacing: 28) { place(r); last(r) }.frame(width: 660, alignment: .leading).focusSection()
                    earlier(r).frame(maxWidth: .infinity, alignment: .leading).focusSection()
                }
                #else
                VStack(alignment: .leading, spacing: 20) { place(r); last(r); earlier(r) }
                #endif
            }
            .frame(maxWidth: .infinity)
        }
        .task { await load() }
    }
    private func load() async { await recall.load(app) { [ask] in try await $0.get("/api/titles/\(ask.id)/recall") } }

    /// Где остановились и чем продолжить. О том, что дальше, — только номер серии
    private func place(_ r: Recall) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Text(Format.stopped(r.target)).font(.onest(17, .semibold, relativeTo: .headline)).foregroundStyle(Color.text1)
                let note = [r.target.episodeTitle.map { L("«\($0)»") }, r.target.recall.map { Format.lastSeen($0) }].compactMap(\.self).joined(separator: " · ")
                if !note.isEmpty { Text(note).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2) }
            }
            .fixedSize(horizontal: false, vertical: true)
            Button { play(ask.id, r.target.episodeId) } label: {
                HStack(spacing: 10) {
                    Image(systemName: "play.fill")
                    Text(Format.play(r.target))
                    if r.target.state == .resume { Text(Format.left(r.target.leftMs)).fontWeight(.medium).opacity(0.72) }
                }
            }
            .buttonStyle(PlayButtonStyle(wide: true))
        }
    }
    @ViewBuilder private func last(_ r: Recall) -> some View {
        if let e = r.episodes.first {
            VStack(alignment: .leading, spacing: 12 * Metrics.scale) {
                Color.ink2.aspectRatio(16 / 9, contentMode: .fit)
                    .overlay { GeometryReader { g in RemoteImage(path: e.still, width: g.size.width).frame(width: g.size.width, height: g.size.height) } }
                    .clipShape(.rect(cornerRadius: Metrics.radius)).accessibilityHidden(true)
                    // На телевизоре всё умещается без прокрутки
                    .frame(maxWidth: Metrics.scale > 1 ? 440 : .infinity)
                name(e, size: 18)
                if let o = e.overview { Overview(text: o, size: 15, lines: Metrics.scale > 1 ? 5 : 12) }
                if e.available {
                    Button { play(ask.id, e.id) } label: { Label(L("Пересмотреть серию"), systemImage: "arrow.counterclockwise") }.buttonStyle(TextButtonStyle(quiet: true))
                }
            }
        }
    }
    @ViewBuilder private func earlier(_ r: Recall) -> some View {
        if r.episodes.count > 1 {
            VStack(alignment: .leading, spacing: 18 * Metrics.scale) {
                Text(L("До этого")).font(.onest(15, .semibold, relativeTo: .headline)).foregroundStyle(Color.text1).accessibilityAddTraits(.isHeader)
                ForEach(r.episodes.dropFirst()) { e in
                    HStack(alignment: .top, spacing: 14 * Metrics.scale) {
                        let side: CGFloat = Metrics.scale > 1 ? 180 : 116
                        RemoteImage(path: e.still, width: side).frame(width: side, height: side * 9 / 16).clipShape(.rect(cornerRadius: Metrics.radius)).accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 4) {
                            name(e, size: 15)
                            if let o = e.overview {
                                #if os(tvOS)
                                Text(o).font(.onest(14)).foregroundStyle(Color.text2).lineLimit(4)
                                #else
                                Overview(text: o, size: 14, lines: 3)
                                #endif
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }
        }
    }
    private func name(_ e: Episode, size: CGFloat) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(L("\(e.season) сезон, \(e.number) серия")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
            if let t = e.title { Text(t).font(.onest(size, .semibold)).foregroundStyle(Color.text1) }
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}
