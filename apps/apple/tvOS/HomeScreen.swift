import SwiftUI

/// Кадр во весь экран меняется вслед за фокусом. Прежний держится, пока не готов следующий: смена без чёрной вспышки.
struct Backdrop: View {
    let path: String?
    var dim = 0.0
    @Environment(AppModel.self) private var app
    @State private var image: (url: URL, frame: CGImage)?
    private var url: URL? { app.api?.image(path, width: 3840) }
    var body: some View {
        ZStack {
            Color.black
            if let image {
                Color.clear.overlay { Image(decorative: image.frame, scale: 1).resizable().scaledToFill() }.clipped().id(image.url).transition(.opacity)
            }
            Scrim(side: true)
            Color.black.opacity(dim)
        }
        .animation(.easeOut(duration: 0.3), value: dim)
        .ignoresSafeArea()
        .accessibilityHidden(true)
        .task(id: url) {
            let next: (URL, CGImage)? = if let url, let frame = await ImageStore.shared.image(url) { (url, frame) } else { nil }
            if !Task.isCancelled { withAnimation(.easeInOut(duration: 0.45)) { image = next } }
        }
    }
}

struct HomeScreen: View {
    private enum Turn { case back, forward }
    @Environment(AppModel.self) private var app
    @Environment(\.accessibilityReduceMotion) private var calm
    @State private var model = HomeModel()
    @State private var at: String?
    /// Листали сами: витрина остаётся на выбранном кадре
    @State private var picked = false
    /// Фокус на полках, а не на витрине
    @State private var below = false
    @State private var focused: String?
    /// Фон меняется не на каждый шаг фокуса, а когда на карточке остановились
    @State private var shown: String?
    @FocusState private var hero: Bool
    @FocusState private var main: Bool
    @FocusState private var turn: Turn?

    private var slides: [Slide] { model.slides }
    private var index: Int { slides.firstIndex { $0.id == at } ?? 0 }
    private var slide: Slide? { slides.isEmpty ? nil : slides[index] }
    /// Под пальцем кадр не меняется: листается сама, только пока фокус в меню сверху
    private var rolling: Bool { slides.count > 1 && !picked && !below && !hero && turn == nil && !calm && !app.playerVisible }

    var body: some View {
        Group {
            if !model.ready { LoadingView() } else if !slides.isEmpty || !model.rows.isEmpty { content } else if let e = model.error {
                MessageView(symbol: "wifi.exclamationmark", title: L("Не загрузилось"), text: e, action: (L("Повторить"), { Task { await model.load(app) } }))
            } else { EmptyHome(model: model) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background { Backdrop(path: (below ? shown : nil) ?? slide?.card.backdrop, dim: below ? 0.35 : 0) }
        .task(id: app.revision) { await model.load(app) }
        .watchesRooms()
        .task(id: focused) {
            if (try? await Task.sleep(for: .milliseconds(280))) != nil { shown = focused }
        }
        .task(id: [slide?.id, String(rolling)]) {
            guard rolling, (try? await Task.sleep(for: .seconds(9))) != nil else { return }
            go(index + 1)
        }
    }

    private var content: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 34) {
                if let slide {
                    spot(slide).frame(height: 720, alignment: .bottomLeading).frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, Metrics.pad).focusSection()
                        // Из меню и с полок — на главное действие, а не на ближайшую кнопку
                        .defaultFocus($main, true, priority: .userInitiated)
                }
                if let r = model.recap, !app.recapped.contains(r.year) { RecapInviteCard(invite: r) { below = true; focused = $0 }.transition(.opacity) }
                RoomShelf { below = true; focused = $0 }
                RowsView(rows: model.rows) { below = true; focused = $0 }
                ExploreNote(closed: model.closed)
            }
            .animation(.easeOut(duration: 0.24), value: app.recapped)
            .padding(.bottom, 60)
        }
        .scrollClipDisabled()
        .ignoresSafeArea(edges: .horizontal)
        .onChange(of: hero) { if $1 { below = false; focused = nil } }
        .onChange(of: turn) {
            guard let t = $1 else { return }
            picked = true
            go(index + (t == .forward ? 1 : -1))
            main = true
        }
    }

    private func go(_ n: Int) { at = slides[(n + slides.count) % slides.count].id }

    private func spot(_ s: Slide) -> some View {
        VStack(alignment: .leading, spacing: 20) {
            VStack(alignment: .leading, spacing: 20) { SlideText(slide: s, size: 50, logo: CGSize(width: 760, height: 220)) }
                .frame(maxWidth: 1100, alignment: .leading).id(s.id).transition(.opacity)
            HStack(spacing: 24) {
                SlideActions(slide: s, focus: $main).focused($hero)
                if slides.count > 1 {
                    edge(.forward, "chevron.right", L("Следующий кадр"))
                    Spacer()
                    SlideDots(slides: slides, current: s.id)
                }
            }
            .padding(.top, 14)
            .background(alignment: .leading) { if slides.count > 1 { edge(.back, "chevron.left", L("Предыдущий кадр")).offset(x: -56) } }
        }
        .foregroundStyle(Color.text1)
        .animation(.easeInOut(duration: 0.3), value: s.id)
    }

    /// Шаг вбок за крайнюю кнопку листает витрину. Снизу и сверху сюда не попасть: место открывается, когда фокус уже на кнопках.
    private func edge(_ t: Turn, _ symbol: String, _ label: String) -> some View {
        Image(systemName: symbol).font(.system(size: 26, weight: .semibold)).foregroundStyle(Color.text3).frame(width: 44, height: 70)
            .focusable(hero || turn != nil).focused($turn, equals: t).accessibilityLabel(label)
    }
}
