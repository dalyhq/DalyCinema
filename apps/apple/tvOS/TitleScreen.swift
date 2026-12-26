import SwiftUI

struct TitleScreen: View {
    var card: TitleCard?
    @Environment(AppModel.self) private var app
    @State private var model: TitleModel
    @State private var tracks = false
    @State private var plugins = PluginActions()
    @State private var below = false
    @FocusState private var top: Bool

    init(id: String, card: TitleCard?) {
        self.card = card
        _model = State(initialValue: TitleModel(id: id))
    }
    /// Тайтл витрины, которого на сервере нет: видно сразу, заводится тем временем
    init(_ d: DiscoverItem, releases: Bool) {
        card = TitleCard(d)
        let model = TitleModel(id: d.titleId ?? "", seed: d)
        model.wantsReleases = releases
        _model = State(initialValue: model)
    }

    var body: some View {
        Group {
            if let c = model.value?.card ?? card, model.detail.error == nil { content(c) } else {
                Loadable(loader: model.detail, retry: { Task { await model.load(app) } }) { _ in EmptyView() }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background { Backdrop(path: (model.value?.card ?? card)?.backdrop, dim: below ? 0.6 : 0) }
        .toolbar(.hidden, for: .tabBar)
        .task(id: app.version(of: model.id)) { await model.load(app) }
        .onChange(of: top) { below = !$1 }
        .fullScreenCover(isPresented: $tracks) { TrackSheet(model: model) }
        .plugins(plugins, model)
        .releases(model)
        .asking(model)
        .watchesRooms()
    }

    private func content(_ c: TitleCard) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 44) {
                hero(c).frame(height: 900, alignment: .bottomLeading).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, Metrics.pad).focusSection()
                if let d = model.value { sections(d) }
            }
            .padding(.bottom, 80)
        }
        .scrollClipDisabled()
        .ignoresSafeArea(edges: .horizontal)
    }

    private func hero(_ c: TitleCard) -> some View {
        let target = model.value?.rest.target
        return VStack(alignment: .leading, spacing: 18) {
            TitleHeading(card: c, size: 48, logo: CGSize(width: 760, height: 220)).frame(maxWidth: 1400, alignment: .leading)
            HStack(spacing: 14) {
                Text("\(Format.kind(c.kind, anime: c.anime)) · \(Format.meta(c, genres: 2))").font(.onest(15)).foregroundStyle(Color.text2)
                if let h = c.height, h >= 2160 { Badge(text: "4K") }
            }
            ScoreRow(model: model, card: c)
            if let o = c.overview { Overview(text: o).focused($top).frame(maxWidth: 1000, alignment: .leading) }
            HStack(spacing: 24) {
                if model.missing { MissingVideo(model: model) } else {
                    // Одна кнопка до и после ответа сервера: фокус остаётся на ней, меняется только подпись
                    Button { model.play(app) } label: {
                        HStack(spacing: 14) {
                            Image(systemName: "play.fill")
                            Text(target.map(Format.play) ?? L("Смотреть"))
                            if let target, target.state == .resume { Text(Format.left(target.leftMs)).opacity(0.72) }
                        }
                    }
                    .buttonStyle(PlayButtonStyle())
                }
                toggle(model.inList ? "checkmark" : "plus", model.inList ? L("В списке") : L("В список"), model.inList) { await model.toggleList(app) }
                ScoreButton(model: model, title: c.title)
                toggle(c.watched ? "checkmark.circle.fill" : "checkmark.circle", nil, c.watched, L("Просмотрено")) { await model.toggleWatched(app) }
                if app.me?.canDownload == true, model.value != nil, model.value?.follow == nil { toggle("binoculars", nil, false, L("Следить")) { model.wantsFollow = true } }
                if model.value?.available == true { JoinRoom(titleId: model.id) }
                if !plugins.items.isEmpty {
                    Menu { PluginMenuItems(actions: plugins) { await model.load(app) } } label: { Image(systemName: "ellipsis") }.buttonStyle(GhostButtonStyle()).accessibilityLabel(L("Ещё"))
                }
            }
            .focused($top)
            .padding(.top, 14)
            // Кнопка в строке стоит правее, и «вниз» от крайних её перескакивал бы
            TitleStatus(model: model).focused($top).frame(maxWidth: .infinity, alignment: .leading).focusSection()
            HStack(spacing: 24) {
                if let v = model.version, !v.audio.isEmpty {
                    Button { tracks = true } label: {
                        Label([model.audio.map(Format.audioName) ?? L("Озвучка"), model.subtitle.map(Format.subtitleName) ?? L("без субтитров"), v.label].joined(separator: " · "), systemImage: "captions.bubble")
                    }
                    .buttonStyle(GhostButtonStyle())
                    .accessibilityHint(L("Выбрать озвучку, субтитры и версию"))
                }
                if let target, target.recall != nil {
                    Button(L("Напомнить, что было")) { app.recalling = RecallAsk(id: target.titleId, title: c.title) }.buttonStyle(GhostButtonStyle())
                }
            }
            .focused($top)
            ScoreAsk(model: model).focused($top)
        }
        .foregroundStyle(Color.text1)
    }
    private func toggle(_ symbol: String, _ text: String?, _ on: Bool, _ label: String = "", _ run: @escaping () async -> Void) -> some View {
        Button { Task { await run() } } label: { HStack(spacing: 12) { Image(systemName: symbol); if let text { Text(text) } } }
            .buttonStyle(GhostButtonStyle()).accessibilityLabel(text ?? label).accessibilityAddTraits(on ? .isSelected : [])
    }

    @ViewBuilder private func sections(_ d: TitleDetail) -> some View {
        if !d.rest.seasons.isEmpty { episodes(d) }
        if d.rest.franchise.count > 1 || d.saga != nil { FranchiseShelf(items: d.rest.franchise, saga: d.saga) }
        if let s = model.similar.value, !s.isEmpty { VStack(alignment: .leading, spacing: 0) { ShelfHeader(title: L("Похожее")); ShelfRow { ForEach(s) { PosterCard(card: $0) } } } }
        let people = d.rest.cast + d.rest.crew
        if !people.isEmpty {
            VStack(alignment: .leading, spacing: 0) { ShelfHeader(title: L("Актёры и создатели")); ShelfRow { ForEach(Array(people.enumerated()), id: \.offset) { PersonView(person: $1) } } }
        }
        PluginSections(titleId: d.id)
    }

    private func episodes(_ d: TitleDetail) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            if d.rest.seasons.count > 1 {
                ScrollView(.horizontal) {
                    HStack(spacing: 20) {
                        ForEach(d.rest.seasons) { s in
                            Button { model.season = s.number } label: {
                                Text(Format.season(s)).foregroundStyle(s.number == model.season ? Color.amber : .text1)
                            }
                            .buttonStyle(TVRowPadded()).accessibilityAddTraits(s.number == model.season ? .isSelected : [])
                        }
                    }
                    .padding(.horizontal, Metrics.pad - 28).padding(.vertical, 12)
                }
                .scrollClipDisabled().focusSection()
            } else { ShelfHeader(title: L("Серии")) }
            VStack(alignment: .leading, spacing: 6) {
                DubLines(list: model.value?.dubs ?? [])
                TitleStatus(model: model, place: .episodes)
            }
            .padding(.horizontal, Metrics.pad).frame(maxWidth: .infinity, alignment: .leading).focusSection()
            if let list = model.season.flatMap({ model.episodes[$0] }) {
                let current = list.first { $0.id == d.rest.target?.episodeId }
                ScrollViewReader { proxy in
                    ShelfRow { ForEach(list) { e in EpisodeCard(episode: e, current: e.id == current?.id, startable: model.canStart(app, e), plugins: plugins.forEpisodes ? plugins : nil) { model.start(app, e) }.id(e.id) } }
                        .onAppear { if let current { proxy.scrollTo(current.id, anchor: .leading) } }
                }
            } else if let e = model.episodesError { Text(e).font(.onest(15)).foregroundStyle(Color.text3).padding(.horizontal, Metrics.pad) } else { ProgressView().frame(maxWidth: .infinity).padding(80) }
        }
        .onChange(of: model.season) { Task { await model.loadEpisodes(app) } }
    }
}

private struct TVRowPadded: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration) }
    private struct Face: View {
        let configuration: Configuration
        @Environment(\.isFocused) private var focused
        var body: some View {
            configuration.label.font(.onest(16, .semibold)).padding(.horizontal, 28).padding(.vertical, 14)
                .background(focused ? Color.fill3 : .clear, in: .rect(cornerRadius: 14)).scaleEffect(focused ? 1.05 : 1).animation(.easeOut(duration: 0.15), value: focused)
        }
    }
}

struct EpisodeCard: View {
    let episode: Episode
    let current: Bool
    /// Серии на сервере нет, но её можно найти
    var startable = false
    var plugins: PluginActions?
    let action: () -> Void
    @Environment(AppModel.self) private var app
    var body: some View {
        let hidden = app.hides(episode)
        MediaCard(image: episode.still, width: Metrics.still, aspect: 16 / 9, title: Format.heading(app.safe(episode)),
                  sub: [episode.durationMs.map(Format.runtime), !episode.available ? startable ? L("найти и смотреть") : L("ещё нет на сервере") : episode.watched ? L("просмотрено") : nil].compactMap(\.self).joined(separator: " · "),
                  veiled: hidden, action: { if episode.available || startable { action() } }) {
            ZStack {
                Color.black.opacity(episode.watched || !(episode.available || startable) ? 0.45 : 0)
                if current { Image(systemName: "play.fill").font(.system(size: 44)).foregroundStyle(.white).shadow(radius: 10) }
                if episode.watched { Image(systemName: "checkmark.circle.fill").foregroundStyle(.white).font(.system(size: 28)).padding(14).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing) }
                if episode.progress > 0 { ProgressLine(value: episode.progress).padding(16).frame(maxHeight: .infinity, alignment: .bottom) }
            }
        }
        .contextMenu {
            RevealButton(episode: episode)
            if let plugins { Button(L("Плагины…"), systemImage: "puzzlepiece.extension") { Task { await plugins.open(app, episode) } } }
        }
    }
}

struct TrackSheet: View {
    let model: TitleModel
    @Environment(AppModel.self) private var app
    var body: some View {
        HStack(alignment: .top, spacing: 60) {
            column([.audio])
            column([.subtitles])
            if (model.value?.rest.versions.count ?? 0) > 1 { column([.version]) }
        }
        .padding(80)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.ink1.ignoresSafeArea())
    }
    private func column(_ p: [TrackOptions.Part]) -> some View {
        ScrollView {
            TrackOptions(version: model.version, versions: model.value?.rest.versions ?? [], audioId: model.audio?.id, subtitleId: model.subtitle?.id, parts: p,
                         onAudio: { a in Task { await model.choose(app, audio: a) } }, onSubtitle: { s in Task { await model.choose(app, subtitle: s) } },
                         onVersion: { v in Task { await model.choose(app, version: v) } },
                         audioKept: model.audioKept, onKeepAudio: { model.keepAudio(app) })
        }
        .scrollClipDisabled().focusSection()
    }
}
