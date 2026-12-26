import CoreGraphics
import SwiftUI

/// «Не в библиотеке»: тайтлы, которых на сервере нет.
struct DiscoverSection: View {
    let query: String
    /// В самой библиотеке ничего не нашлось
    let alone: Bool
    @Environment(AppModel.self) private var app
    @State private var loader = Loader<DiscoverResult>()

    var body: some View {
        Group {
            if alone, loader.value?.items.isEmpty == true {
                MessageView(symbol: "magnifyingglass", title: L("Ничего не нашлось"), text: L("Проверьте название или попробуйте оригинальное")).padding(.top, 60)
            } else if loader.value?.items.isEmpty != true {
                VStack(alignment: .leading, spacing: 12) {
                    ShelfHeader(title: L("Не в\u{00A0}библиотеке"), reason: alone ? L("На\u{00A0}сервере ничего не\u{00A0}нашлось") : nil)
                    if let items = loader.value?.items {
                        ShelfRow { ForEach(items, id: \.key) { DiscoverCard(item: $0) } }
                    } else if let e = loader.error {
                        HStack(spacing: 14 * Metrics.scale) {
                            Text(e).font(.onest(14, relativeTo: .subheadline)).foregroundStyle(Color.text3)
                            Button(L("Повторить")) { Task { await load() } }.buttonStyle(GhostButtonStyle(compact: true))
                        }
                        .padding(.horizontal, Metrics.pad)
                    } else { ProgressView().frame(maxWidth: .infinity).padding(40) }
                }
            }
        }
        .task {
            // Описания ищет чужой сервис: ждём, пока закончат печатать
            try? await Task.sleep(for: .milliseconds(600))
            if !Task.isCancelled { await load() }
        }
    }

    private func load() async {
        await loader.load(app) { [query] in
            do { return try await $0.get("/api/discover", ["q": query]) } catch let e as APIError where e.isNotFound {
                // Старый сервер так искать не умеет
                return DiscoverResult(items: [])
            }
        }
    }
}

/// Тайтл из всего кино; тихая отметка — «есть на сервере».
struct DiscoverCard: View {
    let item: DiscoverItem
    var width = Metrics.poster
    var still = false
    /// Причина на виду, а не только в меню
    var telling = false
    var onFocus: BackdropFocus?
    @Environment(\.open) private var open
    var body: some View {
        // Подпись одна: где важна причина, там причина
        let told = telling ? item.reason : nil
        let sub = item.premiere?.when() ?? [Format.kind(item.kind, anime: item.anime), item.year.map(String.init)].compactMap(\.self).joined(separator: " · ")
        MediaCard(image: still ? item.backdropUrl ?? item.posterUrl : item.posterUrl ?? item.backdropUrl, width: width, aspect: still ? 16 / 9 : 2 / 3,
                  title: item.title, sub: told ?? (item.dub == nil ? sub : item.year.map(String.init)), label: "\(item.title), \(sub)" + (item.available ? L(", есть на сервере") : "") + (item.dub.map { ", \($0.label)" } ?? "") + (item.why.map { ". \($0)" } ?? ""),
                  dub: told == nil ? item.dub : nil, onFocus: { onFocus?(item.backdropUrl) }, action: { open(item) }) {
            if item.available {
                Image(systemName: "play.circle.fill").foregroundStyle(.white, .black.opacity(0.6)).font(.system(size: 18 * Metrics.scale))
                    .padding(8 * Metrics.scale).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
            }
        }
        .overlay(alignment: .topTrailing) { WaitBell(item: item) }
        .glance(GlanceItem(card: TitleCard(item), wide: item)) { DiscoverMenu(item: item) }
    }
}

struct DiscoverMenu: View {
    let item: DiscoverItem
    @Environment(AppModel.self) private var app
    @Environment(\.open) private var open
    var body: some View {
        if item.available, let id = item.titleId {
            Button(L("Смотреть"), systemImage: "play") { app.play(PlaybackRequest(titleId: id)) }
        } else if app.me?.canFind == true {
            Button(L("Найти раздачу"), systemImage: "magnifyingglass") { open(item, releases: true) }
        }
        Button(L("Подробнее"), systemImage: "info.circle") { open(item) }
        Button(app.inList(item) ? L("Убрать из списка") : L("В список"), systemImage: app.inList(item) ? "minus" : "plus") { Task { await app.toggleList(item) } }
        if let p = item.premiere {
            let on = app.waiting(app.titleId(item), p)
            Button(on ? L("Не\u{00A0}сообщать о\u{00A0}выходе") : L("Сообщить, когда выйдет"), systemImage: on ? "bell.slash" : "bell") { Task { await app.toggleWait(item) } }
        }
        // Почему это здесь — в самом меню: подпись под карточкой осталась бы короткой и чистой
        Section(item.why ?? "") {
            Button(L("Больше такого"), systemImage: "hand.thumbsup") { Task { await app.answer(item, .more) } }
            Button(L("Меньше такого"), systemImage: "hand.thumbsdown") { Task { await app.answer(item, .less) } }
            Button(L("Не показывать"), systemImage: "eye.slash") { Task { await app.answer(item, .hide) } }
        }
    }
}

struct BrandCard: View {
    let brand: Brand
    let scope: Scope
    var onFocus: BackdropFocus?
    @Environment(\.open) private var open
    #if os(tvOS)
    private let size = CGSize(width: 300, height: 150)
    @FocusState private var focused: Bool
    #elseif os(macOS)
    private let size = CGSize(width: 176, height: 88)
    #else
    @Environment(\.horizontalSizeClass) private var hSize
    private var size: CGSize { hSize == .regular ? CGSize(width: 176, height: 88) : CGSize(width: 124, height: 68) }
    #endif

    var body: some View {
        Button { open(.explore(brand.id, title: brand.name, scope: scope)) } label: {
            BrandLogo(brand: brand).padding(.horizontal, size.width * 0.15).padding(.vertical, size.height * 0.24)
                .frame(width: size.width, height: size.height).background(Color.ink2)
            #if !os(tvOS)
                .clipShape(.rect(cornerRadius: Metrics.radius))
            #endif
        }
        .accessibilityLabel(brand.name)
        #if os(tvOS)
        .buttonStyle(.card).focused($focused).onChange(of: focused) { if $1 { onFocus?(nil) } }
        #else
        .buttonStyle(PlainPress())
        #endif
    }
}

private struct BrandLogo: View {
    let brand: Brand
    @Environment(AppModel.self) private var app
    @State private var image: CGImage?
    @State private var failed = false
    var body: some View {
        Group {
            if let image {
                Image(decorative: image, scale: 1).resizable().scaledToFit().transition(.opacity)
            } else if failed || brand.logoUrl == nil {
                Text(brand.name).font(.onestFixed(14, .semibold)).foregroundStyle(Color.text1).multilineTextAlignment(.center).lineLimit(2).minimumScaleFactor(0.7)
            } else { Color.clear }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task(id: brand.logoUrl) {
            guard let url = app.api?.image(brand.logoUrl, width: 320) else { return }
            let i = await ImageStore.shared.image(url)?.lightened()
            if !Task.isCancelled { withAnimation(.easeOut(duration: 0.24)) { image = i; failed = i == nil } }
        }
    }
}

extension CGImage {
    /// Логотип одним светлым тоном: приходят и чёрные, и цветные, и белые. Самое тёмное в нём становится белым, остальное тем серее,
    /// чем сильнее отличается. Закрасить всё одним цветом нельзя: эмблема с буквами внутри стала бы сплошным пятном.
    /// У непрозрачной картинки фон убирается: остаётся то, что на нём нарисовано.
    @concurrent func lightened() async -> CGImage? {
        guard let c = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        c.draw(self, in: CGRect(x: 0, y: 0, width: width, height: height))
        guard let p = c.data?.assumingMemoryBound(to: UInt8.self) else { return nil }
        /// Яркость без учёта прозрачности, 0…1
        func light(_ i: Int) -> Double { (0.3 * Double(p[i]) + 0.59 * Double(p[i + 1]) + 0.11 * Double(p[i + 2])) / Double(p[i + 3]) }
        let all = stride(from: 0, to: width * height * 4, by: 4)
        let solid = all.filter { p[$0 + 3] > 200 }.map(light)
        let plate = solid.count > width * height * 9 / 10 ? light(0) : nil
        let dark = solid.min() ?? 0, range = max(0.5, (solid.max() ?? 1) - dark)
        for i in all where p[i + 3] > 0 {
            let alpha = Double(p[i + 3]), v: UInt8
            if let plate {
                v = UInt8(alpha * min(1, abs(light(i) - plate) / range))
                p[i + 3] = v
            } else { v = UInt8(alpha * (1 - 0.55 * min(1, max(0, (light(i) - dark) / range)))) }
            (p[i], p[i + 1], p[i + 2]) = (v, v, v)
        }
        return c.makeImage()
    }
}
