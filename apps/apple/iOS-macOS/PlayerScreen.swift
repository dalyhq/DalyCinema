import AVKit
import SwiftUI

struct PlayerScreen: View {
    let model: PlayerModel
    @Environment(AppModel.self) private var app
    @State private var controls = true
    @State private var sheet: Sheet?
    @State private var wake = 0
    @State private var scrubMs: Int?
    @State private var tab = Sheet.tracks
    @State private var flash: Int?
    /// Клавиатура чата. Кадр под неё не сжимаем: иначе невысокий экран принял бы себя за лежачий
    @State private var keyboard: CGFloat = 0
    #if os(iOS)
    @Environment(\.verticalSizeClass) private var vSize
    #else
    /// Полоса с кнопками окна: под ней щелчки до плеера не доходят
    @State private var titleBar: CGFloat = 0
    #endif

    enum Sheet: Hashable { case tracks, episodes, together, settings
        var title: String { switch self { case .tracks: L("Озвучка и\u{00A0}субтитры"); case .episodes: L("Серии"); case .together: L("Вместе"); case .settings: L("Настройки") } }
        /// Под кадром на телефоне: все четыре помещаются в ряд
        var short: String { self == .tracks ? L("Озвучка") : title }
    }

    var body: some View {
        GeometryReader { g in
            let portrait = isPhone && g.size.height > g.size.width
            let fold = g.fold
            // Полусогнутый iPhone Duo стоит сам: фильм — на верхней половине, всё управление — на нижней
            let desk = portrait ? fold.flatMap { $0.width > $0.height ? $0 : nil } : nil
            VStack(spacing: 0) {
                stage(portrait: portrait, size: g.size, inset: inset(g), fold: fold)
                    .frame(height: portrait ? desk?.minY ?? g.size.width * 9 / 16 : nil)
                if let desk { Color.clear.frame(height: desk.height); if model.session != nil { console } }
                // Пока раздача открывается, выбирать нечего
                if portrait { if model.session == nil { Spacer(minLength: 0) } else if tab == .together, model.together?.room != nil { talk } else { info(brief: desk != nil) } }
            }
            .animation(.easeOut(duration: 0.24), value: desk == nil)
            .padding(.top, portrait ? g.safeAreaInsets.top : 0)
            .ignoresSafeArea(edges: portrait ? .top : .all)
            #if os(iOS)
            // Часы iPhone на боку только мешают, а у Duo ложатся на кнопки. У iPad им есть своё место
            .statusBarHidden(!portrait && (isPhone || !controls))
            #endif
        }
        .ignoresSafeArea(.keyboard)
        .background(.black)
        .preferredColorScheme(.dark)
        #if os(iOS)
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { n in
            guard let f = n.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect, let w = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first else { return }
            withAnimation(.easeOut(duration: 0.25)) { keyboard = max(0, w.bounds.maxY - w.convert(f, from: nil).minY - w.safeAreaInsets.bottom) }
        }
        .persistentSystemOverlays(controls ? .automatic : .hidden)
        .onDisappear { Orientation.unlock(low: vSize == .compact) }
        #if DEBUG
        // Для снимков: сразу с открытой панелью
        .onAppear { sheet = UserDefaults.standard.string(forKey: "sheet").flatMap { ["tracks": .tracks, "episodes": .episodes, "together": .together, "settings": .settings][$0] } }
        #endif
        #endif
        .task(id: wake) {
            // Управление уходит через 3 с, если ничего не выбирают
            #if DEBUG
            if UserDefaults.standard.bool(forKey: "hold") { return }
            #endif
            try? await Task.sleep(for: .seconds(3))
            if !Task.isCancelled, model.isPlaying, !model.isBuffering, sheet == nil, scrubMs == nil { withAnimation(.easeOut(duration: 0.4)) { controls = false } }
        }
        .onChange(of: model.isPlaying) { show() }
        .onChange(of: model.isBuffering) { if !$1 { wake += 1 } }
        .onChange(of: scrubMs == nil) { show() }
        // Комнату только что открыли: следующее дело — позвать остальных
        .onChange(of: model.together?.room?.id) { if $1 != nil, model.together?.isHost == true { tab = .together; withAnimation(.easeOut(duration: 0.24)) { sheet = .together } } }
        #if os(macOS)
        .background { TitleBar(height: $titleBar) }
        .onContinuousHover { if case .active = $0 { show() } }
        #endif
        .accessibilityAction(.escape) { close() }
        #if os(iOS)
        .accessibilityAction(.magicTap) { model.toggle() }
        #endif
    }

    private var isPhone: Bool {
        #if os(iOS)
        UIDevice.current.userInterfaceIdiom == .phone
        #else
        false
        #endif
    }

    private func show() {
        if !controls { withAnimation(.easeOut(duration: 0.18)) { controls = true } }
        wake += 1
    }
    private func close() { Task { await app.closePlayer() } }
    private func open(_ s: Sheet) { withAnimation(.easeOut(duration: 0.24)) { sheet = sheet == s ? nil : s }; show() }

    // MARK: Сцена

    /// Строка состояния iPad и шапка окна Mac: сцена идёт под них, а кнопки и панель — нет.
    private func inset(_ g: GeometryProxy) -> CGFloat {
        #if os(iOS)
        g.safeAreaInsets.top
        #else
        titleBar
        #endif
    }

    private func stage(portrait: Bool, size: CGSize, inset: CGFloat, fold: CGRect?) -> some View {
        let desk = portrait && fold != nil
        // Согнут, как книга: панель занимает правую страницу, а кнопки не попадают на сгиб
        let page = portrait ? nil : fold.map { size.width - $0.maxX }
        let party = sheet == .together && model.together != nil
        // Чат уже: фильму остаётся почти всё
        let panel: CGFloat = sheet == nil || sheet == .settings || portrait ? 0 : page ?? (party ? min(360, size.width * 0.45) : min(size.width >= 1000 ? 680 : 400, size.width * 0.58))
        return ZStack {
            Color.black
            Group {
                PlayerSurface(model: model).accessibilityHidden(true)
                SubtitleView(cues: !model.externalPlayback && (model.isPlaying || portrait) ? model.cues : [], lift: controls && !portrait ? 128 : 0)
            }
            .padding(.trailing, panel)
            gestures
            if case .failed(let why) = model.phase {
                failure(why)
            } else {
                Group {
                    Color.black.opacity(model.isPlaying ? 0 : 0.35).allowsHitTesting(false)
                    if controls, size.width - panel >= 320 { overlay(portrait: portrait, space: size.width - panel, inset: inset, desk: desk, page: panel > 0 ? nil : page) }
                }
                .padding(.trailing, panel)
                offers(portrait: portrait, desk: desk).padding(.trailing, panel)
                // Выше управления: пока стикер в руке, касание кадра — это бросок
                if let t = model.together, !model.externalPlayback { StickerLayer(model: model, together: t).padding(.trailing, panel) }
                if model.findingPeers {
                    PeersWait(cancel: close).padding(.trailing, panel)
                } else if model.phase == .loading || model.isBuffering {
                    ProgressView().controlSize(.large).tint(.white).allowsHitTesting(false).padding(.trailing, panel)
                }
                if model.showStats { StatsBox(model: model).padding(.leading, portrait ? 8 : 28).padding(.top, portrait ? 8 : max(18, inset + 6) + 54).padding(.trailing, panel).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading) }
                notice.padding(.trailing, panel)
                if let t = model.together {
                    RoomNote(together: t).padding(.horizontal, 16).padding(.top, portrait ? 8 : max(18, inset + 6) + 50).padding(.trailing, panel)
                        .frame(maxHeight: .infinity, alignment: .top).allowsHitTesting(false)
                    ChatOver(together: t).padding(.horizontal, portrait ? 8 : 20).padding(.top, portrait ? 8 : max(18, inset + 6) + 50).padding(.bottom, portrait ? 16 : 110).padding(.trailing, panel)
                }
            }
            if sheet == .settings, !portrait { settings(size, inset: inset) } else if let sheet, !portrait { side(sheet, width: panel, inset: inset).padding(.bottom, keyboard).background(alignment: .trailing) { Color.black.frame(width: panel) } }
        }
        .clipped()
    }

    private var gestures: some View {
        HStack(spacing: 0) {
            ForEach([-10, 10], id: \.self) { s in
                Color.clear.contentShape(.rect)
                    .overlay {
                        if flash == s {
                            Image(systemName: s < 0 ? "gobackward.10" : "goforward.10").font(.system(size: 36, weight: .medium)).foregroundStyle(.white).transition(.opacity)
                        }
                    }
                    #if os(iOS)
                    .onTapGesture(count: 2) {
                        model.jump(s)
                        withAnimation(.easeOut(duration: 0.12)) { flash = s }
                        Task { try? await Task.sleep(for: .seconds(0.5)); withAnimation { flash = nil } }
                    }
                    .onTapGesture {
                        if sheet != nil { open(sheet!) } else if controls { withAnimation(.easeOut(duration: 0.2)) { controls = false } } else { show() }
                    }
                    #else
                    .onTapGesture(count: 2) { NSApp.keyWindow?.toggleFullScreen(nil) }
                    .onTapGesture { if sheet != nil { open(sheet!) } else { model.toggle() } }
                    #endif
            }
        }
        #if os(iOS)
        .simultaneousGesture(MagnifyGesture().onEnded { _ in model.surface.toggleFill() })
        #endif
        .accessibilityHidden(true)
    }

    private func overlay(portrait: Bool, space: CGFloat, inset: CGFloat, desk: Bool, page: CGFloat?) -> some View {
        ZStack {
            VStack {
                LinearGradient(colors: [.black.opacity(0.75), .clear], startPoint: .top, endPoint: .bottom).frame(height: portrait ? 70 : 130)
                Spacer(minLength: 0)
                if !desk { LinearGradient(colors: [.black.opacity(0.88), .clear], startPoint: .bottom, endPoint: .top).frame(height: portrait ? 90 : 210) }
            }
            .allowsHitTesting(false)
            VStack(spacing: 0) {
                top(portrait: portrait, desk: desk)
                Spacer(minLength: 0)
                if !portrait, !docked, !model.isPlaying, model.phase == .ready, scrubMs == nil { pauseInfo }
                Spacer(minLength: 0)
                if !model.findingPeers, !desk {
                    Timeline(model: model, scrubMs: $scrubMs, compact: portrait, wide: space >= 900)
                    if !portrait { buttons(space: space) }
                }
            }
            .padding(.horizontal, portrait ? 12 : 28)
            .padding(.top, portrait ? 4 : max(18, inset + 6))
            .padding(.bottom, portrait ? 4 : 18)
            // Отступ — только кнопкам: затемнение идёт от края до края
            .safeAreaPadding(portrait ? [] : .horizontal)
            if isPhone, !model.findingPeers, !desk { center.frame(width: page).frame(maxWidth: .infinity, alignment: page == nil ? .center : .trailing) }
        }
        .transition(.opacity)
    }

    private func top(portrait: Bool, desk: Bool) -> some View {
        HStack(spacing: 8) {
            icon("chevron.down", L("Закрыть плеер"), action: close)
            VStack(alignment: .leading, spacing: 1) {
                if !portrait {
                    Text(model.title).font(.onestFixed(model.subtitle == nil ? 17 : 13, model.subtitle == nil ? .semibold : .regular))
                        .foregroundStyle(model.subtitle == nil ? Color.text1 : .text2)
                    if let s = model.subtitle { Text(s).font(.onestFixed(17, .semibold)).foregroundStyle(Color.text1) }
                }
            }
            .lineLimit(1)
            Spacer()
            AirPlayButton(player: model.player).frame(width: 44, height: 44).accessibilityLabel("AirPlay")
            if model.surface.canPiP { icon("pip.enter", L("Картинка в картинке")) { model.surface.startPiP() } }
            #if os(iOS)
            if isPhone, !desk { icon(portrait ? "arrow.up.left.and.arrow.down.right" : "arrow.down.right.and.arrow.up.left", portrait ? L("Во весь экран") : L("Свернуть")) { Orientation.set(landscape: portrait) } }
            #endif
        }
    }

    /// Нижняя половина стоящего на столе Duo: полоса и кнопки всегда на виду, кадр остаётся чистым
    private var console: some View {
        VStack(spacing: 0) {
            Timeline(model: model, scrubMs: $scrubMs, compact: true, wide: false)
            if !model.findingPeers { center }
        }
        .padding(.horizontal, 16)
    }

    private var center: some View {
        HStack(spacing: 40) {
            icon("gobackward.10", L("Назад на 10 секунд"), size: 26) { model.jump(-10); show() }
            icon(model.isPlaying ? "pause.fill" : "play.fill", model.isPlaying ? L("Пауза") : L("Смотреть"), size: 36, side: 64) { model.toggle() }
                .opacity(model.isBuffering || model.phase == .loading ? 0 : 1)
            icon("goforward.10", L("Вперёд на 10 секунд"), size: 26) { model.jump(10); show() }
        }
    }

    private var pauseInfo: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !isPhone {
                Text(L("Вы смотрите")).font(.onestFixed(14)).foregroundStyle(Color.text3)
                Text(model.title).font(.onestFixed(40 * Format.headingScale(model.title), .bold)).tracking(-1)
                if let s = model.subtitle { Text(s).font(.onestFixed(19, .medium)) }
                if let o = model.session?.episode?.overview ?? model.session?.title.overview {
                    Text(o).font(.onestFixed(15)).foregroundStyle(Color.text2).lineLimit(4)
                }
            }
        }
        .foregroundStyle(Color.text1)
        .frame(maxWidth: 540, alignment: .leading).frame(maxWidth: .infinity, alignment: .leading)
        .padding(.leading, 44)
        .allowsHitTesting(false)
    }

    /// Рядом с панелью весь ряд не помещается и вытолкнул бы её за край: остаётся главное,
    /// перемотка есть и двойным касанием. Кнопки те же самые: замена под пальцем съела бы нажатие.
    private func buttons(space: CGFloat) -> some View {
        #if os(macOS)
        let tight = space < 660
        #else
        let tight = !isPhone && space < 480
        #endif
        return HStack(spacing: 4) {
            if !isPhone {
                icon(model.isPlaying ? "pause.fill" : "play.fill", model.isPlaying ? L("Пауза") : L("Смотреть"), size: 24, side: 50) { model.toggle() }
                if !tight {
                    icon("gobackward.10", L("Назад на 10 секунд")) { model.jump(-10) }
                    icon("goforward.10", L("Вперёд на 10 секунд")) { model.jump(10) }
                    #if os(macOS)
                    Volume(model: model)
                    #endif
                }
            }
            Spacer(minLength: 8)
            if model.session?.next?.available == true { icon("forward.end.fill", L("Следующая серия")) { Task { await model.playNext() } } }
            if model.session?.episode != nil {
                Button { open(.episodes) } label: { chip("rectangle.stack", !docked ? L("Серии") : nil, on: sheet == .episodes) }.buttonStyle(PlainPress()).accessibilityLabel(L("Серии"))
            }
            Button { open(.tracks) } label: { chip("captions.bubble", !docked ? tracksLabel(space >= 900) : nil, on: sheet == .tracks) }
                .buttonStyle(PlainPress()).accessibilityLabel(L("Озвучка и субтитры"))
            if app.me != nil { Button { open(.together) } label: { chip(model.together == nil ? "person.2" : "bubble", model.together?.room.map { String($0.people.count) }, on: sheet == .together)
                .overlay(alignment: .topTrailing) { if (model.together?.unread ?? 0) > 0 { Circle().fill(Color.amber).frame(width: 8, height: 8).padding(6) } } }
                .buttonStyle(PlainPress()).accessibilityLabel(L("Вместе")).accessibilityValue(model.together?.room.map { Format.people($0.people.count) } ?? "") }
            // Скорость на виду, только если она не обычная
            Button { open(.settings) } label: { chip(model.sleep == .off ? "gearshape" : "moon.zzz", !docked && model.rate != 1 ? Format.speed(model.rate) : nil, on: sheet == .settings) }
                .buttonStyle(PlainPress()).accessibilityLabel(L("Настройки просмотра"))
            #if os(macOS)
            icon("arrow.up.left.and.arrow.down.right", L("Во весь экран")) { NSApp.keyWindow?.toggleFullScreen(nil) }
            #endif
        }
    }

    /// Панель сбоку сужает кадр, и подписям кнопок тесно. Настройки лежат поверх и места не отнимают
    private var docked: Bool { sheet != nil && sheet != .settings }

    private func tracksLabel(_ wide: Bool) -> String {
        let a = model.audio.map(Format.audioName) ?? L("Озвучка")
        guard wide else { return a }
        return "\(a) · \(model.subtitleTrack.map { $0.forced ? L("надписи") : L("субтитры") } ?? L("без субтитров"))"
    }

    private func chip(_ symbol: String, _ text: String?, on: Bool = false) -> some View {
        HStack(spacing: 8) {
            Image(systemName: symbol).font(.system(size: 17, weight: .medium))
            if let text { Text(text).font(.onestFixed(14)).lineLimit(1) }
        }
        .foregroundStyle(Color.text1).padding(.horizontal, 12).frame(minWidth: 44, minHeight: 44)
        .background(on ? Color.fill2 : .clear, in: .rect(cornerRadius: 10)).contentShape(.rect)
    }
    private func icon(_ symbol: String, _ label: String, size: CGFloat = 19, side: CGFloat = 44, action: @escaping () -> Void) -> some View {
        Button(action: action) { Image(systemName: symbol).font(.system(size: size, weight: .medium)).foregroundStyle(Color.text1).frame(width: side, height: side) }
            .buttonStyle(PlainPress()).accessibilityLabel(label)
            #if os(macOS)
            .help(label)
            #endif
    }

    // MARK: Пропустить и следующая серия

    @ViewBuilder private func offers(portrait: Bool, desk: Bool) -> some View {
        Group {
            switch model.offer {
            case .skip(let m) where controls || model.offerFresh:
                Button { model.skip() } label: {
                    Text(Format.skip(m.type)).font(.onestFixed(portrait ? 14 : 15, .medium)).foregroundStyle(Color.text1)
                        .padding(.horizontal, portrait ? 14 : 18).frame(height: 44)
                        .background(.black.opacity(0.68), in: .rect(cornerRadius: 8))
                }
                .buttonStyle(PlainPress())
            case .next:
                if let n = model.session?.next { nextUp(n, portrait: portrait) }
            default: EmptyView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
        .padding(.trailing, portrait ? 10 : 28)
        .padding(.bottom, portrait ? (controls && !desk ? 46 : 10) : controls ? 136 : 40)
        .safeAreaPadding(portrait ? [] : .horizontal)
        .animation(.easeOut(duration: 0.24), value: controls)
    }

    private func nextUp(_ n: Episode, portrait: Bool) -> some View {
        HStack(spacing: 14) {
            if !portrait { RemoteImage(path: n.still, width: 140).frame(width: 140, height: 79).veiled(app.hides(n)).clipShape(.rect(cornerRadius: 6)) }
            VStack(alignment: .leading, spacing: 8) {
                if !portrait {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(L("Следующая серия") + (model.nextLeftMs.map { L(" через \(($0 + 999) / 1000)\u{00A0}с") } ?? "")).font(.onestFixed(13)).monospacedDigit().foregroundStyle(Color.text2)
                        Text(Format.heading(app.safe(n))).font(.onestFixed(16, .semibold)).lineLimit(1)
                    }
                }
                HStack(spacing: 8) {
                    Button { Task { await model.playNext() } } label: { Label(portrait ? L("Следующая") + (model.nextLeftMs.map { " · \(($0 + 999) / 1000)" } ?? "") : L("Смотреть"), systemImage: "play.fill") }
                        .buttonStyle(PlayButtonStyle(compact: true))
                    Button(L("Титры")) { model.creditsDismissed = true }.buttonStyle(GhostButtonStyle(compact: true)).accessibilityLabel(L("Смотреть титры"))
                }
            }
        }
        .foregroundStyle(Color.text1)
        .padding(portrait ? 0 : 12)
        .background(portrait ? .clear : .black.opacity(0.86), in: .rect(cornerRadius: 14))
        .overlay { if !portrait { RoundedRectangle(cornerRadius: 14).strokeBorder(Color.line) } }
    }

    @ViewBuilder private var notice: some View {
        if let n = model.notice {
            HStack(spacing: 14) {
                Text(n.text).font(.onestFixed(14)).foregroundStyle(Color.text1).fixedSize(horizontal: false, vertical: true)
                if let a = n.action { Button(a) { model.act(on: n) }.font(.onestFixed(14, .semibold)).foregroundStyle(Color.amber).buttonStyle(PlainPress()).frame(minHeight: 32) }
            }
            .padding(.horizontal, 16).padding(.vertical, 8)
            .background(.black.opacity(0.9), in: .rect(cornerRadius: 10)).overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color.line))
            .padding(.horizontal, 16).padding(.top, 60)
            .frame(maxWidth: 560).frame(maxHeight: .infinity, alignment: .top)
        }
    }

    private func failure(_ why: String) -> some View {
        VStack(spacing: 12) {
            Text(L("Видео не открылось")).font(.onestFixed(19, .semibold)).foregroundStyle(Color.text1)
            Text(why).font(.onestFixed(14)).foregroundStyle(Color.text2).multilineTextAlignment(.center).lineLimit(3)
            HStack {
                Button(L("Повторить")) { Task { await model.retry() } }.buttonStyle(GhostButtonStyle())
                Button(L("Закрыть"), action: close).buttonStyle(GhostButtonStyle())
            }
        }
        .padding(20)
    }

    // MARK: Панели

    private func side(_ s: Sheet, width: CGFloat, inset: CGFloat) -> some View {
        VStack(spacing: 0) {
            HStack {
                Text(s.title).font(.onestFixed(19, .semibold)).foregroundStyle(Color.text1)
                Spacer()
                icon("xmark", L("Закрыть панель")) { open(s) }
            }
            .padding(.leading, 24).padding(.trailing, 12).padding(.top, 14 + inset)
            if s == .together, model.together?.room != nil { RoomPanel(model: model).padding(.horizontal, 20).padding(.top, 4).padding(.bottom, 14) } else { ScrollViewReader { proxy in
                ScrollView {
                    Group {
                        switch s {
                        case .tracks: tracks(columns: width > 600)
                        case .episodes: EpisodesPanel(model: model, proxy: proxy)
                        case .together: RoomPanel(model: model).padding(.top, 8)
                        case .settings: EmptyView()
                        }
                    }
                        .padding(.horizontal, 24).padding(.bottom, 32)
                }
            } }
        }
        .frame(width: width).background(.black)
        .overlay(alignment: .leading) { Rectangle().fill(Color.hair).frame(width: 1) }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .transition(.move(edge: .trailing).combined(with: .opacity))
    }

    /// Небольшая карточка над шестерёнкой: кадр остаётся целым. Закрывают щелчком мимо, шестерёнкой или Esc.
    private func settings(_ size: CGSize, inset: CGFloat) -> some View {
        ScrollView { PlayerSettings(model: model).padding(6) }
            .scrollBounceBehavior(.basedOnSize).frame(width: 320).frame(maxHeight: max(160, size.height - max(18, inset + 6) - 82)).fixedSize(horizontal: false, vertical: true)
            .background(Color.ink3, in: .rect(cornerRadius: 14)).clipShape(.rect(cornerRadius: 14)).shadow(color: .black.opacity(0.4), radius: 24, y: 8)
            .padding(.trailing, 28).padding(.bottom, 70).safeAreaPadding(.horizontal)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
            .transition(.opacity)
    }

    @ViewBuilder private func tracks(columns: Bool) -> some View {
        if columns {
            HStack(alignment: .top, spacing: 32) { options([.audio]); options([.subtitles]) }
        } else { options([.audio, .subtitles]) }
    }
    private func options(_ parts: [TrackOptions.Part]) -> some View {
        TrackOptions(version: model.version, versions: model.session?.versions ?? [], audioId: model.audioId, subtitleId: model.subtitleId,
                     parts: parts,
                     onAudio: { model.choose(audio: $0) }, onSubtitle: { model.choose(subtitle: $0) },
                     audioKept: model.audioKept, onKeepAudio: { model.keepAudio() },
                     offset: model.canShiftSubtitles ? model.subtitleOffset : nil, onOffset: { model.shiftSubtitles(to: $0) })
            .frame(maxWidth: .infinity, alignment: .topLeading)
    }

    /// Под кадром на вертикальном iPhone: описание, дорожки, серии. Кратко — когда полэкрана занято управлением.
    private func info(brief: Bool) -> some View {
        ScrollViewReader { proxy in ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                VStack(alignment: .leading, spacing: 6) {
                    if let e = model.session?.episode {
                        Text(L("\(model.title) · \(e.season) сезон, \(e.number) серия")).font(.onest(12, .medium, relativeTo: .caption)).foregroundStyle(Color.text2)
                        Text(e.title ?? L("\(e.number) серия")).font(.onest(24, .bold, relativeTo: .title2))
                    } else { Text(model.title).font(.onest(model.title.count > 60 ? 19 : 24, .bold, relativeTo: .title2)) }
                    if !brief, let o = model.session?.episode?.overview ?? model.session?.title.overview { Overview(text: o, size: 14) }
                }
                sections
                switch tab {
                case .episodes where model.session?.episode != nil: EpisodesPanel(model: model, proxy: proxy)
                case .together: RoomPanel(model: model)
                case .settings: PlayerSettings(model: model, row: 52).padding(.horizontal, -12)
                default: options([.audio, .subtitles])
                }
            }
            .foregroundStyle(Color.text1)
            .padding(.horizontal, 16).padding(.vertical, 18)
        } }
    }

    /// Комната на вертикальном iPhone: чату нужна вся высота под кадром.
    private var talk: some View {
        VStack(alignment: .leading, spacing: 10) {
            sections
            RoomPanel(model: model)
        }
        .padding(.horizontal, 16).padding(.top, 6).padding(.bottom, keyboard > 0 ? keyboard + 8 : 8)
    }

    private var sections: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 24) {
                ForEach([Sheet.tracks, .episodes, .together, .settings].filter { $0 == .episodes ? model.session?.episode != nil : $0 != .together || app.me != nil }, id: \.self) { id in
                    Button { tab = id } label: {
                        Text(id.short).font(.onest(15, .medium)).foregroundStyle(tab == id ? Color.text1 : .text2).frame(minHeight: 44)
                            .overlay(alignment: .bottom) { if tab == id { Capsule().fill(Color.amber).frame(height: 2) } }
                    }
                    .buttonStyle(PlainPress()).accessibilityLabel(id.title).accessibilityAddTraits(tab == id ? .isSelected : [])
                }
            }
        }
        .scrollIndicators(.hidden).scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .overlay(alignment: .bottom) { Rectangle().fill(Color.hair).frame(height: 1) }
    }
}

struct EpisodesPanel: View {
    let model: PlayerModel
    let proxy: ScrollViewProxy
    @Environment(AppModel.self) private var app
    @State private var loader = Loader<[Episode]>()
    /// Без сервера — серии, которые скачаны
    private var saved: [Episode]? {
        guard app.me == nil || loader.error != nil, let s = model.session, s.isLocal else { return nil }
        return Offline.groups(app.downloads.items.filter { $0.state == .done && $0.card.id == s.title.id }).first?.items.compactMap(\.episode).filter { $0.season == s.episode?.season }
    }
    var body: some View {
        VStack(spacing: 0) {
            if let list = loader.value ?? saved {
                ForEach(list) { e in
                    EpisodeRow(episode: e, current: e.id == model.session?.episode?.id, compact: true) { Task { await model.play(e) } }.id(e.id)
                }
                .onAppear { if let id = model.session?.episode?.id { proxy.scrollTo(id, anchor: .center) } }
            } else if let e = loader.error { Text(e).foregroundStyle(Color.text3).padding(.vertical, 30) } else { ProgressView().padding(.vertical, 30) }
        }
        .task(id: model.session?.episode?.season) {
            guard app.me != nil, let s = model.session, let season = s.episode?.season else { return }
            await loader.load(app) { try await $0.get("/api/titles/\(s.title.id)/episodes", ["season": String(season)]) }
        }
    }
}

// MARK: Таймлайн

private struct Timeline: View {
    let model: PlayerModel
    @Binding var scrubMs: Int?
    let compact: Bool
    let wide: Bool
    @State private var hoverX: CGFloat?

    private var shown: Int { scrubMs ?? model.positionMs }
    private var duration: Int { max(1, model.durationMs) }
    private func fraction(_ ms: Int) -> CGFloat { min(1, max(0, CGFloat(ms) / CGFloat(duration))) }
    private func at(_ x: CGFloat, _ width: CGFloat) -> Int { Int(min(1, max(0, x / width)) * CGFloat(duration)) }

    var body: some View {
        VStack(spacing: compact ? 0 : 4) {
            // Ширина приходит сверху, а не измеряется у самой полосы: иначе поворот экрана зацикливает раскладку
            GeometryReader { g in bar(max(1, g.size.width)) }.frame(height: 36)
            HStack(spacing: 12) {
                Text(Format.clock(shown))
                if let m = Playback.marker(at: shown, in: model.session?.markers ?? []), !wide { Text(Format.marker(m.type)).foregroundStyle(Color.text3) }
                if wide { chapters }
                Spacer(minLength: 0)
                Text("−" + Format.clock(duration - shown))
            }
            .font(.onestFixed(compact ? 11 : 13)).monospacedDigit().foregroundStyle(Color.text2)
        }
    }

    /// Таймкоды отметок: клик ведёт к началу
    private var chapters: some View {
        HStack(spacing: 14) {
            ForEach(model.session?.markers.filter { $0.type != .unknown } ?? []) { m in
                let on = m.startMs <= shown && shown < m.endMs
                Button { model.seek(to: m.startMs) } label: {
                    HStack(spacing: 5) {
                        Text(Format.clock(m.startMs)).foregroundStyle(on ? Color.amber : .text3)
                        Text(Format.marker(m.type).lowercased()).foregroundStyle(on ? Color.text1 : .text3)
                    }
                    .frame(minHeight: 28)
                }
                .buttonStyle(PlainPress())
            }
        }
        .padding(.leading, 8)
    }

    private func bar(_ width: CGFloat) -> some View {
        let thick: CGFloat = scrubMs != nil || hoverX != nil ? 6 : 4
        return ZStack(alignment: .leading) {
            Capsule().fill(.white.opacity(0.18))
            Capsule().fill(.white.opacity(0.18)).frame(width: width * fraction(model.bufferedMs))
            ForEach(model.session?.markers ?? []) { m in
                Rectangle().fill(.white.opacity(0.34)).frame(width: max(2, width * (fraction(m.endMs) - fraction(m.startMs)) - 2)).offset(x: width * fraction(m.startMs) + 1)
            }
            Capsule().fill(Color.amber).frame(width: max(thick, width * fraction(shown)))
        }
        .frame(width: width, height: thick, alignment: .leading)
        .overlay(alignment: .leading) {
            Circle().fill(Color.amber).frame(width: 14, height: 14).scaleEffect(scrubMs != nil ? 1.25 : hoverX != nil || compact ? 1 : 0.8)
                .offset(x: width * fraction(shown) - 7)
        }
        .frame(height: 36).contentShape(.rect)
        .gesture(DragGesture(minimumDistance: 0)
            .onChanged { scrubMs = at($0.location.x, width) }
            .onEnded { model.seek(to: at($0.location.x, width)); scrubMs = nil })
        .onContinuousHover { if case .active(let p) = $0 { hoverX = p.x } else { hoverX = nil } }
        .overlay(alignment: .bottomLeading) { preview(width) }
        .animation(.easeOut(duration: 0.12), value: thick)
        .accessibilityElement()
        .accessibilityLabel(L("Позиция"))
        .accessibilityValue(L("\(Format.clock(shown)) из \(Format.clock(duration))"))
        .accessibilityAdjustableAction { model.jump($0 == .increment ? 10 : -10) }
    }

    @ViewBuilder private func preview(_ width: CGFloat) -> some View {
        if let ms = scrubMs ?? hoverX.map({ at($0, width) }) {
            let w: CGFloat = compact ? 120 : 176
            VStack(spacing: 6) {
                if let b = model.session?.storyboard { PreviewFrame(board: b, ms: ms, width: w) }
                HStack(spacing: 6) {
                    Text(Format.clock(ms)).monospacedDigit()
                    if let m = Playback.marker(at: ms, in: model.session?.markers ?? []) { Text(Format.marker(m.type)).foregroundStyle(Color.text3) }
                }
                .font(.onestFixed(13, .semibold)).foregroundStyle(Color.text1).padding(.horizontal, 8).padding(.vertical, 3).background(.black, in: .rect(cornerRadius: 4))
            }
            .frame(width: w)
            .offset(x: min(max(0, width * fraction(ms) - w / 2), width - w), y: -34)
            .allowsHitTesting(false)
        }
    }
}

#if os(macOS)
private struct Volume: View {
    @Bindable var model: PlayerModel
    @State private var before: Float = 1
    var body: some View {
        HStack(spacing: 2) {
            Button {
                if model.volume > 0 { before = model.volume; model.volume = 0 } else { model.volume = before }
            } label: {
                Image(systemName: model.volume == 0 ? "speaker.slash.fill" : "speaker.wave.2.fill").font(.system(size: 16, weight: .medium)).foregroundStyle(Color.text1).frame(width: 44, height: 44)
            }
            .buttonStyle(PlainPress()).accessibilityLabel(model.volume == 0 ? L("Включить звук") : L("Выключить звук"))
            Slider(value: $model.volume, in: 0...1).controlSize(.mini).tint(.text1).frame(width: 84).accessibilityLabel(L("Громкость"))
        }
    }
}
#endif

#if os(iOS)
@MainActor
enum Orientation {
    /// Повернули кнопкой, а не рукой
    private static var turned = false
    static func set(landscape: Bool) { turned = landscape; request(landscape ? .landscapeRight : .portrait) }
    /// После плеера телефон возвращается в вертикальное положение. Раскрытый Duo — нет: лёжа он и есть обычный экран
    static func unlock(low: Bool) {
        if UIDevice.current.userInterfaceIdiom == .phone, low || turned { request(.portrait) }
        turned = false
    }
    private static func request(_ mask: UIInterfaceOrientationMask) {
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        scene?.requestGeometryUpdate(.iOS(interfaceOrientations: mask))
    }
}
#endif
