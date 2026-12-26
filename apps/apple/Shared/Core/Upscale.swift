import Foundation

/// Улучшение картинки: разбор сетей и правила выбора. Поведение — docs/upscale.md, формат файла — tools/upscale/pack.py.
enum UpscaleNet: String, CaseIterable, Comparable, Sendable {
    case light, fine, max
    /// Имена сетей не переводятся
    var model: String { switch self { case .light: "Anime4K"; case .fine: "ArtCNN 16"; case .max: "ArtCNN 32" } }
    var name: String { switch self { case .light: L("Лёгкое"); case .fine: L("Чёткое"); case .max: L("Максимальное") } }
    /// Сеть легче; nil — легче уже некуда
    var lighter: UpscaleNet? { switch self { case .light: nil; case .fine: .light; case .max: .fine } }
    /// Пары, которая убирает шум, у лёгкой сети нет
    func file(clean: Bool) -> String { clean && self != .light ? "\(rawValue)-clean" : rawValue }
    static func < (a: Self, b: Self) -> Bool { allCases.firstIndex(of: a)! < allCases.firstIndex(of: b)! }
}

enum UpscaleMode: String, LenientEnum, CaseIterable {
    case off, auto, light, fine, max
    static let fallback = UpscaleMode.off
    var net: UpscaleNet? { UpscaleNet(rawValue: rawValue) }
    var name: String { switch self { case .off: L("Выключено"); case .auto: L("Авто"); default: net!.name } }
    /// Есть ли у выбора сеть, которая убирает шум
    var cleans: Bool { self != .off && self != .light }
}

enum Upscale {
    /// Почему работать нечему
    enum Block: Equatable, Sendable {
        case small, hdr, slow
        var why: String {
            switch self {
            case .small: L("Для этого экрана видео и\u{00A0}так чёткое")
            case .hdr: L("В\u{00A0}HDR не\u{00A0}работает")
            case .slow: L("Устройство не\u{00A0}успевает — улучшение выключено")
            }
        }
    }

    /// Во сколько раз экран больше кадра. Ближе разницы не видно, а видеокарта занята: замеры — docs/upscale.md
    static let worth = 1.3
    /// Рисованное: жанр приходит на языке человека
    static func suits(anime: Bool, genres: [String]) -> Bool {
        anime || genres.contains { $0.lowercased().firstMatch(of: /мульт|анимац|аниме|анімац|animation|anime/) != nil }
    }
    /// Сеть по замеру средней: `max` считает вчетверо дольше. Занимаем не больше половины кадра. `ceiling` — что выбрал человек или предел «Авто»
    static func fit(fineMs: Double, frameMs: Double, ceiling: UpscaleNet) -> UpscaleNet {
        let fits: UpscaleNet = fineMs * 4 <= frameMs / 2 ? .max : fineMs <= frameMs / 2 ? .fine : .light
        return min(fits, ceiling)
    }

    /// Чего это устройство не тянет: размер кадра → самая сильная сеть. В аккаунт не пишется
    struct Limits: Equatable {
        /// Не тянет и самую лёгкую: до конца просмотра выключаем, в следующий раз пробуем её молча
        static let none = "none"
        private(set) var saved: [String: String]
        init(_ saved: [String: String] = [:]) { self.saved = saved }
        private static func key(_ w: Int, _ h: Int) -> String { "\(w)×\(h)" }
        func net(_ w: Int, _ h: Int) -> UpscaleNet { saved[Self.key(w, h)].map { UpscaleNet(rawValue: $0) ?? .light } ?? .max }
        /// Запоминает и говорит, новость ли это: об одном и том же рассказываем один раз
        mutating func lower(_ w: Int, _ h: Int, to net: UpscaleNet?) -> Bool {
            let new = net?.rawValue ?? Self.none, old = saved.updateValue(new, forKey: Self.key(w, h))
            return old != new
        }
    }

    /// Успевает ли устройство: три секунды подряд заметная доля кадров опаздывает — пора на сеть легче. Опоздал и кадр, который занял
    /// больше трёх четвертей своего времени: видеокарта нужна ещё и самому экрану
    struct Pace {
        static let patience = 3.0
        private var late = 0.0
        private var since: Double?
        private var last: Double?
        /// `ms` — работа видеокарты над кадром, `frameMs` — сколько он на экране, `at` — секунды. true — не успевает
        mutating func tooSlow(ms: Double, frameMs: Double, missed: Bool, at: Double) -> Bool {
            // После паузы и перемотки счёт заново
            if let last, at - last > 1 || at < last { self = Pace() }
            last = at
            late += ((ms > frameMs * 0.75 || missed ? 1 : 0) - late) * 0.1
            guard late > 0.3 else { since = nil; return false }
            guard let since else { since = at; return false }
            return at - since >= Self.patience
        }
    }
}

/// Файл .nn: описание слоёв и веса float16.
struct UpscaleFile: Sendable {
    enum Input: String, Decodable, Sendable { case luma, rgb }
    enum Act: String, Decodable, Sendable { case none, relu, crelu }
    struct Layer: Decodable, Sendable, Equatable {
        /// Номера слоёв, -1 — кадр
        var `in`: [Int]
        var act: Act
        var k: Int
        var out: Int
        /// Слой, который прибавить
        var add: Int?
        /// С какого числа веса
        var at: Int
    }
    enum Broken: Error { case format, layer(Int) }
    private struct About: Decodable { var input: Input; var layers: [Layer] }

    let input: Input
    let layers: [Layer]
    let weights: [UInt16]

    init(_ data: Data) throws {
        let d = [UInt8](data)
        guard d.count >= 8, d.starts(with: "DCNN".utf8) else { throw Broken.format }
        let n = (0..<4).reduce(0) { $0 | Int(d[4 + $1]) << (8 * $1) }
        guard n % 4 == 0, d.count >= 8 + n, (d.count - n) % 2 == 0 else { throw Broken.format }
        let about = try JSONDecoder().decode(About.self, from: Data(d[8..<8 + n]))
        input = about.input
        layers = about.layers
        weights = stride(from: 8 + n, to: d.count, by: 2).map { UInt16(d[$0]) | UInt16(d[$0 + 1]) << 8 }
        guard layers.last?.out == 4 else { throw Broken.format }
        for (i, l) in layers.enumerated() {
            guard !l.in.isEmpty, l.in.allSatisfy({ -1..<i ~= $0 }), [1, 3].contains(l.k), 4...256 ~= l.out, l.out % 4 == 0,
                  l.add.map({ 0..<i ~= $0 && layers[$0].out == l.out }) ?? true,
                  l.at >= 0, l.at + matrices(l) * 16 + l.out <= weights.count else { throw Broken.layer(i) }
        }
    }

    /// Четвёрок каналов на входе слоя
    func quads(_ l: Layer) -> Int { l.in.reduce(0) { $0 + ($1 < 0 ? 1 : layers[$1].out / 4) } * (l.act == .crelu ? 2 : 1) }
    func matrices(_ l: Layer) -> Int { l.out / 4 * quads(l) * l.k * l.k }

    /// Слой → место в памяти. Место свободно, когда слой прочитали в последний раз.
    var places: [Int] {
        var held: [(until: Int, out: Int)] = []
        return layers.indices.map { i in
            let last = layers.indices.last { layers[$0].in.contains(i) || layers[$0].add == i } ?? layers.count
            let at = held.firstIndex { $0.until < i && $0.out == layers[i].out } ?? held.count
            if at == held.count { held.append((0, layers[i].out)) }
            held[at].until = last
            return at
        }
    }

    /// Все, кто читает слой, берут только положительное: можно обрезать сразу при записи
    func cut(_ i: Int) -> Bool {
        let readers = layers.filter { $0.in.contains(i) }
        return !readers.isEmpty && readers.allSatisfy { $0.act == .relu } && !layers.contains { $0.add == i }
    }
    /// Сеть — цепочка ровных слоёв 3×3: её можно считать матрицами 8×8
    var chain: Bool {
        layers.count > 2 && layers.indices.allSatisfy { i in
            let l = layers[i], last = i == layers.count - 1
            return l.k == 3 && l.in == [i - 1] && (last || l.out % 8 == 0) && !(last && l.add != nil) && (l.act == .none || l.act == .relu && cut(i - 1))
        }
    }
}
