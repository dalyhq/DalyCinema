import SwiftUI

struct HomeScreen: View {
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    @State private var model = HomeModel()

    var body: some View {
        Group {
            if !model.ready { LoadingView() } else if !model.slides.isEmpty || !model.rows.isEmpty { content } else if let e = model.error {
                MessageView(symbol: "wifi.exclamationmark", title: L("Не загрузилось"), text: e, action: (L("Повторить"), { Task { await model.load(app) } }))
            } else { EmptyHome(model: model) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.page)
        .task(id: app.revision) { await model.load(app) }
        .watchesRooms()
        #if os(iOS) || os(visionOS)
        .toolbarBackground(.hidden, for: .navigationBar)
        .toolbar {
            ToolbarItem(placement: .topBarLeading) { Logo(size: 17).fixedSize() }.plainBackground()
            ToolbarItem(placement: .topBarTrailing) { NoticeBell() }
            ToolbarItem(placement: .topBarTrailing) {
                Button { open(.settings) } label: { Avatar(name: app.me?.name ?? "", url: app.me?.avatarUrl, size: 30) }.accessibilityLabel(L("Настройки и аккаунт"))
            }
        }
        .navigationBarTitleDisplayMode(.inline)
        #else
        .navigationTitle(L("Главная"))
        .toolbar { ToolbarItem(placement: .primaryAction) { NoticeBell() } }
        #endif
    }

    private var content: some View {
        GeometryReader { g in
            let compact = g.size.width < 600
            let full = g.size.height + g.safeAreaInsets.top
            let slides = model.slides
            ScrollView {
                VStack(alignment: .leading, spacing: compact ? 32 : 40) {
                    if !slides.isEmpty {
                        Billboard(slides: slides, compact: compact, edges: g.safeAreaInsets, width: g.fullWidth, height: compact ? min(full * 0.66, g.size.width * 1.5) : min(full, max(460, full * 0.74)))
                            .padding(.leading, -g.safeAreaInsets.leading).padding(.trailing, -g.safeAreaInsets.trailing)
                    }
                    if let r = model.recap, !app.recapped.contains(r.year) { RecapInviteCard(invite: r, compact: compact).transition(.opacity) }
                    RoomShelf()
                    RowsView(rows: model.rows)
                    ExploreNote(closed: model.closed)
                }
                .animation(.easeOut(duration: 0.24), value: app.recapped)
                .padding(.bottom, 40)
                .padding(.top, slides.isEmpty ? g.safeAreaInsets.top + 12 : 0)
            }
            .refreshable { await model.load(app) }
            .cleanTop()
            .ignoresSafeArea(edges: .top)
        }
    }
}

/// Витрина: листается пальцем, точками и сама, пока её не тронули и на неё смотрят.
private struct Billboard: View {
    let slides: [Slide]
    let compact: Bool
    let edges: EdgeInsets
    let width: CGFloat
    let height: CGFloat
    @Environment(AppModel.self) private var app
    @Environment(\.accessibilityReduceMotion) private var calm
    @State private var at: String?
    @State private var picked = false
    @State private var seen = true

    private var index: Int { slides.firstIndex { $0.id == at } ?? 0 }
    private var rolling: Bool { slides.count > 1 && !picked && seen && !calm && !app.playerVisible }

    var body: some View {
        ScrollView(.horizontal) {
            // Кадров до шести: все сразу, чтобы следующий не мигнул чёрным
            HStack(spacing: 0) {
                ForEach(slides) { s in
                    Hero(card: s.card, height: height, width: width, edges: edges) {
                        VStack(alignment: .leading, spacing: 12) {
                            SlideText(slide: s, size: compact || height < 460 ? 38 : 60, logo: .title(compact: compact, low: height < 460, width: width))
                            SlideActions(slide: s, compact: compact).padding(.top, 8)
                        }
                        .foregroundStyle(Color.text1)
                        .frame(maxWidth: 640, alignment: .leading)
                        .padding(.bottom, compact && slides.count > 1 ? 22 : 0)
                    }
                    .accessibilityElement(children: .contain)
                }
            }
            .scrollTargetLayout()
        }
        .scrollIndicators(.hidden)
        .scrollTargetBehavior(.paging)
        .scrollPosition(id: $at)
        .onScrollPhaseChange { if $1 == .interacting { picked = true } }
        .frame(width: width)
        .overlay(alignment: compact ? .bottom : .bottomTrailing) {
            if slides.count > 1 {
                if compact { SlideDots(slides: slides, current: slides[index].id).padding(.bottom, 6) } else { pages.padding(.trailing, Metrics.pad + edges.trailing) }
            }
        }
        .onScrollVisibilityChange(threshold: 0.5) { seen = $0 }
        .task(id: [slides[index].id, String(rolling)]) {
            guard rolling, (try? await Task.sleep(for: .seconds(9))) != nil else { return }
            go(index + 1)
        }
    }

    private var pages: some View {
        HStack(spacing: 6) {
            Button { picked = true; go(index - 1) } label: { Image(systemName: "chevron.left").frame(width: Metrics.touch, height: Metrics.touch) }.accessibilityLabel(L("Предыдущий кадр"))
            SlideDots(slides: slides, current: slides[index].id)
            Button { picked = true; go(index + 1) } label: { Image(systemName: "chevron.right").frame(width: Metrics.touch, height: Metrics.touch) }.accessibilityLabel(L("Следующий кадр"))
        }
        .buttonStyle(PlainPress()).font(.system(size: 15, weight: .semibold)).foregroundStyle(Color.text2)
        .padding(.bottom, 12)
    }

    private func go(_ n: Int) {
        withAnimation(calm ? nil : .easeInOut(duration: 0.5)) { at = slides[(n + slides.count) % slides.count].id }
    }
}

/// Кадр во всю ширину, уходящий в темноту; содержимое — внизу.
struct Hero<Content: View>: View {
    let card: TitleCard
    /// Не ниже этого
    let height: CGFloat
    let width: CGFloat
    /// Шапка, вырез и панель сбоку: кадр под них заходит, содержимое — нет
    var edges = EdgeInsets()
    @ViewBuilder let content: Content
    var body: some View {
        content.padding(.horizontal, Metrics.pad).padding(.bottom, 12)
            // Не помещается — растёт кадр, а под шапку текст не заезжает
            .padding(EdgeInsets(top: edges.top + 8, leading: edges.leading, bottom: 0, trailing: edges.trailing))
            .frame(minHeight: height, maxHeight: .infinity, alignment: .bottomLeading)
            .frame(width: width, alignment: .leading)
            .background {
                #if os(visionOS)
                // Стекло не чёрное: кадр не темнеет к краю, а растворяется в окне
                ZStack {
                    RemoteImage(path: card.backdrop ?? card.poster, width: width, symbol: false).allowsHitTesting(false)
                    LinearGradient(stops: [.init(color: .black.opacity(0.7), location: 0), .init(color: .black.opacity(0.52), location: 0.4), .init(color: .clear, location: 0.75)], startPoint: .leading, endPoint: .trailing)
                        .allowsHitTesting(false)
                }
                .mask { LinearGradient(stops: [.init(color: .clear, location: 0), .init(color: .black.opacity(0.5), location: 0.2), .init(color: .black, location: 0.5)], startPoint: .bottom, endPoint: .top) }
                #else
                ZStack {
                    RemoteImage(path: card.backdrop ?? card.poster, width: width, symbol: false).brightness(-0.05)
                        // Обрезанные края кадра всё равно ловят нажатия и закрыли бы кнопки соседнего
                        .allowsHitTesting(false)
                    Scrim(side: width >= 600)
                    LinearGradient(colors: [.black.opacity(0.55), .clear], startPoint: .top, endPoint: .bottom).frame(height: 140).frame(maxHeight: .infinity, alignment: .top)
                        .allowsHitTesting(false)
                }
                #endif
            }
    }
}

extension CGSize {
    /// Сколько места на кадре отдано названию-картинке: как на сайте
    static func title(compact: Bool, low: Bool, width: CGFloat) -> CGSize {
        compact ? CGSize(width: width * 0.68, height: 96) : low ? CGSize(width: 320, height: 84) : CGSize(width: 480, height: 150)
    }
}

extension GeometryProxy {
    /// Ширина вместе с вырезом и панелью сбоку
    var fullWidth: CGFloat { size.width + safeAreaInsets.leading + safeAreaInsets.trailing }

    /// Сгиб полураскрытого iPhone Duo вместе с полями вокруг него. У раскрытого полностью и у остальных устройств — нет
    var fold: CGRect? {
        #if os(iOS) && compiler(>=6.4)
        if #available(iOS 27.1, *) { return reservedRegions(kind: .division).first(where: \.isActive)?.frame }
        #endif
        return nil
    }
}

extension View {
    /// Кадр доходит до верха экрана: системная тень под шапкой легла бы на него полосой.
    /// Она появляется, когда под шапку заезжает текст.
    func cleanTop() -> some View { modifier(CleanTop()) }
}
private struct CleanTop: ViewModifier {
    @State private var scrolled = false
    func body(content: Content) -> some View {
        let watched = content.onScrollGeometryChange(for: Bool.self) { $0.contentOffset.y > 120 } action: { scrolled = $1 }
            // Название уже написано на кадре: в шапке окна оно нужно, когда кадр уехал
            #if os(macOS)
            .toolbar(removing: scrolled ? nil : .title)
            .toolbarBackgroundVisibility(scrolled ? .automatic : .hidden, for: .windowToolbar)
            #endif
        #if os(visionOS)
        watched
        #else
        if #available(iOS 26, macOS 26, *) {
            watched.scrollEdgeEffectStyle(.soft, for: .top).scrollEdgeEffectHidden(!scrolled, for: .top)
        } else { watched }
        #endif
    }
}

#if os(iOS) || os(visionOS)
extension ToolbarContent {
    /// Знак в шапке — не кнопка: стеклянная подложка новых систем ему не нужна
    @ToolbarContentBuilder func plainBackground() -> some ToolbarContent {
        #if os(visionOS)
        self
        #else
        if #available(iOS 26, *) { self.sharedBackgroundVisibility(.hidden) } else { self }
        #endif
    }
}
#endif
