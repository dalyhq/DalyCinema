#if os(macOS)
import SwiftUI

/// Развёрнутая карточка в окне одна.
@MainActor @Observable
final class GlanceCenter {
    struct Shown {
        let id: UUID
        let item: GlanceItem
        let menu: AnyView
        let open: OpenRoute
        let frame: CGRect
    }
    private(set) var shown: Shown?
    /// Карточка, на которой курсор
    private var over: UUID?
    /// Свернули клавишей: пока с карточки не уйдут, сама не откроется
    private var shut: UUID?
    private var wait: Task<Void, Never>?
    private var bye: Task<Void, Never>?
    private var scrolled = ContinuousClock.now - .seconds(1)
    private var monitor: Any?
    private var scrolling: Bool { ContinuousClock.now - scrolled < .milliseconds(200) }

    func enter(_ id: UUID, _ make: @escaping () -> Shown) {
        // Карточку под стоящий курсор подвинула прокрутка: человек её не выбирал
        if scrolling || shut == id { return }
        shut = nil
        if shown?.id == id { bye?.cancel() }
        if over == id { return }
        over = id
        wait?.cancel()
        guard shown?.id != id else { return }
        wait = Task {
            try? await Task.sleep(for: .milliseconds(600))
            while scrolling, !Task.isCancelled { try? await Task.sleep(for: .milliseconds(200)) }
            if !Task.isCancelled, over == id { bye?.cancel(); shown = make() }
        }
    }
    func leave(_ id: UUID) {
        if shut == id { shut = nil }
        if over == id { over = nil; wait?.cancel() }
        if shown?.id == id { leave() }
    }
    /// Курсор переходит с карточки на развёрнутую: на миг он нигде
    func leave() {
        bye?.cancel()
        bye = Task { try? await Task.sleep(for: .milliseconds(120)); if !Task.isCancelled { shown = nil } }
    }
    func stay() { bye?.cancel() }
    func close() { wait?.cancel(); bye?.cancel(); over = nil; shown = nil }
    func dismiss() { shut = shown?.id; close() }

    func watch() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.scrollWheel, .keyDown, .leftMouseDown, .rightMouseDown]) { e in
            let swallow = MainActor.assumeIsolated { self.heard(e) }
            return swallow ? nil : e
        }
    }
    func unwatch() { monitor.map(NSEvent.removeMonitor); monitor = nil; close() }
    private func heard(_ e: NSEvent) -> Bool {
        switch e.type {
        case .scrollWheel: scrolled = .now; close()
        // Нажали раньше, чем развернулась: человек уже выбрал
        case .leftMouseDown: wait?.cancel()
        case .keyDown:
            if e.keyCode == 53, shown != nil { dismiss(); return true }
            close()
        default: close()
        }
        return false
    }
}

struct GlanceHover: ViewModifier {
    /// Место карточки меняется с каждым кадром прокрутки: перерисовывать её из-за этого незачем
    private final class Place { var frame = CGRect.zero }
    let item: GlanceItem
    let menu: AnyView
    @Environment(GlanceCenter.self) private var center: GlanceCenter?
    @Environment(\.open) private var open
    @State private var id = UUID()
    @State private var place = Place()
    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { place.frame = $0 }
            .onContinuousHover { phase in
                switch phase {
                case .active: center?.enter(id) { .init(id: id, item: item, menu: menu, open: open, frame: place.frame) }
                case .ended: center?.leave(id)
                }
            }
            .onDisappear { center?.leave(id) }
    }
}

/// Слой поверх окна: внутри полки развёрнутую карточку обрезала бы прокрутка.
struct GlanceLayer: View {
    @Environment(GlanceCenter.self) private var center
    @Environment(\.accessibilityReduceMotion) private var calm
    @State private var height: CGFloat = 0
    private let gap: CGFloat = 12

    var body: some View {
        GeometryReader { g in
            if let s = center.shown {
                let origin = g.frame(in: .global).origin
                let w = max(360, s.frame.width * 1.1), tall = height > 0 ? height : 380
                let x = min(max(gap, s.frame.midX - origin.x - w / 2), max(gap, g.size.width - gap - w))
                let y = min(max(gap, s.frame.midY - origin.y - tall / 2), max(gap, g.size.height - gap - tall))
                GlanceCard(shown: s, width: w)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
                    .offset(x: x, y: y)
                    .id(s.id)
                    .transition(calm ? .opacity : .opacity.combined(with: .scale(scale: 0.94, anchor: UnitPoint(x: (x + w / 2) / g.size.width, y: (y + tall / 2) / g.size.height))))
            }
        }
        .animation(.easeOut(duration: 0.2), value: center.shown?.id)
        .onGeometryChange(for: CGSize.self) { $0.size } action: { _ in center.close() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)) { _ in center.close() }
        .onAppear { center.watch() }
        .onDisappear { center.unwatch() }
    }
}

struct GlanceCard: View {
    let shown: GlanceCenter.Shown
    let width: CGFloat
    @Environment(AppModel.self) private var app
    @Environment(GlanceCenter.self) private var center: GlanceCenter?
    @State private var glance: Glance?
    /// Развернулась под самым нажатием: оно предназначалось карточке, а не кнопке «Смотреть»
    @State private var ready = false
    @State private var busy = false

    private var item: GlanceItem { shown.item }
    private var id: String? { item.wide.map(app.titleId) ?? item.card.id }
    private var target: PlayTarget? { glance?.target ?? item.target }
    private var playable: Bool { glance.map { $0.target != nil } ?? item.wide?.available ?? true }
    private var listed: Bool { item.wide.map(app.inList) ?? app.inList(item.card) }
    private var liked: Bool { app.liked(id, glance?.card.liked ?? item.card.liked) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button { info() } label: { GlanceArt(item: item, glance: glance, width: width) }.buttonStyle(PlainPress()).accessibilityLabel(item.card.title)
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 4) {
                    main.frame(maxWidth: .infinity, alignment: .leading)
                    icon(listed ? "checkmark" : "plus", listed ? L("Убрать из списка") : L("В список")) {
                        if let d = item.wide { await app.toggleList(d) } else { _ = await app.setInList(item.card.id, !listed) }
                    }
                    icon(liked ? "hand.thumbsup.fill" : "hand.thumbsup", liked ? L("Больше не нравится") : L("Нравится"), on: liked) { await app.toggleLike(item, liked) }
                    Menu { shown.menu } label: { Image(systemName: "ellipsis").font(.system(size: 16, weight: .medium)).frame(width: 40, height: 40).contentShape(.rect) }
                        .menuStyleQuiet().tint(.text1).help(L("Ещё")).accessibilityLabel(L("Ещё"))
                }
                GlanceFacts(item: item, glance: glance)
                Button { info() } label: { HStack(spacing: 4) { Text(L("Подробнее")); Image(systemName: "chevron.right").imageScale(.small) } }.buttonStyle(TextButtonStyle())
            }
            .padding(.horizontal, 16).padding(.top, 14).padding(.bottom, 8)
        }
        .frame(width: width).background(Color.ink2).clipShape(.rect(cornerRadius: 10))
        .overlay { RoundedRectangle(cornerRadius: 10).strokeBorder(Color.line).allowsHitTesting(false) }
        .shadow(color: .black.opacity(0.6), radius: 24, y: 12)
        .environment(\.open, shown.open)
        .allowsHitTesting(ready)
        .onContinuousHover { phase in if case .active = phase { center?.stay() } else { center?.leave() } }
        .task {
            async let answer = app.glance(item)
            try? await Task.sleep(for: .milliseconds(260))
            ready = true
            let g = await answer
            if !Task.isCancelled { withAnimation(.easeOut(duration: 0.2)) { glance = g } }
        }
    }

    @ViewBuilder private var main: some View {
        if playable, let id {
            Button { center?.close(); target.map { app.play($0) } ?? app.play(PlaybackRequest(titleId: id)) } label: {
                Label(target.map(Format.play) ?? L("Смотреть"), systemImage: "play.fill")
            }
            .buttonStyle(PlayButtonStyle(compact: true))
        } else if app.me?.canFind == true, let d = item.wide {
            Button { center?.close(); shown.open(d, releases: true) } label: { Label(L("Найти раздачу"), systemImage: "magnifyingglass") }.buttonStyle(GhostButtonStyle(compact: true))
        }
    }
    private func info() {
        center?.close()
        if let d = item.wide { shown.open(d) } else { shown.open(.title(item.card.id, card: item.card)) }
    }
    private func icon(_ symbol: String, _ name: String, on: Bool = false, _ run: @escaping () async -> Void) -> some View {
        Button { busy = true; Task { await run(); busy = false } } label: {
            Image(systemName: symbol).font(.system(size: 16, weight: .medium)).foregroundStyle(on ? Color.amber : .text1).frame(width: 40, height: 40)
        }
        .buttonStyle(PlainPress()).disabled(busy).help(name).accessibilityLabel(name)
    }
}
#endif
