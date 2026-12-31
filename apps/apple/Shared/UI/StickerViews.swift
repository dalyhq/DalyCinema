import AVFoundation
import ImageIO
import SwiftUI
#if !os(tvOS)
import PhotosUI
import UniformTypeIdentifiers
#endif

/// Кадры и звуки мемов. Мемы лежат за входом, поэтому их берёт клиент сервера, а не общий кеш картинок.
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

    private var heard: AVPlayer?
    /// Послушать самому: следующее прослушивание обрывает прошлое
    func hear(_ s: Sticker, _ api: APIClient?) async {
        hush()
        guard let film = s.clipUrl.flatMap({ api?.resolve($0) }) else { return await play(s.soundUrl, volume: 1, api) }
        heard = AVPlayer(url: film)
        heard?.play()
    }
    func hush() { heard?.pause(); heard = nil; playing.forEach { $0.stop() }; playing = [] }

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

/// Значок звука: смайлик на цветном круге.
struct SoundIcon: View {
    let icon: String?
    let color: String?
    static func paint(_ name: String?) -> Color {
        let c: Int = switch name { case "red": 0xC93B32; case "orange": 0xD8701F; case "yellow": 0xC99A16; case "green": 0x3F8F48; case "teal": 0x1F8B85; case "purple": 0x7A4FC4; case "pink": 0xC64A87; default: 0x346FCE }
        return Color(red: Double(c >> 16) / 255, green: Double(c >> 8 & 255) / 255, blue: Double(c & 255) / 255)
    }
    var body: some View {
        GeometryReader { g in
            Circle().fill(Self.paint(color)).overlay { Text(verbatim: icon ?? Sticker.icons[0]).font(.system(size: g.size.width * 0.54)).fixedSize() }
        }
        .aspectRatio(1, contentMode: .fit)
    }
}

#if os(macOS)
struct FilmLayer: NSViewRepresentable {
    let player: AVPlayer
    /// Целиком, а не до краёв
    var whole = false
    func makeNSView(context: Context) -> NSView {
        let v = NSView(), l = AVPlayerLayer(player: player)
        l.videoGravity = whole ? .resizeAspect : .resizeAspectFill
        v.layer = l
        v.wantsLayer = true
        return v
    }
    func updateNSView(_ v: NSView, context: Context) {}
}
#else
struct FilmLayer: UIViewRepresentable {
    final class Surface: UIView { override class var layerClass: AnyClass { AVPlayerLayer.self } }
    let player: AVPlayer
    /// Целиком, а не до краёв
    var whole = false
    func makeUIView(context: Context) -> Surface {
        let v = Surface(), l = v.layer as! AVPlayerLayer
        l.player = player
        l.videoGravity = whole ? .resizeAspect : .resizeAspectFill
        return v
    }
    func updateUIView(_ v: Surface, context: Context) {}
}
#endif

/// Клип на кадре: идёт один раз.
private struct ClipView: View {
    let volume: Float
    @State private var player: AVPlayer
    init(url: URL, volume: Float) { self.volume = volume; _player = State(initialValue: AVPlayer(url: url)) }
    var body: some View {
        FilmLayer(player: player)
            .onAppear {
                player.volume = volume * 0.8
                // Клип не должен ни уходить на телевизор вместо кино, ни держать экран
                #if !os(visionOS)
                player.allowsExternalPlayback = false
                player.preventsDisplaySleepDuringVideoPlayback = false
                #endif
                player.play()
            }
            .onChange(of: volume) { player.volume = $1 * 0.8 }
            .onDisappear { player.pause() }
    }
}

struct StickerFace: View {
    let sticker: Sticker
    let api: APIClient?
    var small = false
    /// Есть — клип идёт с такой громкостью, нет — вместо видео немая картинка
    var volume: Float?
    @State private var clip: StickerStore.Clip?
    @Environment(\.accessibilityReduceMotion) private var calm
    var body: some View {
        GeometryReader { g in
            if let volume, let film = sticker.clipUrl.flatMap({ api?.resolve($0) }) {
                ClipView(url: film, volume: volume).clipShape(.rect(cornerRadius: 8))
            } else if sticker.imageUrl == nil {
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

/// Мемы на кадре. Пока один из них в руке, виден предпросмотр: куда ткнули или довели пальцем, туда у всех и прилетит. Двумя пальцами — размер и поворот.
struct StickerLayer: View {
    let model: PlayerModel
    let together: Together
    @Environment(AppModel.self) private var app
    private var loud: Bool { app.settings?.together?.stickerSound ?? true }
    @Environment(\.accessibilityReduceMotion) private var calm
    #if !os(tvOS)
    /// Второй палец уже крутил: отпустили — но не бросаем
    @State private var shaping = false
    @State private var began: CGPoint?
    @State private var was: (size: Double, turn: Double)?
    #endif

    var body: some View {
        GeometryReader { g in
            let box = Picture.box(in: g.size, aspect: model.pictureAspect, filled: model.filled)
            // Имя — под последним стикером каждого: рядом они бы слиплись
            let signed = Set(Dictionary(together.stuck.map { ($0.by, $0.id) }) { $1 }.values)
            ZStack(alignment: .topLeading) {
                ForEach(together.stuck) { s in
                    face(s.sticker, width: s.size * box.width, volume: loud ? model.volume : 0)
                        .rotationEffect(.degrees(s.tilt))
                        .overlay(alignment: .bottom) {
                            if signed.contains(s.id) { Text(s.name).font(.onestFixed(12, .medium)).foregroundStyle(Color.text1).shadow(color: .black, radius: 3).fixedSize().offset(y: 18 * Metrics.scale) }
                        }
                        .position(x: box.minX + s.x * box.width, y: box.minY + s.y * box.height)
                        .transition(calm ? .opacity : .asymmetric(insertion: .scale(scale: 1.7).combined(with: .opacity), removal: .opacity))
                }
                #if !os(tvOS)
                if let s = together.hand {
                    if !together.sent {
                        face(s, width: together.handSize * box.width).rotationEffect(.degrees(together.turn ?? 0)).opacity(0.75)
                            .position(x: box.minX + together.spot.x * box.width, y: box.minY + together.spot.y * box.height)
                            .allowsHitTesting(false).accessibilityHidden(true)
                    }
                    Color.clear.contentShape(.rect)
                        .gesture(aim(box).simultaneously(with: shape))
                        .onContinuousHover { if case .active(let p) = $0, let q = Picture.point(p, in: box) { together.spot = q } }
                        .accessibilityElement().accessibilityLabel(L("Приклеить посередине: \(s.name)")).accessibilityAddTraits(.isButton)
                        .accessibilityAction { together.spot = CGPoint(x: 0.5, y: 0.5); together.hurl() }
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
    #if !os(tvOS)
    private func aim(_ box: CGRect) -> some Gesture {
        DragGesture(minimumDistance: 0)
            .onChanged { v in
                if began != v.startLocation { began = v.startLocation; shaping = false }
                if !shaping, let p = Picture.point(v.location, in: box) { together.spot = p }
            }
            .onEnded { v in
                began = nil
                guard !shaping, let p = Picture.point(v.location, in: box) else { return }
                together.spot = p
                together.hurl()
            }
    }
    private var shape: some Gesture {
        MagnifyGesture().simultaneously(with: RotateGesture())
            .onChanged { v in
                shaping = true
                let from = was ?? (together.handSize, together.turn ?? 0)
                was = from
                if let m = v.first { together.handSize = from.size * m.magnification }
                if let t = v.second, together.turn != nil || abs(t.rotation.degrees) > 3 { together.turn = (from.turn + t.rotation.degrees).remainder(dividingBy: 360) }
            }
            .onEnded { _ in was = nil }
    }
    #endif
    private func face(_ s: Sticker, width: CGFloat, volume: Float? = nil) -> some View { StickerFace(sticker: s, api: model.api, volume: volume).frame(width: width, height: width / s.aspect) }
}

#if !os(tvOS)
/// Чем кидаться: мемы со звуком, картинки, эмодзи, клипы и гифки. Первое нажатие — мем в руке и слышен только себе; дальше ткнуть в кадр или нажать ещё раз.
struct StickerTray: View {
    let together: Together
    @Environment(AppModel.self) private var app
    @State private var own: [Sticker] = []
    @State private var photo: PhotosPickerItem?
    @State private var picking = false
    @State private var busy = false
    @State private var trouble: String?
    /// Что выбираем в окне файлов
    private enum Want { case picture, sound(Sticker) }
    @State private var want = Want.picture
    @State private var draft: SoundDraft?
    private var voices: [Sticker] { own.filter { $0.soundUrl != nil } }
    @State private var gifs = GifSearch()

    var body: some View {
        @Bindable var t = together
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 4) {
                Text(trouble ?? (t.hand == nil ? L("Выберите мем") : L("Ткните в\u{00A0}кадр, куда приклеить, или нажмите мем ещё раз")))
                    .font(.onest(13, relativeTo: .footnote)).foregroundStyle(trouble == nil ? Color.text2 : .text1)
                Spacer(minLength: 4)
                if busy { ProgressView().controlSize(.small) }
                if let s = t.hand, s.mine || s.voiceable, draft == nil { memeMenu(s) }
                Button { t.trayOpen = false } label: { Image(systemName: "keyboard").font(.system(size: 17, weight: .medium)).frame(width: 44, height: 44) }
                    .buttonStyle(PlainPress()).foregroundStyle(Color.text1).accessibilityLabel(L("Вернуться к чату")).help(L("Вернуться к чату"))
            }
            if let d = draft {
                SoundForm(draft: d, busy: busy) { from, name, icon, color in save(d, from, name, icon, color) } cancel: { draft = nil }.id(d.id)
            } else {
                kinds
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
                // Под сеткой: сверху он сдвинул бы плитки, и второе нажатие попало бы мимо
                if t.hand != nil {
                    HStack(spacing: 10) {
                        Image(systemName: "photo").font(.system(size: 12))
                        Slider(value: $t.handSize, in: Sticker.sizes).tint(Color.text1).accessibilityLabel(L("Размер мема"))
                        Image(systemName: "photo").font(.system(size: 20))
                        Image(systemName: "rotate.right").font(.system(size: 16)).padding(.leading, 8)
                        Slider(value: Binding { t.turn ?? 0 } set: { t.turn = Self.snap($0) }, in: -180...180).tint(Color.text3).accessibilityLabel(L("Поворот")).accessibilityValue("\(Int(t.turn ?? 0))°")
                    }
                    .foregroundStyle(Color.text3).frame(minHeight: 36)
                }
            }
        }
        .task { await gifs.allow(app.api) }
        .task(id: gifs.asked) { await gifs.look() }
        .task { if let l: [Sticker] = try? await app.api?.get("/api/stickers") { own = l } }
        .onChange(of: photo) { if let p = $1 { photo = nil; take(p) } }
        .fileImporter(isPresented: $picking, allowedContentTypes: kindsOfFile) { r in
            guard case .success(let url) = r else { return }
            let want = want
            act {
                let open = url.startAccessingSecurityScopedResource()
                defer { if open { url.stopAccessingSecurityScopedResource() } }
                let data = try Data(contentsOf: url)
                let name = String(url.deletingPathExtension().lastPathComponent.prefix(40))
                if case .sound(let to) = want {
                    // Чего не разобрал проигрыватель, то ещё может разобрать сервер
                    draft = SoundDraft(to: to, data: data, player: try? AVAudioPlayer(data: data), name: to.name, color: Sticker.colors[(voices.count * 3 + 5) % Sticker.colors.count])
                } else { try await give(data, name: name, film: UTType(filenameExtension: url.pathExtension)?.conforms(to: .movie) == true ? url.pathExtension : nil, $0) }
            }
        }
        .onChange(of: t.hand) { if let to = draft?.to, $1?.id != to.id { draft = nil } }
        .onDisappear { t.hand = nil; StickerStore.shared.hush() }
    }

    private var kindsOfFile: [UTType] { if case .sound = want { [.audio, .mpeg4Movie, .quickTimeMovie] } else { [.png, .jpeg, .webP, .gif, .mpeg4Movie, .quickTimeMovie] } }
    /// К прямому углу прилипает: ровно пальцем не попасть
    private static func snap(_ a: Double) -> Double { let n = (a / 90).rounded() * 90; return abs(a - n) < 5 ? n : a }
    /// Свои мемы, а с ключом службы — клипы, гифки и гифки без фона.
    private var kinds: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 18) {
                tab(L("Мемы"), nil)
                if gifs.access != nil {
                    tab(L("Клипы"), .clips)
                    tab(L("Гифки"), .gifs)
                    tab(L("Без фона"), .stickers)
                }
            }
        }
        .scrollIndicators(.hidden)
    }
    private func tab(_ name: String, _ k: GifKind?) -> some View {
        let on = gifs.kind == k
        return Button { gifs.kind = k; together.hand = nil; StickerStore.shared.hush() } label: {
            Text(name).font(.onest(14, .medium)).foregroundStyle(on ? Color.text1 : .text2).frame(minHeight: 40)
                .overlay(alignment: .bottom) { if on { Capsule().fill(Color.amber).frame(height: 2) } }.contentShape(.rect)
        }
        .buttonStyle(PlainPress()).accessibilityAddTraits(on ? .isSelected : [])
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
            PhotosPicker(selection: $photo, matching: .any(of: [.images, .videos]), preferredItemEncoding: .compatible) { Label(L("Из фото"), systemImage: "photo.on.rectangle") }
            Button(L("Из файлов"), systemImage: "folder") { want = .picture; picking = true }
        } label: {
            VStack(spacing: 4) {
                Image(systemName: "plus").font(.system(size: 20, weight: .medium))
                Text(L("Свой мем")).font(.onestFixed(11)).lineLimit(1).minimumScaleFactor(0.8)
            }
            .foregroundStyle(Color.text2).frame(maxWidth: .infinity, minHeight: 64).background(Color.fill1, in: .rect(cornerRadius: 10)).contentShape(.rect)
        }
        .menuStyleQuiet().disabled(busy).accessibilityLabel(L("Свой мем"))
    }
    /// Первое нажатие слышно только себе, второе — летит всем туда, где предпросмотр
    private func tap(_ s: Sticker) {
        trouble = nil
        StickerStore.shared.hush()
        if together.hand?.id == s.id { together.hurl(); return }
        together.hand = s
        #if os(visionOS)
        // Кадр здесь далеко и руками до него не дотянуться: место выбираем сами
        together.spot = CGPoint(x: .random(in: 0.2...0.8), y: .random(in: 0.2...0.7))
        #endif
        if s.loud { Task { await StickerStore.shared.hear(s, app.api) } }
    }
    private func tile(_ s: Sticker) -> some View {
        let on = together.hand?.id == s.id
        // На гифку в руке звук уже могли положить
        let s = on ? together.hand ?? s : s
        return Button { tap(s) } label: {
            StickerFace(sticker: s, api: app.api, small: true)
                .padding(s.gif == nil ? 8 : 2).frame(maxWidth: .infinity).frame(height: s.gif == nil ? 64 : 76)
                .background(on ? Color.fill2 : Color.fill1, in: .rect(cornerRadius: 10))
                .overlay { if on { RoundedRectangle(cornerRadius: 10).strokeBorder(Color.amber, lineWidth: 2) } }
                .overlay(alignment: .bottomTrailing) {
                    if s.soundIcon != nil { SoundIcon(icon: s.soundIcon, color: s.soundColor).frame(width: 24).padding(3) } else if s.loud, s.gif == nil { Image(systemName: s.clipUrl == nil ? "speaker.wave.2.fill" : "play.fill").font(.system(size: 9)).foregroundStyle(Color.text2).padding(5) }
                }
                .contentShape(.rect)
        }
        .buttonStyle(PlainPress()).accessibilityLabel(s.by.map { s.mine ? s.name : "\(s.name), \($0)" } ?? s.name).accessibilityAddTraits(on ? .isSelected : []).help(s.name)
    }
    @ViewBuilder private func memeItems(_ s: Sticker) -> some View {
        if s.voiceable, s.soundUrl == nil {
            Menu(L("Добавить звук"), systemImage: "music.note") {
                if s.gif == nil { Button(L("Из файлов"), systemImage: "folder") { want = .sound(s); picking = true } }
                ForEach(voices) { x in Button("\(x.soundIcon ?? Sticker.icons[0]) \(x.name)") { borrow(s, x) } }
                // Гифку службы у себя хранить нельзя, поэтому на неё ложится только готовый звук
                if s.gif != nil, voices.isEmpty { Text(L("Сначала добавьте звук к\u{00A0}любой картинке на\u{00A0}вкладке «Мемы»")) }
            }
        } else if s.voiceable {
            Button(L("Послушать"), systemImage: "play") { Task { await StickerStore.shared.hear(s, app.api) } }
            if s.gif == nil {
                Button(L("Значок"), systemImage: "face.smiling") { draft = SoundDraft(to: s) }
                Button(L("Заменить звук"), systemImage: "music.note") { want = .sound(s); picking = true }
            }
            Button(L("Убрать звук"), systemImage: "speaker.slash") {
                if s.gif != nil { together.hand = s.voiced(by: nil) } else { act { put(try await $0.send("DELETE", "/api/stickers/\(s.id)/sound")) } }
            }
        }
        if s.mine { Button(L("Удалить мем"), systemImage: "trash", role: .destructive) { act { try await $0.call("DELETE", "/api/stickers/\(s.id)"); own.removeAll { $0.id == s.id }; together.hand = nil } } }
    }
    private func memeMenu(_ s: Sticker) -> some View {
        Menu { memeItems(s) } label: { Image(systemName: "ellipsis").font(.system(size: 17, weight: .medium)).foregroundStyle(Color.text1).frame(width: 44, height: 44).contentShape(.rect) }
            .menuStyleQuiet().disabled(busy).accessibilityLabel(L("Мем: \(s.name)"))
    }

    private func take(_ p: PhotosPickerItem) {
        act {
            guard let data = try await p.loadTransferable(type: Data.self) else { return }
            let film = p.supportedContentTypes.first { $0.conforms(to: .movie) }
            try await give(data, name: L("Мем"), film: film.map { $0.preferredFilenameExtension ?? "mov" }, $0)
        }
    }
    /// Длинное видео сначала режем, остальное сразу на сервер. `film` — расширение: без него проигрыватель файл не узнает
    private func give(_ data: Data, name: String, film: String?, _ api: APIClient) async throws {
        if let film {
            guard data.count <= Sticker.heaviest else { trouble = L("Видео\u{00A0}— не\u{00A0}больше 50\u{00A0}МБ"); return }
            let file = FileManager.default.temporaryDirectory.appending(path: "meme-\(UUID().uuidString).\(film)")
            try data.write(to: file)
            if let long = try? await AVURLAsset(url: file).load(.duration).seconds, long > Sticker.clipLong + 0.2 {
                draft = SoundDraft(data: data, reel: .init(file: file, long: long), name: name)
                return
            }
            try? FileManager.default.removeItem(at: file)
        }
        put(try await api.upload("/api/stickers", data, ["name": name]))
    }
    private func borrow(_ s: Sticker, _ x: Sticker) {
        if s.gif != nil { together.hand = s.voiced(by: x) } else { act { put(try await $0.upload("/api/stickers/\(s.id)/sound", Data(), ["like": x.id, "name": s.name])) } }
        Task { await StickerStore.shared.hear(x, app.api) }
    }
    private func save(_ d: SoundDraft, _ from: Double, _ name: String, _ icon: String, _ color: String) {
        act {
            let at = String(Int(from * 1000))
            if let to = d.to {
                let look = ["name": name, "icon": icon, "color": color]
                if let data = d.data { put(try await $0.upload("/api/stickers/\(to.id)/sound", data, look.merging(["from": at]) { $1 })) } else {
                    put(try await $0.send("PATCH", "/api/stickers/\(to.id)", JSONBody(look.mapValues { .string($0) })))
                }
            } else if let data = d.data { put(try await $0.upload("/api/stickers", data, ["name": name, "from": at])) }
            draft = nil
        }
    }
    /// Новый — вперёд, прежний — на своё место; и сразу в руку
    private func put(_ s: Sticker) {
        if let i = own.firstIndex(where: { $0.id == s.id }) { own[i] = s } else { own.insert(s, at: 0) }
        together.hand = s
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

/// Звук для мема или своё видео (`reel`), из которого берут кусок. Нет `data` — меняем только значок.
struct SoundDraft: Identifiable {
    let id = UUID()
    var to: Sticker?
    var data: Data?
    var player: AVAudioPlayer?
    var reel: Reel?
    struct Reel { let file: URL; let long: Double }
    var name = ""
    var color = "blue"
}
/// Какой кусок взять: шесть секунд звука или десять видео. У звука ещё и значок. Подвинул — сразу услышал.
private struct SoundForm: View {
    let draft: SoundDraft
    let busy: Bool
    let save: (Double, String, String, String) -> Void
    let cancel: () -> Void
    @State private var from = 0.0
    @State private var name: String
    @State private var icon: String
    @State private var color: String
    @State private var hearing: Task<Void, Never>?
    @State private var film: AVPlayer?
    init(draft: SoundDraft, busy: Bool, save: @escaping (Double, String, String, String) -> Void, cancel: @escaping () -> Void) {
        (self.draft, self.busy, self.save, self.cancel) = (draft, busy, save, cancel)
        _name = State(initialValue: draft.to?.name ?? draft.name)
        _film = State(initialValue: draft.reel.map { AVPlayer(url: $0.file) })
        _icon = State(initialValue: draft.to?.soundIcon ?? Sticker.icons[0])
        _color = State(initialValue: draft.to?.soundColor ?? draft.color)
    }
    /// Встроенный рисунок со звуком и видео — новые мемы, им нужно имя
    private var fresh: Bool { draft.to?.mine != true }
    private var take: Double { film == nil ? Sticker.soundLong : Sticker.clipLong }
    private var long: Double { draft.reel?.long ?? draft.player?.duration ?? 0 }
    private var cutting: String { L("Выберите до\u{00A0}\(Int(take))\u{00A0}секунд") }
    /// Короткий берём целиком, выбирать в нём нечего
    private var spare: Double { long - take }
    private func clock(_ s: Double) -> String { Format.clock(Int(s * 1000)) }
    private static let words: [String: String] = ["red": L("Красный"), "orange": L("Оранжевый"), "yellow": L("Жёлтый"), "green": L("Зелёный"), "teal": L("Бирюзовый"), "blue": L("Синий"), "purple": L("Фиолетовый"), "pink": L("Розовый")]

    var body: some View {
        VStack(spacing: 8) {
            ScrollView {
                VStack(spacing: 10) {
                    if let film { FilmLayer(player: film, whole: true).frame(height: 150).clipShape(.rect(cornerRadius: 8)).accessibilityHidden(true) }
                    if spare > 0.2 {
                        HStack {
                            Text(cutting).foregroundStyle(Color.text2)
                            Spacer(minLength: 8)
                            Text(verbatim: "\(clock(from)) – \(clock(from + take))").monospacedDigit().foregroundStyle(Color.text1)
                        }
                        .font(.onest(13, relativeTo: .footnote))
                        Slider(value: $from, in: 0...spare) { if $0 { hush() } else { hear() } }
                            .tint(Color.amber).frame(minHeight: 44).accessibilityLabel(cutting).accessibilityValue(clock(from))
                    }
                    if film != nil { InputField(label: L("Название"), text: $name, limit: 40) } else { look }
                }
            }
            .scrollIndicators(.hidden)
            HStack(spacing: 18) {
                if draft.player != nil || film != nil { Button(hearing == nil ? L("Послушать") : L("Остановить")) { if hearing == nil { hear() } else { hush() } } }
                Button(L("Отмена"), action: cancel)
                Spacer(minLength: 0)
                Button(L("Сохранить")) { hush(); save(from, name, icon, color) }.foregroundStyle(Color.amber).disabled(busy)
            }
            .font(.onest(14, .semibold)).lineLimit(1).foregroundStyle(Color.text1).buttonStyle(PlainPress()).frame(minHeight: 44)
        }
        .onChange(of: from) { if hearing == nil { film?.seek(to: CMTime(seconds: $1, preferredTimescale: 600)) } }
        #if !os(visionOS)
        .onAppear { film?.allowsExternalPlayback = false }
        #endif
        .onDisappear { hush(); if let f = draft.reel?.file { try? FileManager.default.removeItem(at: f) } }
    }
    @ViewBuilder private var look: some View {
        HStack(spacing: 12) {
            SoundIcon(icon: icon, color: color).frame(width: 44).accessibilityHidden(true)
            if fresh { InputField(label: L("Название"), text: $name, limit: 40) } else { Spacer(minLength: 0) }
        }
        HStack(spacing: 0) {
            ForEach(Sticker.colors, id: \.self) { c in
                Button { color = c } label: {
                    Circle().fill(SoundIcon.paint(c)).frame(width: 26, height: 26).padding(4)
                        .overlay { if color == c { Circle().strokeBorder(Color.text1, lineWidth: 2) } }
                        .frame(maxWidth: .infinity, minHeight: 44).contentShape(.rect)
                }
                .buttonStyle(PlainPress()).accessibilityLabel(Self.words[c] ?? c).accessibilityAddTraits(color == c ? .isSelected : [])
            }
        }
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 44), spacing: 2)], spacing: 2) {
            ForEach(Sticker.icons, id: \.self) { i in
                Button { icon = i } label: {
                    Text(verbatim: i).font(.system(size: 25)).frame(maxWidth: .infinity, minHeight: 44)
                        .background(icon == i ? Color.fill2 : .clear, in: .rect(cornerRadius: 8)).contentShape(.rect)
                }
                .buttonStyle(PlainPress()).accessibilityAddTraits(icon == i ? .isSelected : [])
            }
        }
    }
    private func hush() { hearing?.cancel(); hearing = nil; draft.player?.pause(); film?.pause() }
    private func hear() {
        hush()
        draft.player?.currentTime = from
        draft.player?.play()
        film?.seek(to: CMTime(seconds: from, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
        film?.play()
        hearing = Task {
            try? await Task.sleep(for: .seconds(min(take, long)))
            if !Task.isCancelled { hush() }
        }
    }
}
#endif
