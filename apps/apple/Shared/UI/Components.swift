import SwiftUI

// MARK: Кнопки

/// Главное действие: единственная янтарная кнопка на экране.
struct PlayButtonStyle: ButtonStyle {
    var wide = false
    var compact = false
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration, wide: wide, compact: compact) }

    private struct Face: View {
        let configuration: Configuration
        let wide: Bool
        let compact: Bool
        @Environment(\.isFocused) private var focused
        @Environment(\.isEnabled) private var enabled
        var body: some View {
            configuration.label
                .font(.onest(compact ? 14 : 16, .semibold))
                .lineLimit(1)
                .padding(.horizontal, (compact ? 16 : 22) * Metrics.scale)
                .frame(maxWidth: wide ? .infinity : nil, minHeight: (compact ? 44 : Metrics.button) * (Metrics.scale > 1 ? 1.4 : 1))
                .foregroundStyle(Color.onAmber)
                .background(Color.amber, in: .rect(cornerRadius: Metrics.corner))
                .contentShape(.rect(cornerRadius: Metrics.corner))
                .gaze(cornerRadius: Metrics.corner)
                .opacity(enabled ? 1 : 0.5)
                .tvFocus(focused, pressed: configuration.isPressed)
        }
    }
}

struct GhostButtonStyle: ButtonStyle {
    var wide = false
    var compact = false
    func makeBody(configuration: Configuration) -> some View { Face(configuration: configuration, wide: wide, compact: compact) }

    private struct Face: View {
        let configuration: Configuration
        let wide: Bool
        let compact: Bool
        @Environment(\.isFocused) private var focused
        @State private var hover = false
        var body: some View {
            let lit = focused && Metrics.scale > 1
            configuration.label
                .font(.onest(compact ? 14 : 15, .semibold))
                .lineLimit(1)
                .padding(.horizontal, (compact ? 14 : 18) * Metrics.scale)
                .frame(maxWidth: wide ? .infinity : nil, minHeight: (compact ? 44 : Metrics.button) * (Metrics.scale > 1 ? 1.4 : 1))
                .foregroundStyle(lit ? Color.black : .text1)
                .background(lit ? Color.text1 : hover ? .fill3 : .fill2, in: .rect(cornerRadius: Metrics.corner))
                .contentShape(.rect(cornerRadius: Metrics.corner))
                .gaze(cornerRadius: Metrics.corner)
                .tvFocus(focused, pressed: configuration.isPressed)
            #if !os(tvOS)
                .onHover { hover = $0 }
            #endif
        }
    }
}

/// Кнопка без вида: гаснет при нажатии.
struct PlainPress: ButtonStyle {
    /// Карточка сама отвечает на взгляд: вторая подсветка ей не нужна
    var gazed = true
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.contentShape(.rect).gaze(cornerRadius: 12, gazed).opacity(configuration.isPressed ? 0.6 : 1)
    }
}

extension View {
    /// Подсветка под взглядом: на Vision Pro её рисует сама система, приложению о взгляде не говорят.
    @ViewBuilder func gaze(cornerRadius r: CGFloat, _ on: Bool = true) -> some View {
        #if os(visionOS)
        contentShape(.hoverEffect, .rect(cornerRadius: r)).hoverEffect(.highlight, isEnabled: on)
        #else
        self
        #endif
    }
    /// Картинка приподнимается навстречу взгляду.
    @ViewBuilder func gazeLift(cornerRadius r: CGFloat) -> some View {
        #if os(visionOS)
        contentShape(.hoverEffect, .rect(cornerRadius: r)).hoverEffect(.lift)
        #else
        self
        #endif
    }
}

extension View {
    /// Подъём в фокусе на телевизоре, лёгкое сжатие при нажатии везде.
    func tvFocus(_ focused: Bool, pressed: Bool) -> some View {
        #if os(tvOS)
        scaleEffect(pressed ? 1 : focused ? 1.06 : 1)
            .shadow(color: .black.opacity(focused ? 0.6 : 0), radius: 24, y: 12)
            .animation(.easeOut(duration: 0.18), value: focused)
        #else
        scaleEffect(pressed ? 0.98 : 1).animation(.easeOut(duration: 0.12), value: pressed)
        #endif
    }
}

#if !os(tvOS)
/// Действие в ряду под главной кнопкой: на телефоне значок с подписью, на iPad и Mac — один значок.
struct RowAction: View {
    let symbol: String
    let text: String
    var on = false
    let compact: Bool
    let run: () -> Void
    var body: some View {
        Button(action: run) { RowActionLabel(symbol: symbol, text: text, on: on, compact: compact) }
            .buttonStyle(PlainPress()).help(text).accessibilityLabel(text).accessibilityAddTraits(on ? .isSelected : [])
    }
}
struct RowActionLabel: View {
    let symbol: String
    let text: String
    var on = false
    let compact: Bool
    @State private var hover = false
    var body: some View {
        let icon = Image(systemName: symbol).font(.system(size: compact ? 21 : 18, weight: .medium)).foregroundStyle(on ? Color.amber : .text1)
        if compact {
            VStack(spacing: 5) {
                icon.frame(height: 24)
                Text(text).font(.onest(12, .medium, relativeTo: .caption)).foregroundStyle(Color.text2).lineLimit(1).minimumScaleFactor(0.7).padding(.horizontal, 3)
            }
            .frame(maxWidth: .infinity, minHeight: 56).contentShape(.rect)
        } else {
            icon.frame(width: Metrics.button, height: Metrics.button).background(hover ? Color.fill3 : .fill2, in: .circle).contentShape(.circle).onHover { hover = $0 }
        }
    }
}
#endif

// MARK: Мелочи

struct ProgressLine: View {
    let value: Double
    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(.white.opacity(0.24))
                Capsule().fill(Color.amber).frame(width: max(g.size.height, g.size.width * min(1, max(0, value))))
            }
        }
        .frame(height: Metrics.scale > 1 ? 6 : 3)
        .accessibilityHidden(true)
    }
}

struct Badge: View {
    let text: String
    var off = false
    var body: some View {
        Text(text).font(.onestFixed(11, .semibold)).foregroundStyle(off ? Color.text4 : .text2)
            .padding(.horizontal, 7 * Metrics.scale).frame(height: 20 * Metrics.scale)
            .overlay(RoundedRectangle(cornerRadius: 4 * Metrics.scale).strokeBorder(Color.line, style: .init(lineWidth: 1, dash: off ? [3, 2] : [])))
            .fixedSize()
    }
}

struct Rating: View {
    let value: Double
    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: "star.fill").imageScale(.small)
            Text(Format.rating(value))
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(L("Оценка \(Format.rating(value))"))
    }
}

struct MetaLine: View {
    let card: TitleCard
    var genres = 2
    var body: some View {
        HStack(spacing: 8 * Metrics.scale) {
            if let r = card.rating, r > 0 { Rating(value: r) }
            Text(Format.meta(card, genres: genres)).lineLimit(2)
        }
        .font(.onest(14, relativeTo: .subheadline))
        .foregroundStyle(Color.text2)
    }
}

/// Затемнение кадра под текст: только к чёрному.
struct Scrim: View {
    var side = true
    var body: some View {
        ZStack {
            LinearGradient(stops: [.init(color: .black, location: 0), .init(color: .black.opacity(0.84), location: 0.24),
                                   .init(color: .black.opacity(0.4), location: 0.5), .init(color: .clear, location: 0.78)], startPoint: .bottom, endPoint: .top)
            if side {
                LinearGradient(stops: [.init(color: .black.opacity(0.8), location: 0), .init(color: .black.opacity(0.4), location: 0.38),
                                       .init(color: .clear, location: 0.66)], startPoint: .leading, endPoint: .trailing)
            }
        }
        .allowsHitTesting(false)
    }
}

// MARK: Состояния

struct LoadingView: View {
    var body: some View {
        ProgressView().controlSize(.large).tint(.text2)
            .frame(maxWidth: .infinity, maxHeight: .infinity).accessibilityLabel(L("Загрузка"))
    }
}

/// Сервер ждёт участников раздачи: видно, почему долго, и можно уйти.
struct PeersWait: View {
    let cancel: () -> Void
    var body: some View {
        VStack(spacing: 12 * Metrics.scale) {
            ProgressView().controlSize(.large).tint(.white)
            Text(L("Ищем участников…")).font(.onestFixed(16, .semibold)).foregroundStyle(Color.text1)
            Text(L("Раздача открывается до\u{00A0}минуты")).font(.onestFixed(13)).foregroundStyle(Color.text2)
            Button(L("Отмена"), action: cancel).buttonStyle(GhostButtonStyle(compact: true)).padding(.top, 4)
        }
    }
}

struct MessageView: View {
    let symbol: String
    let title: String
    var text: String?
    var action: (label: String, run: () -> Void)?
    var body: some View {
        VStack(spacing: 12 * Metrics.scale) {
            Image(systemName: symbol).font(.system(size: 38 * Metrics.scale, weight: .light)).foregroundStyle(Color.text3)
            Text(title).font(.onest(20, .semibold, relativeTo: .title3)).foregroundStyle(Color.text1)
            if let text { Text(text).font(.onest(15)).foregroundStyle(Color.text2) }
            if let action {
                Button(action.label, action: action.run).buttonStyle(GhostButtonStyle()).padding(.top, 8)
            }
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: 440 * Metrics.scale)
        .padding(Metrics.pad)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// Содержимое, ожидание или ошибка с повтором.
struct Loadable<T: Sendable, Content: View>: View {
    let loader: Loader<T>
    let retry: () -> Void
    @ViewBuilder let content: (T) -> Content
    var body: some View {
        if let v = loader.value { content(v) } else if let e = loader.error {
            MessageView(symbol: "wifi.exclamationmark", title: L("Не загрузилось"), text: e, action: (L("Повторить"), retry))
        } else { LoadingView() }
    }
}

struct ToastView: View {
    let text: String
    var body: some View {
        Text(text).font(.onest(14, .medium)).foregroundStyle(Color.text1)
            .padding(.horizontal, 18 * Metrics.scale).padding(.vertical, 12 * Metrics.scale)
            #if os(visionOS)
            .glassBackgroundEffect(in: .capsule)
            #else
            .background(.black, in: .rect(cornerRadius: 10 * Metrics.scale))
            .overlay(RoundedRectangle(cornerRadius: 10 * Metrics.scale).strokeBorder(Color.line))
            .shadow(color: .black.opacity(0.6), radius: 20, y: 10)
            #endif
            .padding(.horizontal, 16)
            .accessibilityAddTraits(.isStaticText)
    }
}

extension View {
    /// Короткие сообщения поверх экрана. Плеер на iPhone и телевизоре — отдельное окно, и ему нужны свои
    func toasts(_ app: AppModel, bottom: CGFloat) -> some View {
        overlay(alignment: .bottom) {
            if let t = app.toast { ToastView(text: t.text).padding(.bottom, bottom).transition(.move(edge: .bottom).combined(with: .opacity)).id(t.id) }
        }
        .animation(.easeOut(duration: 0.24), value: app.toast)
    }
}

// MARK: Карточки

/// Подпись под карточкой: одна строка названия и одна — подробностей.
struct CardText: View {
    let title: String
    let sub: String?
    var dub: DubMark?
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.onest(14, .medium, relativeTo: .subheadline)).foregroundStyle(Color.text1)
            Group {
                if let dub { Text("\(sub.map { "\($0) · " } ?? "")\(dub.note)") } else if let sub, !sub.isEmpty { Text(sub) }
            }
            .font(.onest(12, relativeTo: .caption)).foregroundStyle(Color.text3)
        }
        .lineLimit(1)
    }
}

/// Карточка: картинка, подпись, наведение и фокус по правилам платформы.
struct MediaCard<Overlay: View>: View {
    let image: String?
    let width: CGFloat
    let aspect: CGFloat
    let title: String
    let sub: String?
    var label: String?
    var dub: DubMark?
    var veiled = false
    var onFocus: (() -> Void)?
    let action: () -> Void
    @ViewBuilder var overlay: Overlay
    @State private var hover = false
    #if os(tvOS)
    @FocusState private var focused: Bool
    #endif

    var body: some View {
        #if os(tvOS)
        VStack(alignment: .leading, spacing: 18) {
            Button(action: action) { art }.buttonStyle(.card).focused($focused)
                .accessibilityLabel(label ?? [title, sub].compactMap(\.self).joined(separator: ", "))
            CardText(title: title, sub: sub, dub: dub).frame(width: width, alignment: .leading).opacity(focused ? 1 : 0.7).accessibilityHidden(true)
        }
        .onChange(of: focused) { if $1 { onFocus?() } }
        #else
        Button(action: action) {
            VStack(alignment: .leading, spacing: 9) {
                art.overlay { Color.white.opacity(hover ? 0.1 : 0) }.clipShape(.rect(cornerRadius: Metrics.radius)).gazeLift(cornerRadius: Metrics.radius)
                CardText(title: title, sub: sub, dub: dub).frame(width: width, alignment: .leading)
            }
        }
        .buttonStyle(PlainPress(gazed: false))
        .onHover { h in withAnimation(.easeOut(duration: 0.16)) { hover = h } }
        .accessibilityLabel(label ?? [title, sub].compactMap(\.self).joined(separator: ", "))
        #endif
    }

    private var art: some View {
        RemoteImage(path: image, width: width).frame(width: width, height: width / aspect).veiled(veiled).overlay { overlay }
    }
}

/// Карточка в фокусе отдаёт кадр для фона
typealias BackdropFocus = (String?) -> Void

struct PosterCard: View {
    let card: TitleCard
    var width = Metrics.poster
    var still = false
    var onFocus: BackdropFocus?
    /// Карточка внутри подборки: её можно оттуда убрать
    var onRemove: (() -> Void)?
    @Environment(\.open) private var open
    var body: some View {
        MediaCard(image: still ? card.backdrop ?? card.poster : card.poster ?? card.backdrop, width: width, aspect: still ? 16 / 9 : 2 / 3,
                  title: card.title, sub: card.dub == nil ? Format.short(card) : card.year.map(String.init), label: card.dub.map { "\(card.title), \(Format.short(card)), \($0.label)" }, dub: card.dub, onFocus: { onFocus?(card.backdrop) }, action: { open(.title(card.id, card: card)) }) {
            if card.watched {
                Image(systemName: "checkmark.circle.fill").foregroundStyle(.white, .black.opacity(0.6)).font(.system(size: 18 * Metrics.scale))
                    .padding(8 * Metrics.scale).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
            }
        }
        .glance(GlanceItem(card: card)) { TitleMenu(card: card, onRemove: onRemove) }
    }
}

struct ContinueCard: View {
    let item: ContinueItem
    var width = Metrics.still
    var onFocus: BackdropFocus?
    @Environment(AppModel.self) private var app
    private var sub: String {
        let place = Format.place(item.target)
        let left = item.target.state == .next ? L("следующая серия") : Format.left(item.target.leftMs)
        return [place, left].compactMap(\.self).joined(separator: " · ")
    }
    var body: some View {
        // Кадр следующей серии — уже спойлер: вместо него общий кадр тайтла
        let hidden = app.hides(item.target)
        MediaCard(image: hidden ? item.title.backdrop ?? item.still : item.still ?? item.title.backdrop, width: width, aspect: 16 / 9, title: item.title.title, sub: sub,
                  label: L("Продолжить: \(item.title.title), \(sub)"), veiled: hidden && item.title.backdrop == nil, onFocus: { onFocus?(item.title.backdrop) }, action: { app.play(item.target) }) {
            ZStack {
                Image(systemName: "play.fill").font(.system(size: 26 * Metrics.scale)).foregroundStyle(.white.opacity(0.92)).shadow(radius: 10)
                if item.target.positionMs > 0 {
                    ProgressLine(value: item.target.progress).padding(10 * Metrics.scale).frame(maxHeight: .infinity, alignment: .bottom)
                }
            }
        }
        .glance(GlanceItem(card: item.title, target: item.target)) { ContinueMenu(item: item) }
    }
}

struct ContinueMenu: View {
    let item: ContinueItem
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    var body: some View {
        Button(L("Продолжить"), systemImage: "play") { app.play(item.target) }
        RecallMenuButton(target: item.target, title: item.title.title)
        Button(L("Подробнее"), systemImage: "info.circle") { open(.title(item.title.id, card: item.title)) }
        Button(L("Отметить просмотренным"), systemImage: "checkmark.circle") {
            Task { await app.setWatched(item.title.id, true, episodeId: item.target.episodeId) }
        }
        Button(L("Убрать из «Продолжить»"), systemImage: "xmark.circle") { Task { await app.hideFromContinue(item.title.id) } }
    }
}

struct TitleMenu: View {
    #if os(visionOS)
    @Environment(\.openWindow) private var openWindow
    #endif
    let card: TitleCard
    var onRemove: (() -> Void)?
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    var body: some View {
        Button(L("Смотреть"), systemImage: "play") { app.play(PlaybackRequest(titleId: card.id)) }
        Button(L("Подробнее"), systemImage: "info.circle") { open(.title(card.id, card: card)) }
        let listed = app.inList(card), liked = app.liked(card.id, card.liked)
        Button(listed ? L("Убрать из списка") : L("В список"), systemImage: listed ? "minus" : "plus") { Task { _ = await app.setInList(card.id, !listed) } }
        Button(liked ? L("Больше не нравится") : L("Нравится"), systemImage: liked ? "hand.thumbsup.fill" : "hand.thumbsup") {
            Task { await app.toggleLike(GlanceItem(card: card), liked) }
        }
        Button(card.watched ? L("Снять отметку о просмотре") : L("Отметить просмотренным"), systemImage: "checkmark.circle") {
            Task { await app.setWatched(card.id, !card.watched) }
        }
        #if os(visionOS)
        Button(L("Открыть в\u{00A0}новом окне"), systemImage: "macwindow.badge.plus") { openWindow(value: TitleWindow(id: card.id)) }
        #endif
        #if !os(tvOS)
        Button(L("В\u{00A0}подборку…"), systemImage: "rectangle.stack.badge.plus") { app.collecting = card }
        #endif
        if let onRemove { Button(L("Убрать из\u{00A0}подборки"), systemImage: "minus.circle", action: onRemove) }
    }
}

struct PersonView: View {
    let person: Person
    @Environment(\.open) private var open
    private var side: CGFloat { 88 * Metrics.scale }
    var body: some View {
        Button { open(.person(person.id, name: person.name)) } label: {
            VStack(spacing: 4) {
                Group {
                    if person.photo == nil {
                        Color.ink3.overlay(Text(person.name.split(separator: " ").prefix(2).compactMap(\.first).map(String.init).joined())
                            .font(.onestFixed(24, .semibold)).foregroundStyle(Color.text3))
                    } else { RemoteImage(path: person.photo, width: side) }
                }
                .frame(width: side, height: side).clipShape(.circle).padding(.bottom, 6)
                Text(person.name).font(.onest(13, .medium, relativeTo: .footnote)).foregroundStyle(Color.text1).lineLimit(2)
                if let r = person.role ?? person.job { Text(r).font(.onest(12, relativeTo: .caption)).foregroundStyle(Color.text3).lineLimit(2) }
            }
            .multilineTextAlignment(.center)
            .frame(width: side + 16 * Metrics.scale, alignment: .top)
        }
        #if os(tvOS)
        .buttonStyle(.borderless)
        #else
        .buttonStyle(PlainPress())
        #endif
        .accessibilityElement(children: .combine)
    }
}

// MARK: Полки

struct ShelfHeader: View {
    let title: String
    var reason: String?
    /// Своя полка: рядом с названием — что с ней можно сделать
    var own: OwnShelf?
    var all: (() -> Void)?
    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.onest(20, .semibold, relativeTo: .title3)).foregroundStyle(Color.text1).accessibilityAddTraits(.isHeader)
                if let reason { Text(reason).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3) }
            }
            Spacer(minLength: 12)
            #if !os(tvOS)
            if let own { OwnShelfMenu(shelf: own) }
            if let all {
                Button(action: all) {
                    HStack(spacing: 3) { Text(L("Все")); Image(systemName: "chevron.right").imageScale(.small) }
                        .font(.onest(14, .medium, relativeTo: .subheadline)).foregroundStyle(Color.text2).frame(minWidth: 44, minHeight: 44, alignment: .trailing)
                }
                .buttonStyle(PlainPress()).accessibilityLabel(L("\(title): показать все"))
            }
            #endif
        }
        .padding(.horizontal, Metrics.pad)
    }
}

struct ShelfRow<Content: View>: View {
    @ViewBuilder let content: Content
    var body: some View {
        ScrollView(.horizontal) {
            LazyHStack(alignment: .top, spacing: Metrics.gap) { content }
                .padding(.horizontal, Metrics.pad)
                .padding(.vertical, Metrics.scale > 1 ? 30 : 0)
                .scrollTargetLayout()
        }
        .scrollIndicators(.hidden)
        #if os(tvOS)
        .scrollClipDisabled()
        .focusSection()
        #else
        .scrollTargetBehavior(.viewAligned(limitBehavior: .never))
        .contentMargins(.horizontal, 0, for: .scrollContent)
        #endif
    }
}

// MARK: Переходы

/// Открыть маршрут в текущем разделе.
struct OpenRoute: Sendable {
    var run: @MainActor @Sendable (Route) -> Void = { _ in }
    @MainActor func callAsFunction(_ r: Route) { run(r) }
    /// Есть что смотреть — обычная страница, нет — та же страница, пока сервер заводит тайтл
    @MainActor func callAsFunction(_ d: DiscoverItem, releases: Bool = false) {
        if d.available, let id = d.titleId { run(.title(id, card: TitleCard(d))) } else { run(.missing(d, releases: releases)) }
    }
}
extension EnvironmentValues { @Entry var open = OpenRoute() }

/// Раздел со своим стеком экранов.
struct Section_<Root: View>: View {
    var initial: Route?
    /// Главная открывает и то, на что нажали в уведомлении
    var jumps = false
    @Environment(AppModel.self) private var app
    @ViewBuilder let root: Root
    @State private var path: [Route] = []
    var body: some View {
        NavigationStack(path: $path) {
            root.navigationDestination(for: Route.self) { r in
                Group { switch r {
                case .title(let id, let card): TitleScreen(id: id, card: card)
                case .missing(let d, let releases): TitleScreen(d, releases: releases)
                case .explore(let id, let title, let scope): ExploreScreen(id: id, title: title, scope: scope)
                case .person(let id, let name): PersonScreen(id: id, name: name)
                case .list(let title, let query): ListScreen(title: title, query: query)
                case .settings: SettingsScreen()
                case .part(let p): SettingsPartScreen(part: p)
                case .blocked: BlockedScreen()
                case .problem: ProblemScreen()
                case .studios: StudiosScreen()
                case .own(let s): OwnShelfScreen(shelf: s)
                #if !os(tvOS)
                case .shelves: ShelvesScreen()
                #endif
                case .collection(let id, let title): CollectionScreen(id: id, title: title)
                case .saga(let id, let name): SagaScreen(id: id, name: name)
                case .requests: RequestsScreen()
                case .notices: NoticesScreen()
                case .friends: FriendsScreen()
                case .friend(let id, let name): FriendScreen(id: id, name: name)
                case .plugin(let id, let title, let path): PluginPageScreen(id: id, title: title, path: path)
                case .plugins: MyPluginsScreen()
                case .account(let id, let name): MyPluginScreen(id: id, name: name)
                case .pluginCatalog: PluginCatalogScreen()
                case .computers: ComputersScreen()
                #if !os(tvOS)
                case .push: PushScreen()
                case .downloads: DownloadsScreen()
                case .lists: ListsScreen()
                #endif
                #if os(macOS)
                case .agent: AgentScreen()
                #endif
                } }
                .onAppear { Trail.screen(r.kind) }
                // На Mac вложенный экран не видит окружения всего стека, и переход глубже молча терялся
                .environment(\.open, OpenRoute { path.append($0) })
                // Крупный заголовок остаётся разделам; у вложенных он наезжал на строки
                #if os(iOS) || os(visionOS)
                .navigationBarTitleDisplayMode(.inline)
                #endif
            }
        }
        .environment(\.open, OpenRoute { path.append($0) })
        .onAppear { if let initial, path.isEmpty { path = [initial] } }
        .onChange(of: app.jump, initial: true) {
            guard jumps, let r = app.jump else { return }
            path = [r]
            app.jump = nil
        }
    }
}
