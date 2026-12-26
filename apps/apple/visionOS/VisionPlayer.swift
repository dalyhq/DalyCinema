import AVKit
import SwiftUI

/// Кино во всё окно. Плеер системный: только он умеет занять кинозал или окружение системы, приглушить комнату и отдать залу отсвет экрана.
struct VisionPlayer: View {
    let model: PlayerModel
    @Environment(AppModel.self) private var app
    @Environment(Hall.self) private var hall
    @Environment(\.openImmersiveSpace) private var openSpace
    @Environment(\.dismissImmersiveSpace) private var dismissSpace
    @Environment(\.openWindow) private var openWindow
    var body: some View {
        Group {
            if case .failed(let why) = model.phase {
                MessageView(symbol: "exclamationmark.triangle", title: L("Видео не открылось"), text: why, action: (L("Повторить"), { Task { await model.retry() } }))
                    .overlay(alignment: .topLeading) { close }
            } else if model.findingPeers {
                PeersWait { Task { await app.closePlayer() } }.frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                SystemPlayer(model: model, app: app, hall: hall, info: info, actions: actions) { openWindow(id: Scenes.room) }
                    .immersiveEnvironmentPicker {
                        Button { Task { if hall.open { await hall.close() } else { await hall.enter(openSpace, dismissSpace) } } } label: {
                            Label(L("Кинозал"), systemImage: "popcorn")
                        }
                    }
                    .ignoresSafeArea()
            }
        }
        .task { try? AVAudioSession.sharedInstance().setIntendedSpatialExperience(.headTracked(soundStageSize: .automatic, anchoringStrategy: .automatic)) }
        #if DEBUG
        // -hall near|middle|far — сразу в кинозал: попасть по меню плеера проверка не всегда может
        .task {
            guard let seat = UserDefaults.standard.string(forKey: "hall").flatMap(Hall.Seat.init) else { return }
            hall.seat = seat
            await hall.enter(openSpace, dismissSpace)
        }
        #endif
    }
    private var close: some View {
        Button { Task { await app.closePlayer() } } label: { Image(systemName: "chevron.backward").frame(width: Metrics.touch, height: Metrics.touch) }
            .buttonStyle(PlainPress()).padding(20).accessibilityLabel(L("Закрыть"))
    }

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
    struct Info: Equatable { var session: String?; var series: Bool; var room: Bool; var tracks: Int }
    private var info: Info {
        Info(session: model.session?.id, series: model.session?.episode != nil, room: model.together != nil, tracks: (model.version?.audio.count ?? 0) + (model.version?.subtitles.count ?? 0))
    }
}

private struct SystemPlayer: UIViewControllerRepresentable {
    let model: PlayerModel
    let app: AppModel
    let hall: Hall
    let info: VisionPlayer.Info
    let actions: [VisionPlayer.Action]
    let openRoom: () -> Void

    @MainActor final class Coordinator: NSObject, AVPlayerViewControllerDelegate {
        let app: AppModel
        var info: VisionPlayer.Info?
        var actions: [VisionPlayer.Action] = []
        var selection: Task<Void, Never>?
        init(app: AppModel) { self.app = app }
        // Кнопка «Назад» в окне плеера. Зовётся в главном потоке, но в SDK это не отмечено
        nonisolated func playerViewController(_ c: AVPlayerViewController, willEndFullScreenPresentationWithAnimationCoordinator animation: any UIViewControllerTransitionCoordinator) {
            MainActor.assumeIsolated { _ = Task { await app.closePlayer() } }
        }
    }
    func makeCoordinator() -> Coordinator { Coordinator(app: app) }

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let c = AVPlayerViewController()
        c.player = model.player
        c.delegate = context.coordinator
        c.allowsPictureInPicturePlayback = false
        // Скорость — во вкладке: системное меню не знает о комнате
        c.speeds = []
        if let host = c.contentOverlayView { put(Overlay(model: model), into: host, touches: false) }
        put(NextUp(model: model), into: c.contextualActionsInfoView)
        let model = model
        context.coordinator.selection = Task {
            for await _ in NotificationCenter.default.notifications(named: AVPlayerItem.mediaSelectionDidChangeNotification).map({ _ in () }) {
                await model.syncAudio()
                await model.syncCaptions()
            }
        }
        return c
    }

    func updateUIViewController(_ c: AVPlayerViewController, context: Context) {
        let k = context.coordinator
        if k.actions != actions {
            k.actions = actions
            c.contextualActions = actions.map { a in UIAction(title: a.title) { _ in run(a.key) } }
        }
        guard k.info != info else { return }
        k.info = info
        var tabs: [UIViewController] = []
        if info.series { tabs.append(panel(L("Серии"), height: 260) { EpisodesTab(model: model) }) }
        if info.tracks > 1 { tabs.append(panel(L("Озвучка и\u{00A0}субтитры"), height: 420) { TracksTab(model: model) }) }
        tabs.append(panel(L("Настройки"), height: 420) { SettingsTab(model: model, hall: hall) })
        c.customInfoViewControllers = tabs
        let model = model, openRoom = openRoom
        let again = UIAction(title: L("С\u{00A0}начала"), image: UIImage(systemName: "backward.end")) { _ in model.seek(to: 0) }
        let room = info.room ? UIAction(title: L("Комната"), image: UIImage(systemName: "person.2")) { _ in openRoom() }
            : UIAction(title: L("Смотреть вместе"), image: UIImage(systemName: "person.2")) { _ in Task { await model.startRoom() } }
        c.infoViewActions = [again, room]
    }
    static func dismantleUIViewController(_ c: AVPlayerViewController, coordinator: Coordinator) {
        coordinator.selection?.cancel()
        c.player = nil
    }

    private func run(_ key: String) {
        switch key {
        case "skip": model.skip()
        case "next": Task { await model.playNext() }
        case "credits": model.creditsDismissed = true
        default: if let n = model.notice { model.act(on: n) }
        }
    }
    /// Без своего контроллера: эти места принадлежат внутренним контроллерам плеера, чужого дочернего они не принимают
    private func put(_ content: some View, into host: UIView, touches: Bool = true) {
        let v = UIHostingConfiguration { content.environment(app) }.margins(.all, 0).makeContentView()
        v.backgroundColor = .clear
        v.isUserInteractionEnabled = touches
        v.translatesAutoresizingMaskIntoConstraints = false
        host.addSubview(v)
        NSLayoutConstraint.activate([v.leadingAnchor.constraint(equalTo: host.leadingAnchor), v.trailingAnchor.constraint(equalTo: host.trailingAnchor),
                                     v.topAnchor.constraint(equalTo: host.topAnchor), v.bottomAnchor.constraint(equalTo: host.bottomAnchor)])
    }
    private func panel(_ title: String, height: CGFloat, @ViewBuilder _ content: () -> some View) -> UIViewController {
        let v = UIHostingController(rootView: content().environment(app))
        v.title = title
        v.view.backgroundColor = .clear
        v.preferredContentSize = CGSize(width: 0, height: height)
        return v
    }
}

/// Поверх кадра: короткие сообщения и те реплики, которые система нарисовать не может — сдвинутые и у файла без своих дорожек.
private struct Overlay: View {
    let model: PlayerModel
    var body: some View {
        ZStack(alignment: .top) {
            // Видно ли управление, система не говорит, поэтому реплики всегда выше вкладок
            if !model.systemCaptions { GeometryReader { g in SubtitleView(cues: model.cues, lift: g.size.height * 0.18) } }
            if let n = model.notice {
                Text(n.text).font(.onest(17, .semibold)).foregroundStyle(Color.text1).multilineTextAlignment(.center)
                    .padding(.horizontal, 24).frame(minHeight: 52).background(.black.opacity(0.72), in: .capsule).frame(maxWidth: 700).padding(.top, 36)
            }
            if model.phase == .loading { ProgressView().controlSize(.large).frame(maxWidth: .infinity, maxHeight: .infinity) }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// Рядом с «Следующей серией»: какая она и сколько осталось.
private struct NextUp: View {
    let model: PlayerModel
    var body: some View {
        if let left = model.nextLeftMs, let n = model.session?.next {
            VStack(alignment: .leading, spacing: 2) {
                Text(Format.heading(model.app?.safe(n) ?? n)).font(.onest(16, .semibold)).foregroundStyle(Color.text1).lineLimit(1)
                Text(L("Через \((left + 999) / 1000)\u{00A0}с")).font(.onest(14)).monospacedDigit().foregroundStyle(Color.text2)
            }
        }
    }
}

private struct EpisodesTab: View {
    let model: PlayerModel
    @Environment(AppModel.self) private var app
    @State private var loader = Loader<[Episode]>()
    /// Без сервера — серии, которые скачаны
    private var saved: [Episode]? {
        guard app.me == nil || loader.error != nil, let s = model.session, s.isLocal else { return nil }
        return Offline.groups(app.downloads.items.filter { $0.state == .done && $0.card.id == s.title.id }).first?.items.compactMap(\.episode).filter { $0.season == s.episode?.season }
    }
    var body: some View {
        Group {
            if let list = loader.value ?? saved {
                ScrollViewReader { proxy in
                    ShelfRow { ForEach(list) { e in card(e).id(e.id) } }
                        .onAppear { if let id = model.session?.episode?.id { proxy.scrollTo(id, anchor: .leading) } }
                }
            } else if let e = loader.error { Text(e).font(.onest(15)).foregroundStyle(Color.text3) } else { ProgressView() }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: model.session?.episode?.season) {
            guard app.me != nil, let s = model.session, let season = s.episode?.season else { return }
            await loader.load(app) { try await $0.get("/api/titles/\(s.title.id)/episodes", ["season": String(season)]) }
        }
    }
    private func card(_ e: Episode) -> some View {
        let hidden = app.hides(e), current = e.id == model.session?.episode?.id
        return MediaCard(image: e.still, width: 280, aspect: 16 / 9, title: Format.heading(app.safe(e)),
                         sub: [e.durationMs.map(Format.runtime), !e.available ? L("ещё нет на сервере") : e.watched ? L("просмотрено") : nil].compactMap(\.self).joined(separator: " · "),
                         veiled: hidden, action: { if e.available { Task { await model.play(e) } } }) {
            ZStack {
                Color.black.opacity(e.watched || !e.available ? 0.45 : 0)
                if current { Image(systemName: "play.fill").font(.system(size: 30)).foregroundStyle(.white).shadow(radius: 10) }
                if e.watched { Image(systemName: "checkmark.circle.fill").foregroundStyle(.white).font(.system(size: 20)).padding(10).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing) }
                if e.progress > 0 { ProgressLine(value: e.progress).padding(12).frame(maxHeight: .infinity, alignment: .bottom) }
            }
        }
    }
}

/// То же, что на странице тайтла: здесь и дорожки, которых нет в самом потоке, и сдвиг.
private struct TracksTab: View {
    let model: PlayerModel
    var body: some View {
        HStack(alignment: .top, spacing: 48) {
            if (model.version?.audio.count ?? 0) > 1 { column(.audio) }
            column(.subtitles)
        }
        .padding(.horizontal, Metrics.pad)
    }
    private func column(_ part: TrackOptions.Part) -> some View {
        ScrollView {
            TrackOptions(version: model.version, versions: [], audioId: model.audioId, subtitleId: model.subtitleId, parts: [part],
                         onAudio: { model.choose(audio: $0) }, onSubtitle: { model.choose(subtitle: $0) },
                         audioKept: model.audioKept, onKeepAudio: { model.keepAudio() },
                         offset: model.canShiftSubtitles ? model.subtitleOffset : nil, onOffset: { model.shiftSubtitles(to: $0) })
                .padding(.vertical, 20)
        }
        .frame(maxWidth: 520)
    }
}

/// Место в зале, качество, скорость и таймер сна: всё, что меняют редко, — в одном месте.
private struct SettingsTab: View {
    let model: PlayerModel
    @Bindable var hall: Hall
    var body: some View {
        HStack(alignment: .top, spacing: 40) {
            if hall.open { list(L("Место в\u{00A0}зале"), Hall.Seat.allCases, on: hall.seat, name: \.name) { hall.seat = $0 } }
            if !model.pictures.isEmpty { pictures }
            list(L("Скорость"), PlayerModel.speeds, on: model.rate, name: Format.speed) { model.setRate($0) }
            if model.together == nil {
                list(L("Таймер сна"), PlayerModel.sleeps.filter { $0 != .end || model.session?.episode != nil }, on: model.sleep, name: Format.sleep) { model.setSleep($0) }
            }
        }
        .padding(.horizontal, Metrics.pad)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }
    private func list<T: Hashable>(_ title: String, _ all: [T], on: T, name: @escaping (T) -> String, pick: @escaping (T) -> Void) -> some View {
        column { heading(title); ForEach(all, id: \.self) { x in OptionRow(name: name(x), selected: x == on) { pick(x) } } }
    }
    private var pictures: some View {
        column {
            heading(L("Качество"))
            ForEach(model.pictures.filter { !$0.squeezed }) { c in OptionRow(name: c.name, meta: c.meta, selected: c.on, action: c.pick) }
            if model.pictures.contains(where: \.squeezed) { heading(L("Для\u{00A0}слабой сети")).padding(.top, 24) }
            ForEach(model.pictures.filter(\.squeezed)) { c in OptionRow(name: c.name, selected: c.on, action: c.pick) }
        }
    }
    private func column(@ViewBuilder _ rows: () -> some View) -> some View {
        ScrollView { VStack(alignment: .leading, spacing: 0) { rows() }.padding(.vertical, 20) }.frame(maxWidth: 360)
    }
    private func heading(_ s: String) -> some View {
        Text(s).font(.onest(15, .semibold, relativeTo: .subheadline)).foregroundStyle(Color.text1).padding(.bottom, 8).accessibilityAddTraits(.isHeader)
    }
}
