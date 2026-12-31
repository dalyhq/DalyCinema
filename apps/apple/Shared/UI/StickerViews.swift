import AVFoundation
import ImageIO
import SwiftUI
#if !os(tvOS)
import PhotosUI
import UniformTypeIdentifiers
#endif

/// Кадры стикеров и звуки. Мемы лежат за входом, поэтому их берёт клиент сервера, а не общий кеш картинок.
@MainActor
final class StickerStore {
    static let shared = StickerStore()
    struct Clip: Sendable { var frames: [CGImage]; var ends: [Double] }
    private var clips: [String: Clip] = [:]
    private var order: [String] = []
    private var weight = 0
    /// Чужой службе — ни куки, ни ключа от нашего сервера
    nonisolated static let outside: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.httpShouldSetCookies = false
        c.timeoutIntervalForRequest = 12
        return URLSession(configuration: c)
    }()
    private var sounds: [String: Data] = [:]
    private var playing: [AVAudioPlayer] = []

    /// `small` — для лотка: там их десятки, крупные съели бы память
    func clip(_ s: Sticker, _ api: APIClient?, small: Bool = false) async -> Clip? {
        guard let path = small ? s.gif?.thumb ?? s.imageUrl : s.imageUrl else { return nil }
        let key = small ? "small " + path : path
        if let hit = clips[key] { return hit }
        var data = s.drawing.flatMap { Bundle.main.url(forResource: $0, withExtension: "png", subdirectory: "stickers") }.flatMap { try? Data(contentsOf: $0) }
        if data == nil {
            if s.foreign {
                guard let url = URL(string: path), let (d, r) = try? await Self.outside.data(from: url), (r as? HTTPURLResponse)?.statusCode == 200 else { return nil }
                data = d
            } else { data = try? await api?.data(path) }
        }
        guard let data, let clip = await Self.decode(data, side: small ? 160 : 512, most: small ? 20 : 60) else { return nil }
        if clips[key] == nil { order.append(key); weight += Self.weigh(clip) }
        clips[key] = clip
        while weight > 150_000_000, order.count > 1, let old = clips.removeValue(forKey: order.removeFirst()) { weight -= Self.weigh(old) }
        return clip
    }
    private static func weigh(_ c: Clip) -> Int { c.frames.reduce(0) { $0 + $1.bytesPerRow * $1.height } }
    private nonisolated static func decode(_ data: Data, side: Int, most: Int) async -> Clip? {
        guard let src = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        let o: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceShouldCacheImmediately: true, kCGImageSourceThumbnailMaxPixelSize: side]
        var frames: [CGImage] = [], ends: [Double] = [], at = 0.0
        // Длинную не обрезаем, а прореживаем: иначе шутка кончится на середине
        let count = CGImageSourceGetCount(src), step = max(1, (count + most - 1) / most)
        for i in 0..<count {
            let p = CGImageSourceCopyPropertiesAtIndex(src, i, nil) as? [CFString: Any]
            let gif = p?[kCGImagePropertyGIFDictionary] as? [CFString: Any], webp = p?[kCGImagePropertyWebPDictionary] as? [CFString: Any]
            let d = (gif?[kCGImagePropertyGIFUnclampedDelayTime] ?? webp?[kCGImagePropertyWebPUnclampedDelayTime]) as? Double ?? 0.1
            at += d < 0.02 ? 0.1 : d
            if i % step == 0, let f = CGImageSourceCreateThumbnailAtIndex(src, i, o as CFDictionary) { frames.append(f); ends.append(at) } else if !ends.isEmpty { ends[ends.count - 1] = at }
        }
        return frames.isEmpty ? nil : Clip(frames: frames, ends: ends)
    }

    /// Звук мема. У остальных — тишина: на кадре их и так видно
    func play(_ path: String?, volume: Float, _ api: APIClient?) async {
        guard let path, volume > 0 else { return }
        if sounds[path] == nil { sounds[path] = try? await api?.data(path) }
        guard let d = sounds[path], let p = try? AVAudioPlayer(data: d) else { return }
        playing.removeAll { !$0.isPlaying }
        p.volume = volume * 0.8
        p.play()
        playing.append(p)
        if sounds.count > 30 { sounds = [path: d] }
    }
}

struct StickerFace: View {
    let sticker: Sticker
    let api: APIClient?
    var small = false
    @State private var clip: StickerStore.Clip?
    @Environment(\.accessibilityReduceMotion) private var calm
    var body: some View {
        GeometryReader { g in
            if sticker.imageUrl == nil {
                Text(sticker.id).font(.system(size: g.size.width * 0.82)).minimumScaleFactor(0.3).lineLimit(1).frame(width: g.size.width, height: g.size.height)
            } else if let c = clip {
                if c.frames.count > 1, !calm, let long = c.ends.last {
                    TimelineView(.animation(minimumInterval: 0.04)) { t in
                        let at = t.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: long)
                        picture(c.frames[c.ends.firstIndex { $0 > at } ?? 0])
                    }
                } else { picture(c.frames[0]) }
            }
        }
        .aspectRatio(sticker.aspect, contentMode: .fit)
        .task(id: sticker.imageUrl) { clip = await StickerStore.shared.clip(sticker, api, small: small) }
    }
    private func picture(_ i: CGImage) -> some View { Image(decorative: i, scale: 1).resizable().scaledToFit() }
}

/// Стикеры на кадре. Пока один из них в руке, слой ловит нажатия: куда ткнули, туда у всех и прилетит.
struct StickerLayer: View {
    let model: PlayerModel
    let together: Together
    @Environment(AppModel.self) private var app
    private var loud: Bool { app.settings?.together?.stickerSound ?? true }
    @Environment(\.accessibilityReduceMotion) private var calm
    @State private var hover: CGPoint?

    var body: some View {
        GeometryReader { g in
            let box = Picture.box(in: g.size, aspect: model.pictureAspect, filled: model.filled)
            // Имя — под последним стикером каждого: рядом они бы слиплись
            let signed = Set(Dictionary(together.stuck.map { ($0.by, $0.id) }) { $1 }.values)
            ZStack(alignment: .topLeading) {
                ForEach(together.stuck) { s in
                    face(s.sticker, width: s.size * box.width)
                        .rotationEffect(.degrees(s.tilt))
                        .overlay(alignment: .bottom) {
                            if signed.contains(s.id) { Text(s.name).font(.onestFixed(12, .medium)).foregroundStyle(Color.text1).shadow(color: .black, radius: 3).fixedSize().offset(y: 18 * Metrics.scale) }
                        }
                        .position(x: box.minX + s.x * box.width, y: box.minY + s.y * box.height)
                        .transition(calm ? .opacity : .asymmetric(insertion: .scale(scale: 1.7).combined(with: .opacity), removal: .opacity))
                }
                #if !os(tvOS)
                if let s = together.hand {
                    Color.clear.contentShape(.rect)
                        .gesture(SpatialTapGesture().onEnded { v in if let p = Picture.point(v.location, in: box) { together.hurl(x: p.x, y: p.y) } })
                        .onContinuousHover { if case .active(let p) = $0 { hover = p } else { hover = nil } }
                        .accessibilityElement().accessibilityLabel(L("Приклеить посередине: \(s.name)")).accessibilityAddTraits(.isButton)
                        .accessibilityAction { together.hurl(x: 0.5, y: 0.5) }
                    #if os(macOS)
                    if let h = hover, Picture.point(h, in: box) != nil {
                        face(s, width: together.handSize * box.width).opacity(0.7).position(h).allowsHitTesting(false)
                    }
                    #endif
                }
                #endif
            }
            .animation(.easeOut(duration: 0.16), value: together.stuck)
        }
        .clipped()
        .allowsHitTesting(together.hand != nil)
        .onChange(of: together.stuck) { was, now in
            guard loud else { return }
            for s in now where !was.contains(where: { $0.id == s.id }) { Task { await StickerStore.shared.play(s.sticker.soundUrl, volume: model.volume, model.api) } }
        }
    }
    private func face(_ s: Sticker, width: CGFloat) -> some View { StickerFace(sticker: s, api: model.api).frame(width: width, height: width / s.aspect) }
}

#if !os(tvOS)
/// Чем кидаться: свои мемы и мемы друзей, примерка, эмодзи. Выбрать и ткнуть в кадр.
struct StickerTray: View {
    let together: Together
    @Environment(AppModel.self) private var app
    @State private var own: [Sticker] = []
    @State private var photo: PhotosPickerItem?
    @State private var picking = false
    @State private var busy = false
    @State private var trouble: String?
    /// Кому выбираем звук; nil — выбираем картинку
    @State private var voiced: Sticker?
    @State private var cut: SoundCut?
    @State private var gifs = GifSearch()

    var body: some View {
        @Bindable var t = together
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 4) {
                Text(trouble ?? (Self.throwsAtOnce ? L("Выбранный стикер увидят все в\u{00A0}комнате") : t.hand == nil ? L("Выберите стикер и\u{00A0}ткните в\u{00A0}кадр") : L("Теперь ткните в\u{00A0}кадр")))
                    .font(.onest(13, relativeTo: .footnote)).foregroundStyle(trouble == nil ? Color.text2 : .text1)
                Spacer(minLength: 4)
                if busy { ProgressView().controlSize(.small) }
                if let s = t.hand, s.mine { memeMenu(s) }
                Button { t.trayOpen = false } label: { Image(systemName: "keyboard").font(.system(size: 17, weight: .medium)).frame(width: 44, height: 44) }
                    .buttonStyle(PlainPress()).foregroundStyle(Color.text1).accessibilityLabel(L("Вернуться к чату")).help(L("Вернуться к чату"))
            }
            if gifs.access != nil { kinds }
            if let c = cut {
                SoundCutter(cut: c, busy: busy) { from in act { changed(try await Self.voice(c.sticker, c.data, from: from, $0)); cut = nil } } cancel: { cut = nil }.id(c.id)
            } else if t.hand != nil {
                HStack(spacing: 10) {
                    Image(systemName: "photo").font(.system(size: 12))
                    Slider(value: $t.handSize, in: Sticker.sizes).tint(Color.text1).accessibilityLabel(L("Размер стикера"))
                    Image(systemName: "photo").font(.system(size: 20))
                }
                .foregroundStyle(Color.text3).frame(minHeight: 36)
            }
            if gifs.kind != nil { found } else {
                ScrollView {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 64), spacing: 8)], spacing: 8) {
                        add
                        ForEach(own + Sticker.drawings + Sticker.emoji) { tile($0) }
                    }
                    .padding(.vertical, 2)
                }
                .scrollIndicators(.hidden)
            }
        }
        .task { await gifs.allow(app.api) }
        .task(id: gifs.asked) { await gifs.look() }
        .task { if let l: [Sticker] = try? await app.api?.get("/api/stickers") { own = l } }
        .onChange(of: photo) { if let p = $1 { photo = nil; take(p) } }
        .fileImporter(isPresented: $picking, allowedContentTypes: voiced == nil ? [.png, .jpeg, .webP, .gif] : [.audio, .mpeg4Movie]) { r in
            guard case .success(let url) = r else { return }
            let to = voiced
            act {
                let open = url.startAccessingSecurityScopedResource()
                defer { if open { url.stopAccessingSecurityScopedResource() } }
                let data = try Data(contentsOf: url)
                if let to {
                    // Чего не разобрал проигрыватель, то ещё может разобрать сервер
                    if let p = try? AVAudioPlayer(data: data), p.duration > Sticker.soundLong + 0.2 { cut = SoundCut(sticker: to, data: data, player: p) } else { changed(try await Self.voice(to, data, from: 0, $0)) }
                } else { try await send(data, name: url.deletingPathExtension().lastPathComponent, $0) }
            }
        }
        .onChange(of: t.hand) { if let c = cut, !Self.throwsAtOnce, $1?.id != c.sticker.id { cut = nil } }
        .onDisappear { t.hand = nil }
    }

    /// Свои стикеры, гифки и гифки без фона.
    private var kinds: some View {
        HStack(spacing: 18) {
            ForEach([(nil, L("Стикеры")), (GifKind.gifs, L("Гифки")), (.stickers, L("Без фона"))] as [(GifKind?, String)], id: \.1) { k, name in
                Button { gifs.kind = k; together.hand = nil } label: {
                    Text(name).font(.onest(14, .medium)).foregroundStyle(gifs.kind == k ? Color.text1 : .text2).frame(minHeight: 40)
                        .overlay(alignment: .bottom) { if gifs.kind == k { Capsule().fill(Color.amber).frame(height: 2) } }.contentShape(.rect)
                }
                .buttonStyle(PlainPress()).accessibilityAddTraits(gifs.kind == k ? .isSelected : [])
            }
        }
    }
    @ViewBuilder private var found: some View {
        @Bindable var g = gifs
        // Подпись поля — условие службы: её не переводим
        TextField("Search KLIPY", text: $g.q).textFieldStyle(.plain).font(.onest(15)).foregroundStyle(Color.text1).autocorrectionDisabled().submitLabel(.search)
            .padding(.horizontal, 12).frame(minHeight: 40).background(Color.fill1, in: .rect(cornerRadius: 10))
        ScrollView {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 96), spacing: 8)], spacing: 8) {
                ForEach(gifs.found) { s in tile(s).onAppear { if s.id == gifs.found.last?.id { Task { await gifs.more() } } } }
            }
            .padding(.vertical, 2)
            if let p = gifs.trouble {
                VStack(spacing: 6) {
                    Text(p).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text2).multilineTextAlignment(.center)
                    Button(L("Повторить")) { Task { await gifs.more() } }.font(.onest(14, .semibold)).foregroundStyle(Color.amber).buttonStyle(PlainPress()).frame(minHeight: 44)
                }
                .frame(maxWidth: .infinity).padding(.vertical, 12)
            } else if gifs.busy { ProgressView().frame(maxWidth: .infinity).padding(.vertical, 16) } else if gifs.found.isEmpty {
                Text(L("Ничего не нашлось")).font(.onest(13, relativeTo: .footnote)).foregroundStyle(Color.text3).frame(maxWidth: .infinity).padding(.vertical, 16)
            }
        }
        .scrollIndicators(.hidden)
    }

    private var add: some View {
        Menu {
            PhotosPicker(selection: $photo, matching: .images, preferredItemEncoding: .compatible) { Label(L("Из фото"), systemImage: "photo.on.rectangle") }
            Button(L("Из файлов"), systemImage: "folder") { voiced = nil; picking = true }
        } label: {
            VStack(spacing: 4) {
                Image(systemName: "plus").font(.system(size: 20, weight: .medium))
                Text(L("Свой мем")).font(.onestFixed(11)).lineLimit(1).minimumScaleFactor(0.8)
            }
            .foregroundStyle(Color.text2).frame(maxWidth: .infinity, minHeight: 64).background(Color.fill1, in: .rect(cornerRadius: 10)).contentShape(.rect)
        }
        .menuStyleQuiet().disabled(busy).accessibilityLabel(L("Свой мем"))
    }
    private func tile(_ s: Sticker) -> some View {
        let on = together.hand?.id == s.id
        return Button { trouble = nil; if Self.throwsAtOnce { hurl(s) } else { together.hand = on ? nil : s } } label: {
            StickerFace(sticker: s, api: app.api, small: true).padding(s.gif == nil ? 8 : 2).frame(maxWidth: .infinity).frame(height: s.gif == nil ? 64 : 76)
                .background(on ? Color.fill2 : Color.fill1, in: .rect(cornerRadius: 10))
                .overlay { if on { RoundedRectangle(cornerRadius: 10).strokeBorder(Color.amber, lineWidth: 2) } }
                .overlay(alignment: .bottomTrailing) { if s.soundUrl != nil { Image(systemName: "speaker.wave.2.fill").font(.system(size: 9)).foregroundStyle(Color.text2).padding(5) } }
                .contentShape(.rect)
        }
        .buttonStyle(PlainPress()).accessibilityLabel(s.by.map { s.mine ? s.name : "\(s.name), \($0)" } ?? s.name).accessibilityAddTraits(on ? .isSelected : []).help(s.name)
        #if os(visionOS)
            .contextMenu { if s.mine { memeItems(s) } }
        #endif
    }
    #if os(visionOS)
    /// Кадр здесь далеко и руками до него не дотянуться: стикер летит сразу, в случайное место
    private static let throwsAtOnce = true
    #else
    private static let throwsAtOnce = false
    #endif
    private func hurl(_ s: Sticker) {
        together.hand = s
        together.hurl(x: .random(in: 0.2...0.8), y: .random(in: 0.2...0.8))
        together.hand = nil
    }
    @ViewBuilder private func memeItems(_ s: Sticker) -> some View {
        if s.soundUrl == nil { Button(L("Добавить звук"), systemImage: "music.note") { voiced = s; picking = true } } else {
            Button(L("Послушать"), systemImage: "play") { Task { await StickerStore.shared.play(s.soundUrl, volume: 1, app.api) } }
            Button(L("Заменить звук"), systemImage: "music.note") { voiced = s; picking = true }
            Button(L("Убрать звук"), systemImage: "speaker.slash") { act { changed(try await $0.send("DELETE", "/api/stickers/\(s.id)/sound")) } }
        }
        Button(L("Удалить стикер"), systemImage: "trash", role: .destructive) { act { try await $0.call("DELETE", "/api/stickers/\(s.id)"); own.removeAll { $0.id == s.id }; together.hand = nil } }
    }
    private func memeMenu(_ s: Sticker) -> some View {
        Menu { memeItems(s) } label: { Image(systemName: "ellipsis").font(.system(size: 17, weight: .medium)).foregroundStyle(Color.text1).frame(width: 44, height: 44).contentShape(.rect) }
            .menuStyleQuiet().disabled(busy).accessibilityLabel(L("Мем: \(s.name)"))
    }

    private func take(_ p: PhotosPickerItem) {
        act {
            guard let data = try await p.loadTransferable(type: Data.self) else { return }
            try await send(data, name: L("Мем"), $0)
        }
    }
    private func send(_ data: Data, name: String, _ api: APIClient) async throws {
        let s: Sticker = try await api.upload("/api/stickers", data, ["name": name])
        own.insert(s, at: 0)
        if !Self.throwsAtOnce { together.hand = s }
    }
    private static func voice(_ s: Sticker, _ data: Data, from: Double, _ api: APIClient) async throws -> Sticker {
        try await api.upload("/api/stickers/\(s.id)/sound", data, ["from": String(Int(from * 1000))])
    }
    private func changed(_ s: Sticker) {
        own = own.map { $0.id == s.id ? s : $0 }
        if together.hand?.id == s.id { together.hand = s }
    }
    private func act(_ work: @escaping @MainActor (APIClient) async throws -> Void) {
        guard let api = app.api, !busy else { return }
        busy = true
        trouble = nil
        Task {
            // Плеер закрывает весь экран, поэтому об ошибке говорим здесь же
            do { try await work(api) } catch { trouble = error.localizedDescription }
            busy = false
        }
    }
}

/// Звук длиннее нужного: ждём, пока человек выберет место.
struct SoundCut: Identifiable {
    let id = UUID()
    let sticker: Sticker
    let data: Data
    let player: AVAudioPlayer
}
/// Какие шесть секунд взять: подвинул — сразу услышал.
private struct SoundCutter: View {
    let cut: SoundCut
    let busy: Bool
    let save: (Double) -> Void
    let cancel: () -> Void
    @State private var from = 0.0
    @State private var hearing: Task<Void, Never>?
    private func clock(_ s: Double) -> String { Format.clock(Int(s * 1000)) }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(L("Выберите до\u{00A0}6\u{00A0}секунд")).foregroundStyle(Color.text2)
                Spacer(minLength: 8)
                Text(verbatim: "\(clock(from)) – \(clock(from + Sticker.soundLong))").monospacedDigit().foregroundStyle(Color.text1)
            }
            .font(.onest(13, relativeTo: .footnote))
            Slider(value: $from, in: 0...(cut.player.duration - Sticker.soundLong)) { if $0 { hush() } else { hear() } }
                .tint(Color.amber).frame(minHeight: 44).accessibilityLabel(L("Выберите до\u{00A0}6\u{00A0}секунд")).accessibilityValue(clock(from))
            HStack(spacing: 18) {
                Button(hearing == nil ? L("Послушать") : L("Остановить")) { if hearing == nil { hear() } else { hush() } }
                Button(L("Отмена"), action: cancel)
                Spacer(minLength: 0)
                Button(L("Сохранить")) { hush(); save(from) }.foregroundStyle(Color.amber).disabled(busy)
            }
            .font(.onest(14, .semibold)).lineLimit(1).foregroundStyle(Color.text1).buttonStyle(PlainPress()).frame(minHeight: 44)
        }
        .onDisappear { hush() }
    }
    private func hush() { hearing?.cancel(); hearing = nil; cut.player.pause() }
    private func hear() {
        hush()
        cut.player.currentTime = from
        cut.player.play()
        hearing = Task {
            try? await Task.sleep(for: .seconds(Sticker.soundLong))
            if !Task.isCancelled { hush() }
        }
    }
}
#endif
