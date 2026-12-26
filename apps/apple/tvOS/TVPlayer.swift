import AVKit
import SwiftUI

struct TVPlayerScreen: View {
    let model: PlayerModel
    @Environment(AppModel.self) private var app
    @State private var chrome = Chrome()
    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if case .failed(let why) = model.phase {
                MessageView(symbol: "exclamationmark.triangle", title: L("Видео не открылось"), text: why, action: (L("Повторить"), { Task { await model.retry() } }))
            } else if model.findingPeers {
                PeersWait { Task { await app.closePlayer() } }
            } else {
                SystemPlayer(model: model, app: app, chrome: chrome, subtitles: menu, info: info).ignoresSafeArea()
                if !actions.isEmpty, !chrome.visible, chrome.panels.isEmpty { QuietActions(actions: actions, run: run, playPause: { model.toggle() }) }
                if model.phase == .loading { ProgressView().controlSize(.large) }
            }
        }
    }

    // Кнопки свои: системные — крупные белые таблетки, спорят с кадром и обрезают длинные подписи
    struct Action: Equatable { var key: String; var title: String }
    private var actions: [Action] {
        var a: [Action] = []
        if let n = model.notice, let t = n.action { a.append(Action(key: "notice", title: t)) }
        switch model.offer {
        case .skip(let m): a.append(Action(key: "skip", title: Format.skip(m.type)))
        case .next:
            a.append(Action(key: "next", title: L("Следующая серия")))
            if model.nextLeftMs != nil { a.append(Action(key: "credits", title: L("Смотреть титры"))) }
        default: break
        }
        return a
    }
    private func run(_ key: String) {
        switch key {
        case "skip": model.skip()
        case "next": Task { await model.playNext() }
        case "credits": model.creditsDismissed = true
        default: if let n = model.notice { model.act(on: n) }
        }
    }
    struct Menu: Equatable { var tracks: [SubtitleTrack]; var selected: String? }
    private var menu: Menu { Menu(tracks: model.session?.subtitles ?? [], selected: model.subtitleId) }
    struct Info: Equatable { var session: String?; var series: Bool; var shift: Bool; var room: Bool }
    private var info: Info { Info(session: model.session?.id, series: model.session?.episode != nil, shift: model.canShiftSubtitles, room: model.together != nil) }
}

private struct SystemPlayer: UIViewControllerRepresentable {
    let model: PlayerModel
    let app: AppModel
    let chrome: Chrome
    let subtitles: TVPlayerScreen.Menu
    let info: TVPlayerScreen.Info

    @MainActor final class Coordinator: NSObject, AVPlayerViewControllerDelegate {
        let chrome: Chrome
        init(chrome: Chrome) { self.chrome = chrome }
        // Зовётся в главном потоке, но в SDK это не отмечено
        nonisolated func playerViewController(_ c: AVPlayerViewController, willTransitionToVisibilityOfTransportBar visible: Bool,
                                              with animation: any AVPlayerViewControllerAnimationCoordinator) {
            MainActor.assumeIsolated { chrome.visible = visible }
        }
        var menu: TVPlayerScreen.Menu?
        var info: TVPlayerScreen.Info?
        var selection: Task<Void, Never>?
    }
    func makeCoordinator() -> Coordinator { Coordinator(chrome: chrome) }

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let c = AVPlayerViewController()
        c.player = model.player
        c.delegate = context.coordinator
        c.allowsPictureInPicturePlayback = false
        c.transportBarIncludesTitleView = true
        // Скорость — своим меню: системное не знает о комнате
        c.speeds = []
        let overlay = UIHostingController(rootView: Overlay(model: model, chrome: context.coordinator.chrome).environment(app))
        overlay.view.backgroundColor = .clear
        overlay.view.isUserInteractionEnabled = false
        if let host = c.contentOverlayView {
            let better = model.upscale.view
            better.frame = host.bounds
            better.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            host.addSubview(better)
            c.addChild(overlay)
            overlay.view.frame = host.bounds
            overlay.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            host.addSubview(overlay.view)
            overlay.didMove(toParent: c)
        }
        let model = model
        context.coordinator.selection = Task {
            for await _ in NotificationCenter.default.notifications(named: AVPlayerItem.mediaSelectionDidChangeNotification).map({ _ in () }) { await model.syncAudio() }
        }
        return c
    }

    func updateUIViewController(_ c: AVPlayerViewController, context: Context) {
        let k = context.coordinator
        if k.menu != subtitles {
            k.menu = subtitles
            c.transportBarCustomMenuItems = subtitles.tracks.isEmpty ? [] : [subtitleMenu]
        }
        if k.info != info {
            k.info = info
            var tabs: [UIViewController] = []
            if info.series { tabs.append(panel(L("Серии"), height: 420) { EpisodesTab(model: model) }) }
            if info.room { tabs.append(panel(L("Вместе"), height: 420) { ScrollView { RoomPanel(model: model).frame(maxWidth: 1400, alignment: .leading).padding(.horizontal, Metrics.pad).frame(maxWidth: .infinity, alignment: .leading) } }) }
            if info.shift { tabs.append(panel(ShiftTab.title, height: 240) { ShiftTab(model: model) }) }
            tabs.append(panel(L("Настройки"), height: 420) { SettingsTab(model: model) })
            c.customInfoViewControllers = tabs
        }
    }
    static func dismantleUIViewController(_ c: AVPlayerViewController, coordinator: Coordinator) {
        coordinator.selection?.cancel()
        c.player = nil
    }

    private var subtitleMenu: UIMenu {
        let model = model
        let off = UIAction(title: L("Выключены"), state: subtitles.selected == nil ? .on : .off) { _ in model.choose(subtitle: nil) }
        let rows = subtitles.tracks.map { t in
            UIAction(title: Format.subtitleName(t), subtitle: Format.subtitleMeta(t), state: t.id == subtitles.selected ? .on : .off) { _ in model.choose(subtitle: t) }
        }
        return UIMenu(title: L("Субтитры"), image: UIImage(systemName: "captions.bubble"), options: .singleSelection, children: [off] + rows)
    }
    private func panel(_ title: String, height: CGFloat, @ViewBuilder _ content: () -> some View) -> UIViewController {
        let chrome = chrome
        // Закрытую вкладку система не убирает, а сдвигает за нижний край, поэтому судим по месту
        let v = UIHostingController(rootView: content().environment(app)
            .onGeometryChange(for: Bool.self) { (100..<900).contains($0.frame(in: .global).minY) } action: { open in
                if open { chrome.panels.insert(title) } else { chrome.panels.remove(title) }
            }
            .onDisappear { chrome.panels.remove(title) })
        v.title = title
        v.view.backgroundColor = .clear
        v.preferredContentSize = CGSize(width: 0, height: height)
        return v
    }
}

/// Тихие кнопки поверх кадра: выбранная — на тёмной плашке, остальные — просто текст.
private struct QuietActions: View {
    let actions: [TVPlayerScreen.Action]
    let run: (String) -> Void
    let playPause: () -> Void
    @FocusState private var focus: String?
    var body: some View {
        HStack(spacing: 8) {
            ForEach(actions, id: \.key) { a in
                Button(a.title) { run(a.key) }
                    .buttonStyle(Quiet(on: focus == a.key)).focused($focus, equals: a.key)
            }
        }
        .focusSection()
        .onAppear { focus = actions.first?.key }
        .onChange(of: actions) { if focus == nil { focus = actions.first?.key } }
        .onPlayPauseCommand(perform: playPause)
        .padding(.trailing, 80).padding(.bottom, 60)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
        .ignoresSafeArea()
    }
    private struct Quiet: ButtonStyle {
        let on: Bool
        func makeBody(configuration c: Configuration) -> some View {
            c.label.font(.onest(15, .medium)).foregroundStyle(on ? Color.text1 : Color.text2)
                .padding(.horizontal, 32).frame(height: 68)
                .background(.black.opacity(on ? 0.72 : 0), in: .rect(cornerRadius: 12))
                .shadow(color: .black.opacity(on ? 0 : 0.8), radius: 8)
                .opacity(c.isPressed ? 0.7 : 1)
        }
    }
}

/// Видно ли системное управление: реплики поднимаются над ним.
@MainActor @Observable final class Chrome {
    var visible = false
    /// Открытые вкладки под кадром
    var panels: Set<String> = []
}

/// Поверх кадра, под системным управлением: субтитры и отсчёт до следующей серии.
private struct Overlay: View {
    let model: PlayerModel
    let chrome: Chrome
    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            // Списки лежат прямо на кадре: на светлом их не прочесть
            Color.black.opacity(chrome.panels.isEmpty ? 0 : 0.6).animation(.easeOut(duration: 0.2), value: chrome.panels.isEmpty)
            if let t = model.together {
                StickerLayer(model: model, together: t)
                RoomNote(together: t).padding(60).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                ChatOver(together: t).padding(.horizontal, 90).padding(.top, 60).padding(.bottom, chrome.visible ? 340 : 150)
            }
            // Список закрыл бы реплику, а высоту вкладки система выбирает сама. Для сдвига реплики как раз нужны
            if chrome.panels.isSubset(of: [ShiftTab.title]) { SubtitleView(cues: model.cues, lift: chrome.visible ? 340 : 0) }
            if let n = model.notice {
                Text(n.text).font(.onest(17, .semibold)).foregroundStyle(Color.text1).multilineTextAlignment(.trailing).frame(maxWidth: 900, alignment: .trailing)
                    .shadow(color: .black, radius: 8).padding(.trailing, 90).padding(.bottom, chrome.visible ? 340 : 150)
            } else if let left = model.nextLeftMs, let n = model.session?.next {
                VStack(alignment: .trailing, spacing: 6) {
                    Text(L("Через \((left + 999) / 1000)\u{00A0}с")).font(.onest(14)).monospacedDigit().foregroundStyle(Color.text2)
                    Text(Format.heading(model.app?.safe(n) ?? n)).font(.onest(17, .semibold)).foregroundStyle(Color.text1)
                }
                .shadow(color: .black, radius: 8).padding(.trailing, 90).padding(.bottom, chrome.visible ? 340 : 150)
            }
        }
        .ignoresSafeArea()
    }
}

private struct EpisodesTab: View {
    let model: PlayerModel
    @Environment(AppModel.self) private var app
    @State private var loader = Loader<[Episode]>()
    var body: some View {
        Group {
            if let list = loader.value {
                ScrollViewReader { proxy in
                    ShelfRow { ForEach(list) { e in EpisodeCard(episode: e, current: e.id == model.session?.episode?.id) { Task { await model.play(e) } }.id(e.id) } }
                        .onAppear { if let id = model.session?.episode?.id { proxy.scrollTo(id, anchor: .leading) } }
                }
            } else if let e = loader.error { Text(e).font(.onest(15)).foregroundStyle(Color.text3) } else { ProgressView() }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task {
            guard let s = model.session, let season = s.episode?.season else { return }
            await loader.load(app) { try await $0.get("/api/titles/\(s.title.id)/episodes", ["season": String(season)]) }
        }
    }
}

private struct ShiftTab: View {
    static var title: String { L("Сдвиг субтитров") }
    let model: PlayerModel
    var body: some View {
        OffsetRow(ms: model.subtitleOffset) { model.shiftSubtitles(to: $0) }
            .padding(.horizontal, Metrics.pad).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading).focusSection()
    }
}

/// Версия, качество, скорость и таймер сна: всё, что меняют редко, — в одном месте.
private struct SettingsTab: View {
    let model: PlayerModel
    var body: some View {
        HStack(alignment: .top, spacing: 60) {
            if !model.pictures.isEmpty { pictures }
            if model.upscale.fits { upscale }
            list(L("Скорость"), PlayerModel.speeds, on: model.rate, name: Format.speed) { model.setRate($0) }
            if model.together == nil {
                list(L("Таймер сна"), PlayerModel.sleeps.filter { $0 != .end || model.session?.episode != nil }, on: model.sleep, name: Format.sleep) { model.setSleep($0) }
            }
        }
        .padding(.horizontal, Metrics.pad)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }
    private func list<T: Hashable>(_ title: String, _ all: [T], on: T, name: @escaping (T) -> String, pick: @escaping (T) -> Void) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                heading(title)
                ForEach(all, id: \.self) { x in OptionRow(name: name(x), selected: x == on) { pick(x) } }
            }
        }
        .focusSection()
    }
    private var pictures: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                heading(L("Качество"))
                ForEach(model.pictures.filter { !$0.squeezed }) { c in OptionRow(name: c.name, meta: c.meta, selected: c.on, action: c.pick) }
                if model.pictures.contains(where: \.squeezed) { heading(L("Для\u{00A0}слабой сети")).padding(.top, 24) }
                ForEach(model.pictures.filter(\.squeezed)) { c in OptionRow(name: c.name, selected: c.on, action: c.pick) }
            }
        }
        .focusSection()
    }
    private var upscale: some View {
        let up = model.upscale, set = up.chosen
        return ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                heading(L("Улучшение"))
                if let why = up.why { Text(why.why).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3).padding(.horizontal, 24).padding(.bottom, 8) }
                ForEach(UpscaleMode.allCases, id: \.self) { m in
                    OptionRow(name: m.name, meta: m == .auto && set.mode == .auto ? up.now?.net.model : m.net?.model, selected: m == set.mode) { up.choose(m) }
                }
                if set.mode.cleans {
                    OptionRow(name: L("Убирать шум и\u{00A0}размытие"), meta: L("Для\u{00A0}старых и\u{00A0}сильно сжатых серий"), selected: set.clean) { up.choose(clean: !set.clean) }.padding(.top, 24)
                }
            }
        }
        .focusSection()
    }
    private func heading(_ s: String) -> some View {
        Text(s.uppercased()).font(.onest(12, .semibold, relativeTo: .caption)).tracking(0.7).foregroundStyle(Color.text3).padding(.bottom, 8).accessibilityAddTraits(.isHeader)
    }
}
