import SwiftUI

/// Видео на сервере нет: кто выбирает сам — тому поиск раздачи, остальным — просьба. О поданной заявке говорит строка ниже.
struct MissingVideo: View {
    let model: TitleModel
    var wide = false
    @Environment(AppModel.self) private var app
    var body: some View {
        if model.download != nil {
            HStack(spacing: 12 * Metrics.scale) { ProgressView(); Text(L("Загрузка началась, скоро можно будет смотреть")) }
                .font(.onest(15, .medium)).foregroundStyle(Color.text2).frame(minHeight: 50)
        } else if app.me?.canFind == true {
            Button { model.wantsReleases = true } label: {
                HStack(spacing: 10 * Metrics.scale) {
                    // Тайтл ещё заводится: раздачи откроются, когда он будет готов
                    if model.wantsReleases, model.value == nil { ProgressView().tint(Color.onAmber) } else { Image(systemName: "magnifyingglass") }
                    Text(L("Найти раздачу"))
                }
            }
            .buttonStyle(PlayButtonStyle(wide: wide))
        } else if model.canAsk(app) {
            Button { model.ask(app) } label: {
                HStack(spacing: 10 * Metrics.scale) {
                    if model.asking || (model.wantsAsk && model.value == nil) { ProgressView().tint(Color.onAmber) } else { Image(systemName: "hand.raised") }
                    Text(L("Попросить"))
                }
            }
            .buttonStyle(PlayButtonStyle(wide: wide))
        } else {
            Label(L("Видео пока нет на\u{00A0}сервере"), systemImage: "clock").font(.onest(15, .medium)).foregroundStyle(Color.text2).frame(minHeight: 50)
        }
    }
}

extension View {
    /// Лист раздач тайтла; после выбора «Смотреть» открывает плеер.
    func releases(_ model: TitleModel) -> some View { modifier(ReleasesPresenter(model: model)) }
}

private struct ReleasesPresenter: ViewModifier {
    let model: TitleModel
    @Environment(AppModel.self) private var app
    @State private var play = false
    private var shown: Binding<Bool> { Binding { model.wantsReleases && model.value != nil } set: { model.wantsReleases = $0 } }

    func body(content: Content) -> some View {
        presented(content).task(id: model.download) { await model.followDownload(app) }
    }
    private func presented(_ content: Content) -> some View {
        #if os(tvOS)
        content.fullScreenCover(isPresented: shown, onDismiss: start) { ReleasesSheet(model: model) { play = true } }
        #else
        content.sheet(isPresented: shown, onDismiss: start) { ReleasesSheet(model: model) { play = true } }
        #endif
    }
    /// Плеер — тоже окно поверх экрана: пока лист не ушёл, система его не покажет
    private func start() {
        guard play else { return }
        play = false
        model.playSought(app)
    }
}

private struct ReleasesSheet: View {
    let model: TitleModel
    let onWatch: () -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(AppModel.self) private var app
    @State private var season: Int?

    init(model: TitleModel, onWatch: @escaping () -> Void) {
        self.model = model
        self.onWatch = onWatch
        _season = State(initialValue: model.season)
    }

    private var seasons: [Season] { model.value?.rest.seasons ?? [] }
    private var episodes: [Episode] { (season.flatMap { model.episodes[$0] } ?? []).filter { $0.available || $0.aired(.now) } }

    var body: some View {
        #if os(tvOS)
        ScrollView {
            VStack(alignment: .leading, spacing: 32) {
                Text(L("Раздачи")).font(.onest(28, .bold)).foregroundStyle(Color.text1)
                content
            }
            .frame(maxWidth: 1300, alignment: .leading).padding(80).frame(maxWidth: .infinity)
        }
        .background(Color.ink1.ignoresSafeArea())
        #else
        ScrollView { content.padding(20) }
            .sheetFrame(L("Раздачи")) { dismiss() }
        #if os(macOS)
            .frame(width: 560, height: 640)
        #else
            .presentationDetents([.medium, .large])
        #endif
        #endif
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 16 * Metrics.scale) {
            HStack(spacing: 10 * Metrics.scale) {
                if seasons.count > 1 {
                    Menu {
                        Picker(L("Сезон"), selection: $season) { ForEach(seasons) { Text(Format.season($0)).tag(Int?.some($0.number)) } }
                    } label: { FilterLabel(text: seasons.first { $0.number == season }.map(Format.season) ?? L("Сезон")) }
                        .menuStyleQuiet()
                }
                if episodes.count > 1 {
                    Menu {
                        Picker(L("Серия"), selection: Bindable(model).wantsEpisode) {
                            Text(L("Весь сезон")).tag(Int?.none)
                            ForEach(episodes) { Text("\($0.number). \($0.title ?? L("Серия \($0.number)"))").tag(Int?.some($0.number)) }
                        }
                    } label: { FilterLabel(text: model.wantsEpisode.map { L("Серия \($0)") } ?? L("Весь сезон")) }
                        .menuStyleQuiet()
                }
            }
            .onChange(of: season) {
                model.wantsEpisode = nil
                Task { await model.loadEpisodes(app, season) }
            }
            // Новый сезон — новый поиск: прежний ответ и начатое ожидание сбрасываются
            ReleaseResults(model: model, season: season, episode: model.wantsEpisode, onWatch: onWatch).id([season, model.wantsEpisode])
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct ReleaseResults: View {
    struct Start: Equatable { var release: TitleRelease; var keep: Bool }
    let model: TitleModel
    let season: Int?
    let episode: Int?
    let onWatch: () -> Void
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @Environment(\.open) private var openRoute
    @State private var loader = Loader<ReleaseList>()
    @State private var selected: String?
    @State private var start: Start?
    @State private var problem: String?
    /// Раздача не открылась, потому что нужен свой аккаунт в плагине
    @State private var needsAccount = false
    /// Осмотр: сколько раздач сервер уже открыл
    @State private var look: LiveEvent<TitleRelease>.Progress?
    /// Порядок после осмотра. Пока человек выбирает, список под рукой не двигаем
    @State private var better: LiveEvent<TitleRelease>.End?
    @State private var touched = false
    /// Раскрыто «Что внутри» у выбранной
    @State private var opened = false
    #if os(tvOS)
    /// Пульт сразу встаёт на «Смотреть» у выбранной раздачи
    @FocusState private var watch: String?
    #endif

    var body: some View {
        Group {
            if let list = loader.value {
                if list.indexers == 0 { noSources } else if list.items.isEmpty { empty(list) } else { rows(list) }
            } else if let e = loader.error {
                MessageView(symbol: "wifi.exclamationmark", title: L("Поиск не ответил"), text: e, action: (L("Повторить"), { Task { await load() } }))
            } else {
                VStack(spacing: 14 * Metrics.scale) {
                    ProgressView().controlSize(.large).tint(.text2)
                    Text(L("Ищем раздачи…")).font(.onest(16, .semibold)).foregroundStyle(Color.text1)
                    Text(L("Источники отвечают не сразу, иногда до\u{00A0}40\u{00A0}секунд")).font(.onest(14)).foregroundStyle(Color.text3)
                }
                .multilineTextAlignment(.center).frame(maxWidth: .infinity).padding(.vertical, 48)
            }
        }
        .task {
            await load()
            await inspect()
        }
        .task(id: start) { await run() }
        #if os(tvOS)
        .onChange(of: selected) { watch = $1 }
        #endif
    }

    private func load() async {
        await loader.load(app) { [id = model.id, season, episode] in
            try await $0.get("/api/titles/\(id)/releases", ["season": season.map(String.init), "episode": episode.map(String.init)], timeout: APIClient.patient)
        }
        selected = (loader.value?.items.first(where: \.recommended) ?? loader.value?.items.first)?.id
    }

    /// Сервер заглядывает внутрь лучших: строки уточняются на своих местах. Не вышло — остаётся то, что было
    private func inspect() async {
        guard loader.value?.items.isEmpty == false, let api = app.api else { return }
        defer { look = nil }
        do {
            let events: AsyncThrowingStream<LiveEvent<TitleRelease>, any Error> =
                try api.events("/api/titles/\(model.id)/releases/look", ["season": season.map(String.init), "episode": episode.map(String.init)])
            var changed = false
            for try await e in events {
                // Выбор сделан: скорость нужнее просмотру
                if start != nil { break }
                switch e {
                case .look(let p): look = p.done < p.total ? p : nil
                case .items(let rows):
                    changed = true
                    loader.mutate { list in for r in rows { if let i = list.items.firstIndex(where: { $0.id == r.id }) { list.items[i] = r.marked(list.items[i].recommended) } } }
                case .end(let end):
                    guard changed else { break }
                    better = end
                    #if !os(tvOS)
                    if !touched { rank() }
                    #endif
                }
            }
        } catch {}
    }
    private func rank() {
        guard let end = better else { return }
        better = nil
        let place = Dictionary((end.order ?? []).enumerated().map { ($1, $0) }) { a, _ in a }
        withAnimation(.easeOut(duration: 0.18)) {
            loader.mutate { list in
                list.items = list.items.filter { $0.rejected == nil }.sorted { place[$0.id] ?? .max < place[$1.id] ?? .max }.map { $0.marked($0.id == end.best) }
            }
            if !touched || !(loader.value?.items.contains { $0.id == selected } ?? false) { selected = loader.value?.items.first?.id }
        }
        touched = false
    }

    private func run() async {
        guard let start else { return }
        (problem, needsAccount) = (nil, false)
        do {
            try await model.open(app, start.release, season: season, episode: episode, keep: start.keep)
            if start.keep { app.say(L("Скачивается на сервер")) } else { onWatch() }
            dismiss()
        } catch APIError.unauthorized { app.handle(APIError.unauthorized) } catch {
            guard !Task.isCancelled else { return }
            (problem, needsAccount) = (error.localizedDescription, (error as? APIError)?.isPluginAccount == true)
        }
        if !Task.isCancelled { self.start = nil }
    }

    // MARK: Список

    private func rows(_ list: ReleaseList) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            if let look {
                HStack(spacing: 8 * Metrics.scale) { ProgressView().controlSize(.small); Text(L("Заглядываем внутрь: \(look.done) из\u{00A0}\(look.total)")) }
                    .font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3).padding(.bottom, 10 * Metrics.scale)
            } else if better != nil {
                Button(L("Лучшие вперёд")) { rank() }.buttonStyle(TextButtonStyle(quiet: true))
            }
            ForEach(list.items.filter(\.recommended) + list.items.filter { !$0.recommended }) { r in
                VStack(alignment: .leading, spacing: 0) {
                    row(r)
                    if r.id == selected { actions(r).padding(.bottom, 16 * Metrics.scale) }
                }
                .overlay(alignment: .top) { Rectangle().fill(Color.hair).frame(height: 1) }
            }
            if !list.failed.isEmpty { silent(list).padding(.top, 16) }
        }
    }

    private func row(_ r: TitleRelease) -> some View {
        let quality = Format.releaseQuality(r)
        let about = [Format.releaseScope(r), Format.releaseVoices(r)].compactMap(\.self).joined(separator: " · ")
        return Button { touched = true; withAnimation(.easeOut(duration: 0.18)) { selected = r.id; problem = nil } } label: {
            VStack(alignment: .leading, spacing: 4 * Metrics.scale) {
                HStack(spacing: 10 * Metrics.scale) {
                    Text(quality.isEmpty ? L("Качество не указано") : quality).font(.onest(16, .semibold)).foregroundStyle(Color.text1)
                    if r.recommended { Text(L("Лучшая")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3) }
                }
                if !about.isEmpty { Text(about).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2) }
                HStack(spacing: 6 * Metrics.scale) {
                    Text(Format.releaseMeta(r))
                    if r.inside?.state == "checked" { Image(systemName: "checkmark.circle").accessibilityLabel(L("Проверено")) }
                }
                .font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                if let why = r.rejected ?? (r.inside?.state == "silent" ? L("Никто из\u{00A0}раздающих не\u{00A0}отвечает") : nil) {
                    Text(why.prefix(1).uppercased() + why.dropFirst()).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text2)
                }
                #if os(tvOS)
                if r.id == selected { inside(r) }
                #endif
            }
            .multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.vertical, 12 * Metrics.scale)
            #if os(tvOS)
            .padding(.horizontal, 24)
            #endif
        }
        #if os(tvOS)
        .buttonStyle(TVRowStyle())
        #else
        .buttonStyle(PlainPress())
        #endif
        .disabled(start != nil)
        .accessibilityAddTraits(r.id == selected ? .isSelected : [])
    }

    /// Что внутри: файл, все его дорожки и имя раздачи
    private func inside(_ r: TitleRelease) -> some View {
        VStack(alignment: .leading, spacing: 4 * Metrics.scale) {
            if let i = r.inside, i.state == "checked" {
                Text(Format.insideFile(i)).foregroundStyle(Color.text3)
                ForEach(Array(i.audio.enumerated()), id: \.offset) { Text(Format.insideSound($0.element)) }
                if let subs = Format.insideSubs(i) { Text(subs).foregroundStyle(Color.text3) }
            }
            Text(r.title).foregroundStyle(Color.text3).lineLimit(3)
        }
        .font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text2).padding(.vertical, 6 * Metrics.scale)
    }

    private func actions(_ r: TitleRelease) -> some View {
        VStack(alignment: .leading, spacing: 10 * Metrics.scale) {
            HStack(spacing: 10 * Metrics.scale) {
                if let start {
                    ProgressView()
                    Text(start.keep ? L("Добавляем…") : L("Открываем раздачу…")).font(.onest(14, .medium)).foregroundStyle(Color.text2)
                    Spacer(minLength: 0)
                    Button(L("Отмена")) { self.start = nil }.buttonStyle(GhostButtonStyle(compact: true))
                } else {
                    Button { start = Start(release: r, keep: false) } label: { Label(episode.map { L("Серия \($0)") } ?? L("Смотреть"), systemImage: "play.fill") }.buttonStyle(PlayButtonStyle(compact: true))
                    #if os(tvOS)
                        .focused($watch, equals: r.id)
                    #endif
                    if app.me?.canDownload == true {
                        Button { start = Start(release: r, keep: true) } label: { Label(L("Скачать"), systemImage: "arrow.down.to.line") }.buttonStyle(GhostButtonStyle(compact: true))
                    }
                }
            }
            if let problem { Text(problem).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2) }
            if needsAccount { accounts }
            #if !os(tvOS)
            Button { touched = true; withAnimation(.easeOut(duration: 0.18)) { opened.toggle() } } label: {
                HStack(spacing: 5) { Text(L("Что внутри")); Image(systemName: opened ? "chevron.up" : "chevron.down").imageScale(.small).foregroundStyle(Color.text3) }
                    .font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2).frame(minHeight: 36).contentShape(.rect)
            }
            .buttonStyle(PlainPress())
            if opened { inside(r).accessibilityElement(children: .combine) }
            #endif
        }
        #if os(tvOS)
        .padding(.leading, 24).padding(.top, 20)
        .focusSection()
        .defaultFocus($watch, r.id, priority: .userInitiated)
        #endif
    }

    // MARK: Пусто

    private func failures(_ list: ReleaseList) -> String? {
        let names = list.failed.filter { !$0.mine }.map(\.indexer)
        return names.isEmpty ? nil : L("Не\u{00A0}ответили: ") + names.joined(separator: ", ")
    }
    /// Источники, которым нужен аккаунт самого человека
    private func waiting(_ list: ReleaseList) -> String? {
        let names = list.failed.filter(\.mine).map(\.indexer)
        return names.isEmpty ? nil : L("Нужен ваш аккаунт: \(names.joined(separator: ", "))")
    }
    private func silent(_ list: ReleaseList) -> some View {
        VStack(alignment: .leading, spacing: 4 * Metrics.scale) {
            if let t = failures(list) { Text(t).foregroundStyle(Color.text3) }
            if let t = waiting(list) {
                HStack(spacing: 12 * Metrics.scale) { Text(t).foregroundStyle(Color.text3); Spacer(minLength: 0); accounts }
            }
        }
        .font(.onest(13, relativeTo: .footnote))
    }
    /// Лист уходит, под ним открываются плагины человека
    private var accounts: some View {
        Button(L("Подключить")) { toAccounts() }.buttonStyle(TextButtonStyle())
    }
    private func toAccounts() { dismiss(); openRoute(.plugins) }
    @ViewBuilder private func empty(_ list: ReleaseList) -> some View {
        if let t = waiting(list) {
            MessageView(symbol: "person.crop.circle.badge.questionmark", title: L("Раздач не нашлось"), text: [t, failures(list)].compactMap(\.self).joined(separator: "\n"), action: (L("Подключить"), toAccounts))
        } else { nothing(list) }
    }
    private func nothing(_ list: ReleaseList) -> some View {
        MessageView(symbol: "magnifyingglass", title: L("Раздач не нашлось"),
                    text: list.failed.isEmpty ? season == nil ? L("Возможно, они появятся позже") : L("Попробуйте другой сезон или зайдите позже") : failures(list),
                    action: (L("Повторить"), { Task { await load() } }))
    }

    private var noSources: some View {
        let admin = app.me?.roles.contains(.admin) == true
        return MessageView(symbol: "tray", title: L("Источники не настроены"),
                           text: admin ? L("Добавьте их в\u{00A0}админке на\u{00A0}сайте, в\u{00A0}разделе «Источники»") : L("Их включает администратор сервера"),
                           action: admin ? sourcesLink : nil)
    }
    private var sourcesLink: (label: String, run: () -> Void)? {
        #if os(tvOS)
        nil
        #else
        app.api?.resolve("/admin/sources").map { url in (L("Открыть источники"), { openURL(url) }) }
        #endif
    }
}

private extension TitleRelease {
    func marked(_ best: Bool) -> Self { var r = self; r.recommended = best && rejected == nil; return r }
}
