import SwiftUI

/// Шестерёнка плеера: то, что меняют редко. Строка говорит, что выбрано сейчас, варианты — на шаг глубже.
struct PlayerSettings: View {
    @Bindable var model: PlayerModel
    /// Под кадром на телефоне места больше, и строка выше
    var row: CGFloat = 44
    @State private var page: Page?

    enum Page: String { case picture = "Качество", upscale = "Улучшение", speed = "Скорость", sleep = "Таймер сна" }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let page { back(page); options(page) } else { list }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .animation(.easeOut(duration: 0.18), value: page)
    }

    @ViewBuilder private var list: some View {
        if !model.pictures.isEmpty { line(.picture, model.picture) }
        if model.upscale.fits { line(.upscale, model.upscale.chosen.mode.name) }
        line(.speed, speed(model.rate))
        if model.together == nil { line(.sleep, model.sleepLeftMs.map { Format.clock($0) } ?? Format.sleep(model.sleep)) }
        toggle(L("Заполнить экран"), Binding { model.filled } set: { if $0 != model.filled { model.surface.toggleFill() } })
        toggle(L("Статистика"), $model.showStats)
    }

    @ViewBuilder private func options(_ p: Page) -> some View {
        switch p {
        case .picture:
            let all = model.pictures
            ForEach(all.filter { !$0.squeezed }) { c in option(c.name, c.meta, on: c.on, c.pick) }
            if all.contains(where: \.squeezed) { note(L("Для\u{00A0}слабой сети")) }
            ForEach(all.filter(\.squeezed)) { c in option(c.name, on: c.on, c.pick) }
        case .upscale:
            let up = model.upscale, set = up.chosen
            note(up.why?.why ?? L("Дорисовывает кадр на\u{00A0}этом устройстве. Тратит больше заряда"))
            ForEach(UpscaleMode.allCases, id: \.self) { m in option(m.name, m == .auto && set.mode == .auto ? up.now?.net.model : m.net?.model, on: m == set.mode) { up.choose(m) } }
            if set.mode.cleans {
                toggle(L("Убирать шум и\u{00A0}размытие"), Binding { set.clean } set: { up.choose(clean: $0) })
                note(L("Для\u{00A0}старых и\u{00A0}сильно сжатых серий"), under: true)
            }
        case .speed:
            if model.together?.room != nil { note(L("В\u{00A0}комнате скорость общая")) }
            ForEach(PlayerModel.speeds, id: \.self) { r in option(speed(r), on: r == model.rate) { model.setRate(r) } }
        case .sleep:
            ForEach(PlayerModel.sleeps.filter { $0 != .end || model.session?.episode != nil }, id: \.self) { t in option(Format.sleep(t), on: t == model.sleep) { model.setSleep(t) } }
        }
    }

    private func speed(_ r: Float) -> String { r == 1 ? L("Обычная") : Format.speed(r) }

    // MARK: Строки

    private func line(_ p: Page, _ value: String) -> some View {
        Button { page = p } label: {
            HStack(spacing: 8) {
                Text(p.rawValue.local).foregroundStyle(Color.text1)
                Spacer(minLength: 12)
                Text(value).foregroundStyle(Color.text3).monospacedDigit()
                Image(systemName: "chevron.right").font(.system(size: 11, weight: .semibold)).foregroundStyle(Color.text4)
            }
            .rowed(row)
        }
        .buttonStyle(QuietRow()).accessibilityLabel(p.rawValue.local).accessibilityValue(value)
    }
    private func toggle(_ title: String, _ on: Binding<Bool>) -> some View {
        Toggle(isOn: on) { Text(title).foregroundStyle(Color.text1).frame(maxWidth: .infinity, alignment: .leading) }
            .toggleStyle(.switch).tint(.amber)
            #if os(macOS)
            .controlSize(.small)
            #endif
            .rowed(row)
    }
    private func back(_ p: Page) -> some View {
        Button { page = nil } label: {
            HStack(spacing: 10) {
                Image(systemName: "chevron.left").font(.system(size: 13, weight: .semibold))
                Text(p.rawValue.local).fontWeight(.semibold)
                Spacer(minLength: 0)
            }
            .foregroundStyle(Color.text1).rowed(row)
        }
        .buttonStyle(QuietRow()).accessibilityLabel(L("Назад к\u{00A0}настройкам"))
    }
    private func option(_ name: String, _ meta: String? = nil, on: Bool, _ pick: @escaping () -> Void) -> some View {
        Button(action: pick) {
            HStack(spacing: 10) {
                Image(systemName: "checkmark").font(.system(size: 12, weight: .bold)).foregroundStyle(Color.amber).opacity(on ? 1 : 0).frame(width: 13)
                Text(name).foregroundStyle(on ? Color.text1 : .text2)
                Spacer(minLength: 12)
                if let meta, !meta.isEmpty { Text(meta).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3) }
            }
            .rowed(row)
        }
        .buttonStyle(QuietRow()).accessibilityLabel(name).accessibilityValue(meta ?? "").accessibilityAddTraits(on ? .isSelected : [])
    }
    /// `under` — пояснение к строке над ним
    private func note(_ s: String, under: Bool = false) -> some View {
        Text(s).font(.onest(12, relativeTo: .caption)).foregroundStyle(Color.text3).fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 12).padding(.top, under ? 0 : 10).padding(.bottom, under ? 10 : 4)
    }
}

private extension View {
    func rowed(_ height: CGFloat) -> some View {
        font(.onest(14, .medium)).lineLimit(1).padding(.horizontal, 12).frame(maxWidth: .infinity, minHeight: height, alignment: .leading)
    }
}

/// Строка без рамок: подсвечивается под курсором и пальцем.
private struct QuietRow: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Row(configuration: configuration) }
    private struct Row: View {
        let configuration: Configuration
        @State private var over = false
        var body: some View {
            configuration.label.contentShape(.rect)
                .background(configuration.isPressed || over ? Color.fill1 : .clear, in: .rect(cornerRadius: 8))
                .onHover { over = $0 }
        }
    }
}

#if os(macOS)
/// Шапка окна лежит поверх содержимого и забирает щелчки себе: под ней нельзя ставить кнопки.
/// Её высоту сообщаем плееру; во весь экран без шапки она равна нулю.
struct TitleBar: NSViewRepresentable {
    @Binding var height: CGFloat
    func makeNSView(context: Context) -> Probe { Probe { h in if h != height { height = h } } }
    func updateNSView(_ v: Probe, context: Context) {}

    final class Probe: NSView {
        private let tell: (CGFloat) -> Void
        private var watch: NSKeyValueObservation?
        init(_ tell: @escaping (CGFloat) -> Void) { self.tell = tell; super.init(frame: .zero) }
        @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            watch = window?.observe(\.contentLayoutRect, options: [.initial]) { [weak self] w, _ in
                Task { @MainActor in self?.tell(max(0, w.frame.height - w.contentLayoutRect.maxY)) }
            }
        }
    }
}

/// Не даёт боковой панели стать уже самого длинного названия раздела: у вкладок SwiftUI своей настройки ширины нет.
struct SidebarWidth: NSViewRepresentable {
    let least: CGFloat
    func makeNSView(context: Context) -> Probe { Probe(least) }
    func updateNSView(_ v: Probe, context: Context) {}

    final class Probe: NSView {
        private let least: CGFloat
        init(_ least: CGFloat) { self.least = least; super.init(frame: .zero) }
        @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            // Панель появляется в окне чуть позже содержимого
            Task { [weak self] in
                for _ in 0..<20 {
                    guard let self, let root = self.window?.contentView else { return }
                    if let split = Self.split(in: root), let side = (split.delegate as? NSSplitViewController)?.splitViewItems.first {
                        side.minimumThickness = least
                        if !side.isCollapsed, side.viewController.view.frame.width < least { split.setPosition(least, ofDividerAt: 0) }
                        return
                    }
                    try? await Task.sleep(for: .milliseconds(100))
                }
            }
        }
        private static func split(in v: NSView) -> NSSplitView? {
            if let s = v as? NSSplitView { return s }
            for c in v.subviews { if let s = split(in: c) { return s } }
            return nil
        }
    }
}
#endif

/// Сведения поверх кадра: что играет, кто пережимает и хватает ли сети.
struct StatsBox: View {
    let model: PlayerModel
    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { _ in
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 3) {
                ForEach(model.stats, id: \.name) { r in
                    GridRow { Text(r.name).foregroundStyle(Color.text3); Text(r.value).foregroundStyle(Color.text1).lineLimit(1) }
                }
            }
            .font(.onestFixed(11)).monospacedDigit().padding(10).background(.black.opacity(0.78), in: .rect(cornerRadius: 8))
        }
        .allowsHitTesting(false)
    }
}
