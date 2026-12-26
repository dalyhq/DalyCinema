import SwiftUI

/// «Итоги года»: за какой год.
struct RecapAsk: Hashable, Identifiable {
    var year: Int
    var id: Int { year }
}

// MARK: Приглашение

/// Одна спокойная карточка под витриной. Главное действие экрана — на витрине, поэтому здесь кнопка тихая.
struct RecapInviteCard: View {
    let invite: RecapInvite
    var compact = false
    var onFocus: BackdropFocus?
    @Environment(AppModel.self) private var app
    #if os(tvOS)
    @FocusState private var focused: Bool
    #endif

    private var open: () -> Void { { app.recapping = RecapAsk(year: invite.year) } }
    private var hide: () -> Void { { Task { await app.seenRecap(invite.year) } } }

    var body: some View {
        #if os(tvOS)
        Button(action: open) { face(size: 40).frame(height: 300) }
            .buttonStyle(.card).focused($focused)
            .accessibilityLabel(label)
            .contextMenu {
                Button(L("Смотреть"), systemImage: "play", action: open)
                Button(L("Скрыть"), systemImage: "xmark", action: hide)
            }
            .padding(.horizontal, Metrics.pad).padding(.vertical, 10).focusSection()
            .onChange(of: focused) { if $1 { onFocus?(invite.art) } }
        #else
        Button(action: open) { face(size: compact ? 30 : 40).frame(minHeight: compact ? 188 : 200) }
            .buttonStyle(PlainPress()).accessibilityLabel(label)
            .overlay(alignment: .topTrailing) {
                Button(action: hide) {
                    Image(systemName: "xmark").font(.system(size: 14, weight: .semibold)).foregroundStyle(Color.text2).frame(width: 44, height: 44).contentShape(.rect)
                }
                .buttonStyle(PlainPress()).accessibilityLabel(L("Скрыть")).help(L("Скрыть")).padding(4)
            }
            .padding(.horizontal, Metrics.pad)
        #endif
    }

    private var label: String { "\(invite.title). \(invite.text)" }

    private func face(size: CGFloat) -> some View {
        let words = VStack(alignment: .leading, spacing: 4) {
            Text(invite.title).font(.onest(size, .bold, relativeTo: .title)).tracking(-size / 28).foregroundStyle(Color.text1)
            Text(invite.text).font(.onest(15, relativeTo: .subheadline)).foregroundStyle(Color.text2)
        }
        .multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
        return Group {
            if compact { VStack(alignment: .leading, spacing: 16) { words; watch } } else { HStack(alignment: .bottom, spacing: 24) { words; Spacer(minLength: 0); watch } }
        }
        .padding(20 * Metrics.scale).padding(.top, compact ? 24 : 0)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
        .background {
            GeometryReader { g in
                RemoteImage(path: invite.art, width: g.size.width, symbol: false).frame(width: g.size.width, height: g.size.height)
                    .overlay { LinearGradient(colors: [.black.opacity(0.82), .black.opacity(compact ? 0.45 : 0.2)], startPoint: .leading, endPoint: .trailing) }
                    .overlay { LinearGradient(colors: [.black.opacity(0.6), .clear], startPoint: .bottom, endPoint: .center) }
            }
        }
        .clipShape(.rect(cornerRadius: 12 * (Metrics.scale > 1 ? 1.5 : 1)))
    }
    /// Нажимается вся карточка, это только подпись
    private var watch: some View {
        Label(L("Смотреть"), systemImage: "play.fill").font(.onest(15, .semibold)).foregroundStyle(Color.text1).fixedSize()
            .padding(.horizontal, 18 * Metrics.scale).frame(minHeight: 44 * (Metrics.scale > 1 ? 1.4 : 1)).background(Color.fill3, in: .rect(cornerRadius: 10 * Metrics.scale))
    }
}

// MARK: Окно

extension View {
    /// Открывают и с главной, и из настроек
    func recapping() -> some View { modifier(RecapHost()) }
}

private struct RecapHost: ViewModifier {
    @Environment(AppModel.self) private var app
    /// Полка открывается, когда рассказ уже закрылся
    @State private var next: Route?
    func body(content: Content) -> some View {
        #if os(macOS)
        // Лист на Mac был бы маленьким окошком: рассказ идёт поверх всего окна
        content.overlay {
            if let ask = app.recapping {
                RecapScreen(ask: ask) { route in
                    app.recapping = nil
                    if let route { app.jump = route }
                }
                .ignoresSafeArea().transition(.opacity)
            }
        }
        .animation(.easeOut(duration: 0.24), value: app.recapping)
        #else
        content.fullScreenCover(item: Binding { app.recapping } set: { app.recapping = $0 }, onDismiss: { if let next { app.jump = next }; next = nil }) { ask in
            RecapScreen(ask: ask) { next = $0; app.recapping = nil }
        }
        #endif
    }
}

/// Сколько прошло у карточки: читает только полоска, остальной экран на каждый шаг не перерисовывается.
@MainActor @Observable private final class RecapClock { var part = 0.0 }

/// Рассказ карточками во весь экран.
struct RecapScreen: View {
    let ask: RecapAsk
    /// Закрыть; с маршрутом — и открыть его
    let leave: (Route?) -> Void
    @Environment(AppModel.self) private var app
    @Environment(\.accessibilityReduceMotion) private var calm
    @Environment(\.accessibilityVoiceOverEnabled) private var spoken
    @Environment(\.scenePhase) private var phase
    @Environment(\.displayScale) private var scale
    @State private var loader = Loader<Recap>()
    @State private var story: RecapStory?
    @State private var clock = RecapClock()
    @State private var stopped = false
    @State private var size = CGSize.zero
    @AccessibilityFocusState private var reading: Bool
    #if os(tvOS)
    @FocusState private var stage: Bool
    #else
    @State private var picture: RecapPicture?
    private struct Touch: Equatable { var since: Date; var down: CGFloat = 0 }
    @GestureState private var touch: Touch?
    @State private var began: Date?
    #endif

    /// Столько карточка на экране, если её не держат
    private static let pace = 7.0

    private var held: Bool {
        #if os(tvOS)
        stopped
        #else
        stopped || touch != nil
        #endif
    }
    private var manual: Bool { calm || spoken }
    private var running: Bool { !manual && !held && phase != .background && story.map { $0.guess == nil } == true }

    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .top) {
                Color.black.ignoresSafeArea()
                if let story {
                    scene(story, RecapStage(g.size))
                    VStack(spacing: 0) {
                        strips(story)
                        #if !os(tvOS)
                        HStack { Spacer(); cross }
                        #endif
                    }
                    .padding(.horizontal, Metrics.pad).padding(.top, RecapStage.top)
                    if steps { arrows(story) }
                } else {
                    Loadable(loader: loader, retry: { Task { await load() } }) { _ in
                        MessageView(symbol: "film.stack", title: L("Итоги года"), text: L("За\u{00A0}этот год рассказывать пока не\u{00A0}о\u{00A0}чем."))
                    }
                    #if !os(tvOS)
                    HStack { Spacer(); cross }.padding(.horizontal, Metrics.pad).padding(.top, RecapStage.top)
                    #endif
                }
            }
        }
        #if os(tvOS)
        .ignoresSafeArea(edges: .horizontal)
        #endif
        .task { await load() }
        .task(id: [story?.at ?? -1, story?.guess == nil ? 1 : 0]) { await arrived() }
        .task(id: [story?.at ?? 0, story?.guess == nil ? 1 : 0, running ? 1 : 0]) { await run() }
        .task(id: [story?.at ?? -1, story?.guess == nil ? 1 : 0, story?.choice ?? -1]) { await answered() }
        .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
        #if os(iOS) || os(visionOS)
        .statusBarHidden()
        #endif
        .accessibilityAddTraits(.isModal).accessibilityAction(.escape) { leave(nil) }
        #if os(tvOS)
        .onExitCommand { leave(nil) }
        .onPlayPauseCommand { stopped.toggle() }
        .onMoveCommand { if $0 == .left { back() } else if $0 == .right { next() } }
        #else
        .background { keys }
        #endif
    }

    // MARK: Ход рассказа

    private func load() async {
        await loader.load(app) { [ask] in try await $0.get("/api/recap/\(ask.year)", ["tz": TimeZone.current.identifier]) }
        guard story == nil, let r = loader.value else { return }
        #if DEBUG
        // Для проверок: с какой карточки начать и не листать самим
        (stopped, story) = (UserDefaults.standard.bool(forKey: "hold"), RecapStory(r.cards, at: UserDefaults.standard.integer(forKey: "card")))
        #else
        story = RecapStory(r.cards)
        #endif
        #if !os(tvOS)
        // Картинка рисуется сразу целиком: без загруженных постеров на ней остались бы пустые места
        if let f = r.finale { picture = await RecapPicture.make(f, app.api) }
        #endif
    }
    private func arrived() async {
        guard let story else { return }
        reading = true
        if story.last { await app.seenRecap(ask.year) }
        // Следующая карточка должна открыться уже с картинками
        guard let api = app.api, story.cards.indices.contains(story.at + 1) else { return }
        let c = story.cards[story.at + 1]
        for path in [c.art].compactMap(\.self) + c.items.compactMap(\.poster) {
            if let url = api.image(path, width: RemoteImage.step((path == c.art ? size.width : 240) * scale)) { _ = await ImageStore.shared.image(url) }
        }
    }
    private func run() async {
        guard running else { return }
        var was = ContinuousClock.now
        while clock.part < 1 {
            guard (try? await Task.sleep(for: .milliseconds(33))) != nil else { return }
            let now = ContinuousClock.now
            clock.part = min(1, clock.part + (now - was) / .seconds(Self.pace))
            was = now
        }
        next()
    }
    /// Верно ли — видно сразу, сам ответ — чуть погодя
    private func answered() async {
        guard let story, let g = story.guess, let n = story.choice else { return }
        if spoken { AccessibilityNotification.Announcement(verdict(n == g.answer)).post() }
        guard (try? await Task.sleep(for: .seconds(spoken ? 3 : 1.5))) != nil else { return }
        next()
    }
    private func next() { turn { $0.next() } }
    private func back() { turn { $0.back(); return true } }
    private func turn(_ move: (inout RecapStory) -> Bool) {
        guard var s = story, move(&s) else { return }
        clock.part = 0
        withAnimation(calm ? nil : .easeInOut(duration: 0.3)) { story = s }
    }

    // MARK: Экран

    private func scene(_ s: RecapStory, _ stage: RecapStage) -> some View {
        ZStack {
            // Кадр ответа на вопрос отвечает раньше самого ответа
            if s.guess == nil, let art = s.card.art {
                RemoteImage(path: art, width: size.width, symbol: false).overlay { Scrim(side: stage.wide); Color.black.opacity(stage.low ? 0.45 : 0.18) }
                    // Полоски и крестик видны и на светлом небе
                    .overlay(alignment: .top) { LinearGradient(colors: [.black.opacity(0.6), .clear], startPoint: .top, endPoint: .bottom).frame(height: 180 * Metrics.scale) }
                    .ignoresSafeArea().id(art).transition(.opacity).allowsHitTesting(false)
            }
            #if os(tvOS)
            // Кнопок на карточке нет — пульту всё равно нужно, куда встать
            if s.guess == nil, !(s.last && loader.value?.season != nil) { Color.clear.contentShape(.rect).focusable().focused($stage).onTapGesture { next() }.onAppear { self.stage = true } }
            #endif
            Group {
                if let g = s.guess { RecapQuestion(guess: g, choice: s.choice, stage: stage, verdict: verdict, reading: $reading) { story?.pick($0) } } else {
                    RecapCardView(card: s.card, stage: stage, reading: $reading) { finish }
                }
            }
            .id("\(s.at)/\(s.guess == nil)").transition(.opacity)
        }
        #if !os(tvOS)
        // Касание могла забрать система: тогда конца у него нет, и следующее сочлось бы долгим
        .onChange(of: touch == nil) { _, off in if off { began = nil } }
        .offset(y: max(0, touch?.down ?? 0) / 3)
        .contentShape(.rect)
        .gesture(press)
        #endif
    }

    private func verdict(_ right: Bool) -> String { right ? L("Угадали") : L("А\u{00A0}вот и\u{00A0}нет") }

    private func strips(_ s: RecapStory) -> some View {
        HStack(spacing: 4 * Metrics.scale) {
            ForEach(s.cards.indices, id: \.self) { i in
                RecapStrip(clock: clock, state: i < s.at ? .done : i > s.at ? .ahead : manual && s.guess == nil ? .done : .now)
            }
        }
        // Иначе полная полоска, прежде чем стать прошедшей, сбегала бы к нулю
        .transaction { $0.animation = nil }
        .accessibilityElement(children: .ignore).accessibilityLabel(L("\(s.at + 1) из\u{00A0}\(s.cards.count)"))
    }

    /// Чем закончить: поделиться и пойти выбирать кино
    @ViewBuilder private var finish: some View {
        let season = loader.value?.season
        #if os(tvOS)
        if let season { Button(season) { leave(.explore("season", title: season, scope: .all)) }.buttonStyle(GhostButtonStyle()) }
        #else
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) { share(wide: false); shelf(season, wide: false) }
            VStack(spacing: 10) { share(wide: true); shelf(season, wide: true) }
        }
        #endif
    }

    #if !os(tvOS)
    @ViewBuilder private func share(wide: Bool) -> some View {
        let label = Label(L("Поделиться"), systemImage: "square.and.arrow.up")
        if let picture {
            ShareLink(item: picture, preview: SharePreview(picture.title, image: picture.image)) { label }.buttonStyle(PlayButtonStyle(wide: wide))
        } else {
            Button {} label: { label }.buttonStyle(PlayButtonStyle(wide: wide)).disabled(true)
        }
    }
    @ViewBuilder private func shelf(_ season: String?, wide: Bool) -> some View {
        if let season { Button(season) { leave(.explore("season", title: season, scope: .all)) }.buttonStyle(GhostButtonStyle(wide: wide)) }
    }

    private var cross: some View {
        Button { leave(nil) } label: {
            Image(systemName: "xmark").font(.system(size: 17, weight: .semibold)).foregroundStyle(Color.text1).frame(width: 44, height: 44, alignment: .trailing).contentShape(.rect)
        }
        .buttonStyle(PlainPress()).keyboardShortcut(.cancelAction).accessibilityLabel(L("Закрыть")).help(L("Закрыть"))
    }

    /// Справа — дальше, слева — назад, держать — пауза, вниз — закрыть
    private var press: some Gesture {
        DragGesture(minimumDistance: 0)
            .updating($touch) { v, t, _ in t = Touch(since: t?.since ?? v.time, down: v.translation.height) }
            .onChanged { v in if began == nil { began = v.time } }
            .onEnded { v in
                let long = v.time.timeIntervalSince(began ?? v.time) > 0.35
                began = nil
                let d = v.translation
                if d.height > 90, d.height > abs(d.width) { leave(nil) }
                else if abs(d.width) > 50, abs(d.width) > abs(d.height) { d.width < 0 ? next() : back() }
                else if !long, abs(d.width) < 12, abs(d.height) < 12 { v.location.x < size.width * 0.33 ? back() : next() }
            }
    }
    private var keys: some View {
        Group {
            Button("") { back() }.keyboardShortcut(.leftArrow, modifiers: [])
            Button("") { next() }.keyboardShortcut(.rightArrow, modifiers: [])
            Button("") { next() }.keyboardShortcut(.space, modifiers: [])
        }
        .opacity(0).accessibilityHidden(true)
    }
    #endif

    /// Мыши и VoiceOver нужны настоящие кнопки
    private var steps: Bool {
        #if os(macOS)
        true
        #elseif os(tvOS)
        false
        #else
        spoken
        #endif
    }
    private func arrows(_ s: RecapStory) -> some View {
        HStack {
            Button { back() } label: { Image(systemName: "chevron.left").frame(width: 44, height: 88).contentShape(.rect) }.accessibilityLabel(L("Назад")).opacity(s.at > 0 ? 1 : 0).disabled(s.at == 0)
            Spacer()
            Button { next() } label: { Image(systemName: "chevron.right").frame(width: 44, height: 88).contentShape(.rect) }.accessibilityLabel(L("Дальше")).opacity(s.last ? 0 : 1).disabled(s.last)
        }
        .buttonStyle(PlainPress()).font(.system(size: 18, weight: .semibold)).foregroundStyle(Color.text3).frame(maxHeight: .infinity)
    }
}

/// Полоска карточки вверху: прошедшие полные, у нынешней идёт время.
private struct RecapStrip: View {
    enum Mark { case done, now, ahead }
    let clock: RecapClock
    let state: Mark
    var body: some View {
        let part = state == .done ? 1 : state == .now ? clock.part : 0
        Capsule().fill(.white.opacity(0.24)).frame(height: Metrics.scale > 1 ? 6 : 3)
            .overlay { GeometryReader { g in Rectangle().fill(Color.amber).frame(width: g.size.width * part) } }.clipShape(.capsule)
    }
}
