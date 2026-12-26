import SwiftUI

// MARK: Сообщить, когда выйдет

extension AppModel {
    func waiting(_ id: String?, _ p: Premiere) -> Bool { id.flatMap { waits[$0] } ?? p.waiting }
    /// Только весть: сам фильм не ищется и не скачивается
    func toggleWait(_ id: String, _ p: Premiere) async {
        let on = !waiting(id, p)
        do {
            try await api?.call(on ? "PUT" : "DELETE", "/api/titles/\(id)/wait")
            waits[id] = on
            say(on ? me?.has(\.downloads) == false ? L("Сообщим, когда выйдет") : L("Сообщим, когда выйдет в\u{00A0}хорошем качестве. Сам фильм не\u{00A0}скачается") : L("Сообщать не\u{00A0}будем"))
        } catch { handle(error) }
    }
    func toggleWait(_ d: DiscoverItem) async {
        guard let p = d.premiere else { return }
        do { await toggleWait(try await adopt(d), p) } catch { handle(error) }
    }
}

/// Колокольчик на карточке. Пульт до угла карточки не дойдёт: на телевизоре это отметка, а действие — в меню и на странице.
struct WaitBell: View {
    let item: DiscoverItem
    @Environment(AppModel.self) private var app
    @State private var busy = false
    var body: some View {
        if let p = item.premiere {
            let on = app.waiting(app.titleId(item), p)
            #if os(tvOS)
            if on { Image(systemName: "bell.fill").foregroundStyle(Color.amber).font(.system(size: 26)).padding(14) }
            #else
            Button {
                busy = true
                Task { await app.toggleWait(item); busy = false }
            } label: {
                // Размером со значок «есть на сервере», а нажимается вся площадка
                Image(systemName: on ? "bell.fill" : "bell").font(.system(size: 11, weight: .semibold)).foregroundStyle(on ? Color.amber : .white)
                    .frame(width: 22, height: 22).background(.black.opacity(0.6), in: .circle).padding(7).frame(width: 44, height: 44, alignment: .topTrailing).contentShape(.rect).opacity(busy ? 0.5 : 1)
            }
            .buttonStyle(PlainPress()).disabled(busy)
            .accessibilityLabel(L("Сообщить, когда выйдет «\(item.title)»")).accessibilityAddTraits(on ? .isSelected : [])
            .help(on ? L("Сообщим, когда выйдет") : L("Сообщить, когда выйдет"))
            #endif
        }
    }
}

// MARK: Полка с переключателем

/// Одна полка вместо нескольких похожих: остальные виды берём, когда на них переключились.
struct ChoiceShelf: View {
    let shelf: ExploreShelf
    let scope: Scope
    var onFocus: BackdropFocus?
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var now: String?
    @State private var got: [String: [DiscoverItem]] = [:]
    /// Прежнее остаётся на месте, пока едет новое
    @State private var shown: String?

    private var choices: [ShelfChoice] { shelf.switches ?? [] }

    var body: some View {
        let id = shown ?? shelf.id
        // У полки по настроению название своё, а «до полутора часов» и «на весь вечер» общего имени не имеют
        let title = shelf.choices == nil ? shelf.title : choices.first { $0.id == id }?.title ?? shelf.title
        let all = { open(.explore(id, title: title, scope: scope)) }
        VStack(alignment: .leading, spacing: Metrics.scale > 1 ? 0 : 6) {
            ShelfHeader(title: shelf.choices == nil ? shelf.title : L("По\u{00A0}времени"), reason: shelf.choices == nil ? shelf.reason : nil, all: shelf.more ? all : nil)
            tabs
            ShelfRow {
                ForEach(got[id] ?? shelf.items, id: \.key) { DiscoverCard(item: $0, onFocus: onFocus) }
                #if os(tvOS)
                if shelf.more { AllCard(title: title, action: all) }
                #endif
            }
            .id(id)
        }
    }

    /// Не поместились — листаются вбок до самого края экрана
    private var tabs: some View {
        ScrollViewReader { row in
            ScrollView(.horizontal) {
                HStack(spacing: Metrics.scale > 1 ? 24 : 4) {
                    ForEach(choices) { c in
                        let on = c.id == (now ?? shelf.id)
                        Button {
                            withAnimation(.easeOut(duration: 0.24)) { row.scrollTo(c.id, anchor: .center) }
                            pick(c.id)
                        } label: { ChoiceLabel(text: c.title, on: on) }
                        #if os(tvOS)
                            .buttonStyle(GhostButtonStyle(compact: true))
                        #else
                            .buttonStyle(PlainPress())
                        #endif
                            .fixedSize().accessibilityAddTraits(on ? .isSelected : [])
                    }
                }
                .padding(.horizontal, Metrics.pad)
            }
            .scrollIndicators(.hidden)
        }
        #if os(tvOS)
        .scrollClipDisabled().padding(.top, 14).focusSection()
        #else
        .padding(.bottom, 4)
        #endif
    }

    private func pick(_ id: String) {
        now = id
        guard id != shelf.id, got[id] == nil else { shown = id; return }
        Task {
            do {
                let p: ExplorePage? = try await app.api?.get("/api/explore/\(id)", ["section": scope.rawValue])
                got[id] = p?.items
                if now == id { shown = id }
            } catch {
                app.handle(error)
                if now == id { now = shown }
            }
        }
    }
}

// MARK: Саги

struct SagaCard: View {
    let saga: Saga
    var onFocus: BackdropFocus?
    @Environment(\.open) private var open
    @Environment(AppModel.self) private var app
    var body: some View {
        let next = saga.next.map { saga.begun ? L("дальше «\($0.item.title)»") : L("начать «\($0.item.title)»") }
        MediaCard(image: saga.backdropUrl ?? saga.posterUrl, width: Metrics.still, aspect: 16 / 9, title: saga.name, sub: [saga.seen, next].compactMap(\.self).joined(separator: " · "),
                  label: [saga.name, saga.seen, next].compactMap(\.self).joined(separator: ". "), onFocus: { onFocus?(saga.backdropUrl) }, action: { open(.saga(saga.id, name: saga.name)) }) {
            if saga.begun { ProgressLine(value: Double(saga.watched) / Double(max(1, saga.total))).padding(10 * Metrics.scale).frame(maxHeight: .infinity, alignment: .bottom) }
        }
        .contextMenu {
            if let n = saga.next, n.item.available, let id = n.item.titleId { Button(L("Смотреть «\(n.item.title)»"), systemImage: "play") { app.play(PlaybackRequest(titleId: id)) } }
            Button(L("Все части"), systemImage: "list.number") { open(.saga(saga.id, name: saga.name)) }
        }
    }
}

/// Сага целиком: сколько посмотрено, какая часть следующая и все части по порядку.
struct SagaScreen: View {
    let id: String
    let name: String
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var loader = Loader<Saga>()

    var body: some View {
        Loadable(loader: loader, retry: { Task { await load() } }) { s in
            #if os(tvOS)
            ScrollView {
                VStack(alignment: .leading, spacing: 30) {
                    head(s, size: 48).frame(height: 480, alignment: .bottomLeading).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, Metrics.pad).focusSection()
                    ShelfRow { ForEach(Array((s.parts ?? []).enumerated()), id: \.offset) { i, p in SagaPoster(part: p, number: i + 1, next: i == s.nextIndex) } }
                }
                .padding(.bottom, 80)
            }
            .tvEdges()
            #else
            GeometryReader { g in
                let compact = g.size.width < 600
                ScrollView {
                    VStack(alignment: .leading, spacing: 20) {
                        Hero(card: card(s), height: (g.size.height + g.safeAreaInsets.top) * (compact ? 0.5 : 0.6), width: g.fullWidth, edges: g.safeAreaInsets) { head(s, size: compact ? 34 : 52, wide: compact) }
                            .padding(.leading, -g.safeAreaInsets.leading).padding(.trailing, -g.safeAreaInsets.trailing)
                        VStack(spacing: 0) {
                            ForEach(Array((s.parts ?? []).enumerated()), id: \.offset) { i, p in SagaRow(part: p, number: i + 1, next: i == s.nextIndex, compact: compact) }
                        }
                        .frame(maxWidth: 940).padding(.horizontal, Metrics.pad)
                    }
                    .padding(.bottom, 48)
                }
                .cleanTop()
                .ignoresSafeArea(edges: .top)
            }
            #endif
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        #if os(tvOS)
        .background { Backdrop(path: loader.value?.backdropUrl) }
        .toolbar(.hidden, for: .tabBar)
        #else
        .background(Color.page)
        .navigationTitle(loader.value?.name ?? name)
        #endif
        #if os(iOS) || os(visionOS)
        .toolbarBackground(.hidden, for: .navigationBar).navigationBarTitleDisplayMode(.inline)
        // Название уже на кадре
        .toolbar { ToolbarItem(placement: .principal) { Text("") } }
        #endif
        .task(id: app.revision) { await load() }
    }
    private func load() async { await loader.load(app) { [id] in try await $0.get("/api/sagas/\(id)") } }
    #if !os(tvOS)
    private func card(_ s: Saga) -> TitleCard {
        TitleCard(DiscoverItem(provider: "", id: 0, kind: .movie, anime: false, title: s.name, posterUrl: s.posterUrl, backdropUrl: s.backdropUrl, available: false))
    }
    #endif

    private func head(_ s: Saga, size: CGFloat, wide: Bool = false) -> some View {
        VStack(alignment: .leading, spacing: 14 * Metrics.scale) {
            Text(s.name).font(.onest(size * Format.headingScale(s.name), .bold, relativeTo: .largeTitle)).foregroundStyle(Color.text1).accessibilityAddTraits(.isHeader)
            HStack(spacing: 14 * Metrics.scale) {
                if s.watched > 0 { ProgressLine(value: Double(s.watched) / Double(max(1, s.total))).frame(width: 120 * Metrics.scale) }
                Text(L("Сага · ") + (s.next == nil ? L("вы\u{00A0}посмотрели всё, что вышло") : s.seen.lowercased())).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2)
            }
            if let n = s.next, let i = s.nextIndex {
                if n.item.available, let id = n.item.titleId {
                    Button { app.play(PlaybackRequest(titleId: id)) } label: { Label(L("\(n.progress > 0 ? L("Продолжить") : L("Смотреть")) часть \(i + 1)"), systemImage: "play.fill") }.buttonStyle(PlayButtonStyle(wide: wide))
                } else {
                    Button(L("Открыть часть \(i + 1)")) { open(n.item) }.buttonStyle(GhostButtonStyle(wide: wide))
                }
            }
        }
    }
}

private extension SagaPart {
    /// Когда ждать, если ещё не вышла
    var wait: String? { item.premiere?.when() ?? (out ? nil : date.map { L("Выйдет \(Premiere.day($0))") }) }
    func state(_ next: Bool) -> String? { watched ? L("просмотрено") : next ? L("следующая") : item.available || !out ? nil : L("нет на\u{00A0}сервере") }
    func label(_ number: Int, _ next: Bool) -> String {
        [L("Часть \(number)"), item.title, item.year.map(String.init), wait, state(next)].compactMap(\.self).joined(separator: ", ")
    }
}

#if os(tvOS)
private struct SagaPoster: View {
    let part: SagaPart
    let number: Int
    let next: Bool
    @Environment(\.open) private var open
    var body: some View {
        MediaCard(image: part.item.posterUrl ?? part.item.backdropUrl, width: Metrics.poster * 1.2, aspect: 2 / 3, title: part.item.title,
                  sub: [part.item.year.map(String.init), part.wait ?? part.state(next)].compactMap(\.self).joined(separator: " · "), label: part.label(number, next), action: { open(part.item) }) {
            ZStack(alignment: .bottomLeading) {
                LinearGradient(colors: [.black.opacity(0.75), .clear], startPoint: .bottom, endPoint: .center)
                Text(String(number)).font(.onestFixed(40, .bold)).foregroundStyle(next ? Color.amber : .white).padding(.horizontal, 20).padding(.bottom, part.progress > 0 ? 22 : 4)
                if part.watched { Image(systemName: "checkmark.circle.fill").foregroundStyle(.white, .black.opacity(0.6)).font(.system(size: 30)).padding(14).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing) }
                if part.progress > 0 { ProgressLine(value: part.progress).padding(16) }
            }
        }
        .contextMenu { DiscoverMenu(item: part.item) }
    }
}
#else
private struct SagaRow: View {
    let part: SagaPart
    let number: Int
    let next: Bool
    let compact: Bool
    @Environment(\.open) private var open
    var body: some View {
        let w: CGFloat = compact ? 60 : 80
        Button { open(part.item) } label: {
            HStack(spacing: compact ? 12 : 20) {
                Text(String(number)).font(.onest(compact ? 17 : 22, .semibold)).monospacedDigit().foregroundStyle(next ? Color.amber : .text3).frame(minWidth: 22, alignment: .trailing)
                RemoteImage(path: part.item.posterUrl ?? part.item.backdropUrl, width: w).frame(width: w, height: w * 1.5)
                    .overlay(alignment: .bottom) { if part.progress > 0 { ProgressLine(value: part.progress).padding(5) } }
                    .clipShape(.rect(cornerRadius: Metrics.radius)).opacity(part.out ? 1 : 0.6)
                VStack(alignment: .leading, spacing: 4) {
                    Text(part.item.title).font(.onest(16, .semibold)).foregroundStyle(Color.text1)
                    Text([part.item.year.map(String.init), part.wait ?? (part.watched ? nil : part.state(next))].compactMap(\.self).joined(separator: " · ")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3)
                    if !compact, let o = part.item.overview { Text(o).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text2).lineLimit(2) }
                }
                Spacer(minLength: 0)
                if part.watched { Image(systemName: "checkmark.circle.fill").foregroundStyle(Color.text3) } else if part.item.available { Image(systemName: "play.circle").foregroundStyle(next ? Color.text1 : .text3) }
            }
            .multilineTextAlignment(.leading).padding(.vertical, 12).contentShape(.rect)
        }
        .buttonStyle(PlainPress())
        .accessibilityElement(children: .ignore).accessibilityLabel(part.label(number, next)).accessibilityAddTraits(.isButton)
        .contextMenu { DiscoverMenu(item: part.item) }
        .overlay(alignment: .top) { if number > 1 { Rectangle().fill(Color.hair).frame(height: 1) } }
    }
}
#endif
