import SwiftUI

struct TitleScreen: View {
    var card: TitleCard?
    @Environment(AppModel.self) private var app
    @Environment(\.openURL) private var openURL
    @State private var model: TitleModel
    @State private var tracks = false
    @State private var plugins = PluginActions()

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
        .background(Color.page)
        .task(id: app.version(of: model.id)) { await model.load(app) }
        .task(id: model.value?.id) { await model.loadSoundtrack(app) }
        #if os(iOS) || os(visionOS)
        .toolbarBackground(.hidden, for: .navigationBar)
        .navigationBarTitleDisplayMode(.inline)
        #else
        .navigationTitle(model.value?.card.title ?? card?.title ?? "")
        #endif
        .sheet(isPresented: $tracks) { TrackSheet(model: model) }
        .plugins(plugins, model)
        .releases(model)
        .asking(model)
        .watchesRooms()
    }

    private func content(_ c: TitleCard) -> some View {
        GeometryReader { g in
            let compact = g.size.width < 600
            let full = g.size.height + g.safeAreaInsets.top
            // Телефон на боку: кнопка просмотра должна попасть на первый экран
            let low = full < 460
            ScrollView {
                VStack(alignment: .leading, spacing: 40) {
                    if compact {
                        VStack(alignment: .leading, spacing: 0) {
                            Hero(card: c, height: min(full * 0.56, g.size.width * 1.2), width: g.fullWidth, edges: g.safeAreaInsets) { heading(c, size: 36, logo: .title(compact: true, low: false, width: g.size.width)) }
                                .padding(.leading, -g.safeAreaInsets.leading).padding(.trailing, -g.safeAreaInsets.trailing)
                            actions(c, compact: true).padding(.horizontal, Metrics.pad)
                        }
                    } else {
                        Hero(card: c, height: low ? full : max(560, full * 0.84), width: g.fullWidth, edges: g.safeAreaInsets) {
                            VStack(alignment: .leading, spacing: 4) { heading(c, size: low ? 38 : 58, logo: .title(compact: false, low: low, width: g.size.width)); actions(c, compact: false, low: low).frame(maxWidth: 680, alignment: .leading) }
                        }
                        .padding(.leading, -g.safeAreaInsets.leading).padding(.trailing, -g.safeAreaInsets.trailing)
                    }
                    if let d = model.value { sections(d, compact: compact) } else { ProgressView().frame(maxWidth: .infinity).padding(40) }
                }
                .padding(.bottom, 48)
            }
            .cleanTop()
            .ignoresSafeArea(edges: .top)
        }
    }

    // MARK: Верх

    private func heading(_ c: TitleCard, size: CGFloat, logo: CGSize) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            TitleHeading(card: c, size: size, logo: logo)
            // Не помещается в строку — остаётся один жанр
            ViewThatFits(in: .horizontal) { facts(c, 2); facts(c, 1); facts(c, 0) }.font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2)
            ScoreRow(model: model, card: c)
        }
        .foregroundStyle(Color.text1)
        .frame(maxWidth: 760, alignment: .leading)
    }

    private func facts(_ c: TitleCard, _ genres: Int) -> some View {
        Text([Format.kind(c.kind, anime: c.anime), Format.meta(c, genres: genres), (c.height ?? 0) >= 2160 ? "4K" : nil].compactMap { $0 as String? }.joined(separator: " · ")).lineLimit(1)
    }

    private func actions(_ c: TitleCard, compact: Bool, low: Bool = false) -> some View {
        VStack(alignment: .leading, spacing: compact ? 10 : 16) {
            if compact {
                play(wide: true)
                HStack(spacing: 0) { row(c, true) }
                about(c, 14, 3)
            } else {
                // Телефон на боку: кнопка раньше описания, иначе она уходит под нижний край
                if !low { about(c, 16, 3) }
                // Раскрытый Duo стоймя, узкое окно: ряд не помещается — на кнопке остаётся только серия
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 10) { play(wide: false).fixedSize(); row(c, false) }
                    HStack(spacing: 10) { play(wide: false, brief: true).fixedSize(); row(c, false) }
                }
                if low { about(c, 14, 2) }
            }
            if model.value?.available == true { JoinRoom(titleId: model.id, wide: compact) }
            TitleStatus(model: model)
            // Пустые строки места не занимают: промежутки только между показанным
            VStack(alignment: .leading, spacing: 0) {
                ScoreAsk(model: model)
                now(c)
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 28) { sound }
                    VStack(alignment: .leading, spacing: 0) { sound }
                }
            }
        }
        .padding(.top, compact ? 16 : 8)
    }

    @ViewBuilder private func play(wide: Bool, brief: Bool = false) -> some View {
        if model.missing { MissingVideo(model: model, wide: wide) } else {
            let target = model.value?.rest.target
            Button { model.play(app) } label: {
                HStack(spacing: 10) {
                    Image(systemName: "play.fill")
                    Text(target.map(Format.play) ?? L("Смотреть"))
                    if !brief, let target, target.state == .resume { Text(Format.left(target.leftMs)).fontWeight(.medium).opacity(0.72) }
                }
            }
            .buttonStyle(PlayButtonStyle(wide: wide)).disabled(model.value == nil)
        }
    }
    @ViewBuilder private func now(_ c: TitleCard) -> some View {
        if let t = model.value?.rest.target { NowLine(target: t, title: c.title) }
    }
    @ViewBuilder private func row(_ c: TitleCard, _ compact: Bool) -> some View {
        RowAction(symbol: model.inList ? "checkmark" : "plus", text: model.inList ? L("В списке") : L("В список"), on: model.inList, compact: compact) { Task { await model.toggleList(app) } }
        RowAction(symbol: c.watched ? "checkmark.circle.fill" : "checkmark.circle", text: L("Просмотрено"), on: c.watched, compact: compact) { Task { await model.toggleWatched(app) } }
        if app.me?.offline == true, model.value?.available == true { DownloadAction(model: model, card: c, compact: compact) }
        ScoreButton(model: model, title: c.title, compact: compact)
        more(c, compact)
    }
    @ViewBuilder private func about(_ c: TitleCard, _ size: CGFloat, _ lines: Int) -> some View {
        if let o = c.overview { Overview(text: o, size: size, lines: lines).frame(maxWidth: 620, alignment: .leading) }
    }

    /// Остальное — под «Ещё»: на странице только частое
    private func more(_ c: TitleCard, _ compact: Bool) -> some View {
        Menu {
            if model.value?.available == true {
                Button(L("Смотреть вместе"), systemImage: "person.2") { Task { await app.openRoom(model.id, episode: model.value?.rest.target?.episodeId) } }
            }
            Button(L("Посоветовать другу…"), systemImage: "paperplane") { app.advising = c }
            Button(L("В\u{00A0}подборку…"), systemImage: "rectangle.stack.badge.plus") { app.collecting = c }
            if app.me?.canDownload == true { Button(model.value?.follow == nil ? L("Следить…") : L("Слежение…"), systemImage: "binoculars") { model.wantsFollow = true } }
            PluginMenuItems(actions: plugins) { await model.load(app) }
        } label: { RowActionLabel(symbol: "ellipsis", text: L("Ещё"), compact: compact) }
            .menuStyleQuiet().tint(.text1).disabled(model.value == nil).accessibilityLabel(L("Ещё")).help(L("Ещё"))
    }

    @ViewBuilder private var sound: some View {
        if let v = model.version, !v.audio.isEmpty { prefs(v) }
        if let s = model.soundtrack, s.app != nil || s.web != nil { soundtrack(s) }
    }
    /// Саундтрек в DalyWave: такая же тихая строка
    private func soundtrack(_ s: Soundtrack) -> some View {
        Button { listen(s) } label: {
            HStack(spacing: 8) {
                Image(systemName: "music.note").foregroundStyle(Color.text3)
                Text(L("Саундтрек в\u{00A0}DalyWave")).lineLimit(1)
                Image(systemName: "arrow.up.right").imageScale(.small).foregroundStyle(Color.text3)
            }
            .font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2).frame(minHeight: 44).contentShape(.rect)
        }
        .buttonStyle(PlainPress()).help(s.name)
        .accessibilityLabel(L("Саундтрек в\u{00A0}DalyWave")).accessibilityValue(s.name)
    }
    /// Приложение DalyWave, а если его нет — страница в браузере
    private func listen(_ s: Soundtrack) {
        let page = { if let web = s.web { openURL(web) } }
        guard let link = s.app else { return page() }
        #if os(macOS)
        // Ссылку без хозяина Mac встретил бы своим окном «Нет приложения»
        if NSWorkspace.shared.urlForApplication(toOpen: link) == nil { return page() }
        #endif
        openURL(link) { opened in if !opened { page() } }
    }

    /// Озвучка, субтитры и версия: одна строка без рамки
    private func prefs(_ v: Version) -> some View {
        let parts = [model.audio.map(Format.audioName) ?? L("Озвучка"), model.subtitle.map { L("субтитры: \(Format.subtitleName($0).lowercased())") } ?? L("без субтитров"), v.label]
        return Button { tracks = true } label: {
            HStack(spacing: 8) {
                Image(systemName: "captions.bubble").foregroundStyle(Color.text3)
                Text(parts.joined(separator: " · ")).lineLimit(1)
                Image(systemName: "chevron.down").imageScale(.small).foregroundStyle(Color.text3)
            }
            .font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2).frame(minHeight: 44).contentShape(.rect)
        }
        .buttonStyle(PlainPress())
        .accessibilityLabel(L("Озвучка и\u{00A0}субтитры")).accessibilityValue(parts.joined(separator: ", "))
        .accessibilityHint(L("Выбрать озвучку, субтитры и версию"))
    }

    // MARK: Разделы

    @ViewBuilder private func sections(_ d: TitleDetail, compact: Bool) -> some View {
        if !d.rest.seasons.isEmpty { episodes(d) }
        if d.rest.franchise.count > 1 || d.saga != nil { FranchiseShelf(items: d.rest.franchise, saga: d.saga) }
        if let s = model.similar.value, !s.isEmpty {
            VStack(alignment: .leading, spacing: 12) { ShelfHeader(title: L("Похожее")); ShelfRow { ForEach(s) { PosterCard(card: $0) } } }
        }
        let people = d.rest.cast + d.rest.crew
        if !people.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
                ShelfHeader(title: L("Актёры и создатели"))
                ShelfRow { ForEach(Array(people.enumerated()), id: \.offset) { PersonView(person: $1) } }
            }
        }
        PluginSections(titleId: d.id)
        DetailsGrid(detail: d, version: model.version)
    }

    private func episodes(_ d: TitleDetail) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 4) {
                if d.rest.seasons.count > 1 {
                    Menu {
                        Picker(L("Сезон"), selection: $model.season) { ForEach(d.rest.seasons) { Text(Format.season($0)).tag(Int?.some($0.number)) } }
                    } label: {
                        HStack(spacing: 8) {
                            Text(d.rest.seasons.first { $0.number == model.season }.map(Format.season) ?? L("Сезон")).font(.onest(22, .semibold, relativeTo: .title3)).foregroundStyle(Color.text1)
                            Image(systemName: "chevron.down").font(.system(size: 14, weight: .semibold)).foregroundStyle(Color.text3)
                        }
                        .frame(minHeight: 44).contentShape(.rect)
                    }
                    .menuStyleQuiet().accessibilityLabel(L("Сезон")).accessibilityAddTraits(.isHeader)
                } else { Text(L("Серии")).font(.onest(22, .semibold, relativeTo: .title3)).foregroundStyle(Color.text1).frame(minHeight: 44).accessibilityAddTraits(.isHeader) }
                if let s = d.rest.seasons.first(where: { $0.number == model.season }) {
                    Text([s.year.map(String.init), (s.watchedCount ?? 0) > 0 ? L("просмотрено \(s.watchedCount!) из\u{00A0}\(s.episodeCount)") : Format.episodes(s.episodeCount)].compactMap(\.self).joined(separator: " · "))
                        .font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text3)
                }
                DubLines(list: model.value?.dubs ?? [])
                TitleStatus(model: model, place: .episodes)
            }
            if let list = model.season.flatMap({ model.episodes[$0] }) {
                LazyVStack(spacing: 0) {
                    ForEach(list) { e in
                        EpisodeRow(episode: e, current: e.id == d.rest.target?.episodeId, startable: model.canStart(app, e), card: d.card) { model.start(app, e) }
                            .contextMenu {
                                RevealButton(episode: e)
                                Button(L("Смотреть"), systemImage: "play") { model.start(app, e) }.disabled(!model.canStart(app, e))
                                Button(e.watched ? L("Снять отметку") : L("Отметить просмотренной"), systemImage: "checkmark.circle") {
                                    Task { await app.setWatched(model.id, !e.watched, episodeId: e.id) }
                                }
                                Button(L("Отметить весь сезон"), systemImage: "checkmark.circle.badge.plus") { Task { await app.setWatched(model.id, true, season: e.season) } }
                                if plugins.forEpisodes { Button(L("Плагины…"), systemImage: "puzzlepiece.extension") { Task { await plugins.open(app, e) } } }
                            }
                    }
                }
                if model.lacksEpisodes(), app.me?.canFind == true || model.canAsk(app) {
                    let finds = app.me?.canFind == true
                    Button { if finds { model.wantsReleases = true } else { model.ask(app) } } label: {
                        Label(finds ? L("Найти недостающие") : L("Попросить недостающие"), systemImage: finds ? "magnifyingglass" : "hand.raised")
                    }
                    .buttonStyle(TextButtonStyle())
                }
            } else if let e = model.episodesError {
                Text(e).font(.onest(14)).foregroundStyle(Color.text3).padding(.vertical, 20)
            } else { ProgressView().frame(maxWidth: .infinity).padding(40) }
        }
        .padding(.horizontal, Metrics.pad)
        .frame(maxWidth: 1040 + Metrics.pad * 2, alignment: .leading)
        .onChange(of: model.season) { Task { await model.loadEpisodes(app) } }
    }
}

struct EpisodeRow: View {
    let episode: Episode
    let current: Bool
    var compact = false
    /// Серии на сервере нет, но её можно найти
    var startable = false
    /// Чья это серия: с ним её можно скачать прямо из списка
    var card: TitleCard?
    let action: () -> Void
    @Environment(AppModel.self) private var app
    @State private var hover = false
    #if os(iOS) || os(visionOS)
    @Environment(\.horizontalSizeClass) private var hSize
    private var narrow: Bool { hSize == .compact || compact }
    #else
    private var narrow: Bool { compact }
    #endif
    private var hidden: Bool { app.hides(episode) }
    private var saves: TitleCard? { app.me?.offline == true && episode.available ? card : nil }
    private var side: CGFloat { narrow ? 136 : 220 }

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: narrow ? .top : .center, spacing: narrow ? 12 : 20) {
                    still
                    VStack(alignment: .leading, spacing: 5) {
                        Text(Format.heading(app.safe(episode))).font(.onest(narrow ? 15 : 16, .semibold))
                            .foregroundStyle(episode.watched ? Color.text2 : .text1).lineLimit(2)
                        Text([episode.durationMs.map(Format.runtime), status].compactMap(\.self).joined(separator: " · "))
                            .font(.onest(12, relativeTo: .caption)).foregroundStyle(current ? Color.amber : .text3)
                        if !narrow { overview }
                    }
                    Spacer(minLength: 0)
                    if saves != nil { Color.clear.frame(width: 44, height: 1) }
                }
                if narrow, !compact { overview }
            }
            .multilineTextAlignment(.leading)
            .padding(.vertical, 12).padding(.horizontal, narrow ? 0 : 12)
            .background(hover ? Color.fill1 : .clear, in: .rect(cornerRadius: 10))
        }
        .buttonStyle(PlainPress())
        .disabled(!episode.available && !startable)
        .opacity(episode.available || startable ? 1 : 0.5)
        .overlay(alignment: narrow ? .topLeading : .leading) {
            if hidden { RevealEye(episode: episode).frame(width: side, height: side * 9 / 16).padding(.vertical, 12).padding(.horizontal, narrow ? 0 : 12) }
        }
        .overlay(alignment: narrow ? .topTrailing : .trailing) { if let saves { DownloadMark(card: saves, episode: episode).padding(.top, narrow ? 18 : 0).padding(.trailing, narrow ? -8 : 8) } }
        .onHover { hover = $0 }
        .overlay(alignment: .top) { Rectangle().fill(Color.hair).frame(height: 1) }
        .padding(.horizontal, narrow ? 0 : -12)
    }

    private var status: String? {
        if !episode.available { return startable ? L("найти и смотреть") : L("ещё нет на сервере") }
        if current { return episode.progress > 0 ? Format.left((episode.durationMs ?? 0) - (episode.positionMs ?? 0)) : L("следующая") }
        if episode.watched { return L("просмотрено") }
        return episode.hasDub ? nil : episode.hasSubs ? L("субтитры") : nil
    }
    @ViewBuilder private var overview: some View {
        if let o = episode.overview, !hidden { Text(o).font(.onest(narrow ? 13 : 14, relativeTo: .subheadline)).foregroundStyle(Color.text2).lineLimit(2) }
    }
    private var still: some View {
        RemoteImage(path: episode.still, width: side).frame(width: side, height: side * 9 / 16).veiled(hidden)
            .overlay {
                Color.black.opacity(episode.watched ? 0.45 : 0)
                if current || hover, !hidden { Image(systemName: "play.fill").font(.system(size: 22)).foregroundStyle(.white).shadow(radius: 8) }
                if episode.watched, !hover { Image(systemName: "checkmark.circle.fill").foregroundStyle(.white).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing).padding(6) }
                if episode.progress > 0 { ProgressLine(value: episode.progress).padding(8).frame(maxHeight: .infinity, alignment: .bottom) }
            }
            .clipShape(.rect(cornerRadius: Metrics.radius))
    }
}

struct DetailsGrid: View {
    let detail: TitleDetail
    let version: Version?
    private var rows: [(String, String)] {
        var r: [(String, String)] = []
        let c = detail.card, d = detail.rest
        if let o = c.originalTitle { r.append((L("Оригинальное название"), [o, d.nativeTitle].compactMap(\.self).joined(separator: "\n"))) }
        if !d.studios.isEmpty { r.append((L("Студия"), d.studios.joined(separator: ", "))) }
        let from = ([c.year.map(String.init)] + d.countries.map(Optional.some)).compactMap(\.self)
        if !from.isEmpty { r.append((L("Год и страна"), from.joined(separator: ", "))) }
        if !c.genres.isEmpty { r.append((L("Жанры"), c.genres.joined(separator: ", "))) }
        if let v = version {
            r.append((L("Озвучка"), v.audio.map { "\(Format.audioName($0)) — \(Format.tongue($0.lang, $0.langName).lowercased()), \(Format.codec($0.codec)) \(Format.channels($0.channels))" }.joined(separator: "\n")))
            r.append((L("Файл"), "\(v.label) — \(Format.versionMeta(v))"))
        }
        return r
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            Text(L("Подробная информация")).font(.onest(22, .semibold, relativeTo: .title3)).foregroundStyle(Color.text1).accessibilityAddTraits(.isHeader)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 240), spacing: 32, alignment: .topLeading)], alignment: .leading, spacing: 20) {
                ForEach(rows, id: \.0) { r in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(r.0).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                        Text(r.1).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text1)
                    }
                    .accessibilityElement(children: .combine)
                }
            }
        }
        .padding(.horizontal, Metrics.pad)
    }
}

/// Озвучка, субтитры, версия до запуска; выбор помнится для всего тайтла.
struct TrackSheet: View {
    let model: TitleModel
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        ScrollView {
            TrackOptions(version: model.version, versions: model.value?.rest.versions ?? [], audioId: model.audio?.id, subtitleId: model.subtitle?.id,
                         onAudio: { a in Task { await model.choose(app, audio: a) } }, onSubtitle: { s in Task { await model.choose(app, subtitle: s) } },
                         onVersion: { v in Task { await model.choose(app, version: v) } },
                         audioKept: model.audioKept, onKeepAudio: { model.keepAudio(app) })
                .padding(20)
        }
        .sheetFrame(L("Озвучка и\u{00A0}субтитры")) { dismiss() }
        #if os(macOS)
        .frame(width: 460, height: 560)
        #else
        .presentationDetents([.medium, .large])
        #endif
    }
}
