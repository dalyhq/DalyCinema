import CoreGraphics
import Foundation

// Стикеры на кадре. Числа и порядок те же, что у сайта: apps/web/app/utils/stickers.ts.

/// Встроенный рисунок (id — имя), эмодзи (id — он сам, картинки нет) или мем (id — uuid).
struct Sticker: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var name: String
    var imageUrl: String?
    var soundUrl: String?
    var width: Double = 1
    var height: Double = 1
    var mine = false
    var by: String?
    /// Гифка из поиска: у брошенной другими этого нет
    var gif: Gif?
    struct Gif: Codable, Hashable, Sendable { var slug: String; var thumb: String; var kind: GifKind; var q: String }
    /// Лежит у службы гифок, а не на нашем сервере
    var foreign: Bool { imageUrl?.hasPrefix("http") ?? false }
    var aspect: Double { width > 0 && height > 0 ? width / height : 1 }
    /// Рисунок есть и в самом приложении
    var drawing: String? { imageUrl.flatMap { $0.wholeMatch(of: /\/stickers\/([a-z]+)\.png/) }.map { String($0.1) } }

    static var drawings: [Sticker] { [
        ("glasses", L("Крутые очки")), ("moustache", L("Усы")), ("nose", L("Клоунский нос")), ("crown", L("Корона")), ("tears", L("Рыдания")), ("lasers", L("Лазеры из глаз")),
        ("wig", L("Клоунский парик")), ("horns", L("Рога")), ("party", L("Праздничный колпак")), ("hearts", L("Глаза-сердечки")), ("steam", L("Пар из ушей")), ("boom", L("Бабах")),
    ].map { Sticker(id: $0.0, name: $0.1, imageUrl: "/stickers/\($0.0).png") } }
    static let emoji = ["💀", "🤡", "🗿", "🍅", "💩", "🍿", "😱", "🤯", "👀", "💅", "🐸", "🥶"].map { Sticker(id: $0, name: $0) }
    static let sizes = 0.08...0.7, startSize = 0.24
    static let stick: Duration = .seconds(5)
    /// Столько секунд звука оставляет сервер
    static let soundLong = 6.0
}

enum GifKind: String, Codable, Sendable { case gifs, stickers }
/// GET /api/gifs: адрес службы, наш номер для неё и строгость. nil — ключа на сервере нет, гифок тоже.
struct GifAccess: Codable, Hashable, Sendable { var api: String; var who: String; var filter: String }

/// Ответ KLIPY. Служба просит не менять ни адреса картинок, ни порядок. То же на сайте: apps/web/app/utils/gifs.ts.
struct KlipyPage: Decodable, Sendable {
    struct File: Decodable, Sendable { var url: String; var width: Double; var height: Double; var size: Int }
    struct Files: Decodable, Sendable { var hd: [String: File]?; var md: [String: File]?; var sm: [String: File]?; var xs: [String: File]? }
    struct Item: Decodable, Sendable { var slug: String; var title: String?; var file: Files? }
    struct Body: Decodable, Sendable { var data: [Item]?; var hasNext: Bool?; private enum CodingKeys: String, CodingKey { case data, hasNext = "has_next" } }
    var data: Body?

    private static let heavy = 3_000_000
    func gifs(_ kind: GifKind, q: String) -> [Sticker] {
        (data?.data ?? []).compactMap { i in
            let f = i.file
            guard let thumb = f?.xs?["webp"] ?? f?.sm?["webp"] ?? f?.xs?["gif"] ?? f?.sm?["gif"] else { return nil }
            // На кадр — крупную, но не такую, что доедет после самой шутки
            let big = [f?.md?["webp"], f?.hd?["webp"], f?.md?["gif"], f?.hd?["gif"]].compactMap { $0 }.filter { $0.size <= Self.heavy }.min { $0.size < $1.size } ?? thumb
            return Sticker(id: big.url, name: i.title ?? "", imageUrl: big.url, width: big.width, height: big.height, gif: .init(slug: i.slug, thumb: thumb.url, kind: kind, q: q))
        }
    }
    static func url(_ a: GifAccess, _ kind: GifKind, q: String, page: Int, country: String) -> URL? {
        var u = URLComponents(string: "\(a.api)/\(kind.rawValue)/\(q.isEmpty ? "trending" : "search")")
        u?.queryItems = [("page", String(page)), ("per_page", "24"), ("customer_id", a.who), ("content_filter", a.filter), ("locale", country), ("format_filter", "webp,gif")].map { URLQueryItem(name: $0.0, value: $0.1) }
            + (q.isEmpty ? [] : [URLQueryItem(name: "q", value: q)])
        return u?.url
    }
}

/// Бросок: x и y — середина, size — ширина, всё в долях самой картинки. Поэтому у всех прилетает в одно лицо.
struct StickerThrow: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var by: String
    var name: String
    var sticker: Sticker
    var x: Double
    var y: Double
    var size: Double
    /// Наклон у каждого броска свой, но у всех одинаковый. Примерку не наклоняем: очки должны сидеть ровно
    var tilt: Double { sticker.drawing != nil ? 0 : Double((Int(id.suffix(2), radix: 16) ?? 10) % 21 - 10) }
}

/// Не чаще шести бросков за шесть с половиной секунд: больше сервер всё равно не передаст.
struct Throttle {
    private var times: [Double] = []
    mutating func allows(_ now: Double) -> Bool {
        times.removeAll { now - $0 >= 6500 }
        guard times.count < 6 else { return false }
        times.append(now)
        return true
    }
}

enum Picture {
    /// Где на экране лежит картинка: без чёрных полос, а при обрезке — вместе с тем, что ушло за край
    static func box(in size: CGSize, aspect: Double, filled: Bool) -> CGRect {
        let a = aspect.isFinite && aspect > 0 ? aspect : 16 / 9
        let wide = size.width / max(size.height, 1) > a
        let w = wide == filled ? size.width : size.height * a
        let h = w / a
        return CGRect(x: (size.width - w) / 2, y: (size.height - h) / 2, width: w, height: h)
    }
    /// Точка экрана → доли картинки. Мимо картинки — nil
    static func point(_ p: CGPoint, in box: CGRect) -> CGPoint? {
        guard box.width > 0, box.height > 0 else { return nil }
        let q = CGPoint(x: (p.x - box.minX) / box.width, y: (p.y - box.minY) / box.height)
        return (0...1).contains(q.x) && (0...1).contains(q.y) ? q : nil
    }
}
