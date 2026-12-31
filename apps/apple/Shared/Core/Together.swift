import Foundation

// «Смотреть вместе»: часы, место и догоняющая скорость. Перенос apps/web/app/utils/together.ts:
// числа и порядок решений те же, иначе приложение и сайт в одной комнате вели бы себя по-разному.

/// Время сервера в миллисекундах. `Date` из общего разбора здесь не годится: он отбрасывает доли секунды.
struct ServerTime: Codable, Hashable, Sendable {
    var ms: Double
    init(ms: Double) { self.ms = ms }
    init?(_ s: String) {
        guard let whole = APIClient.parseDate(s) else { return nil }
        let part = s.firstMatch(of: /\.\d+/).flatMap { Double("0\($0.output)") } ?? 0
        ms = whole.timeIntervalSince1970 * 1000 + (part * 1000).rounded()
    }
    init(from decoder: any Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let n = try? c.decode(Double.self) { ms = n; return }
        guard let t = ServerTime(try c.decode(String.self)) else { throw DecodingError.dataCorruptedError(in: c, debugDescription: "bad time") }
        self = t
    }
    func encode(to encoder: any Encoder) throws { var c = encoder.singleValueContainer(); try c.encode(ms) }
}

enum RoomState: String, LenientEnum { case playing, paused; static let fallback = RoomState.paused }

struct RoomPerson: Codable, Hashable, Sendable, Identifiable { var id: String; var name: String; var avatarUrl: String?; var ready: Bool }

struct Room: Codable, Hashable, Sendable, Identifiable {
    struct Host: Codable, Hashable, Sendable { var id: String; var name: String }
    var id: String
    var title: TitleCard
    var episode: Episode?
    var host: Host
    var people: [RoomPerson]
    var state: RoomState
    var positionMs: Double
    /// Время сервера, на которое верна позиция
    var at: ServerTime
    /// Озвучка, выбранная для всех
    var audio: Sound?
    /// Скорость на всех и кто её выбрал
    var rate: Double?
    var rateBy: String?
    var speed: Double { rate ?? 1 }
    struct Sound: Codable, Hashable, Sendable {
        var id: String
        var lang: String?
        var studio: String?
        var dubType: DubType
        var by: String
        /// Та же озвучка в другой версии или серии; ничего похожего — пусто
        func same(in tracks: [AudioTrack]) -> AudioTrack? {
            tracks.first { $0.id == id }
                ?? tracks.first { $0.lang == lang && studio?.isEmpty == false && $0.studio == studio }
                ?? tracks.first { $0.lang == lang && $0.dubType == dubType }
                ?? tracks.first { $0.lang == lang }
        }
    }

    /// Где сейчас должно быть видео
    func position(at serverNow: Double, durationMs: Double = .infinity) -> Double {
        let gone = state == .playing ? max(0, serverNow - at.ms) * speed : 0
        return min(max(positionMs + gone, 0), durationMs)
    }
    /// Кого ждём: имена тех, у кого ещё не загрузилось
    func waits(besides me: String?) -> [String] {
        state == .paused ? people.filter { !$0.ready && $0.id != me }.map(\.name) : []
    }
    /// Кто пришёл с прошлого состояния комнаты
    func joined(since was: Room) -> [String] {
        people.filter { p in !was.people.contains { $0.id == p.id } }.map(\.name)
    }
}

/// Разница часов с сервером. Верим самому быстрому ответу: у него меньше всего неизвестного в пути.
struct ServerClock {
    private var samples: [(rtt: Double, diff: Double)] = []
    var known: Bool { !samples.isEmpty }
    mutating func pong(sent: Double, now: Double, got: Double) {
        guard now.isFinite, got >= sent else { return }
        samples = Array((samples + [(got - sent, now - (sent + got) / 2)]).suffix(8))
    }
    /// Который час на сервере
    func now(_ local: Double) -> Double { local + (samples.min { $0.rtt < $1.rtt }?.diff ?? 0) }
}

/// Держит видео рядом с комнатой. Расхождение — своё место минус место комнаты: больше нуля — убежали вперёд.
/// Считает в обычном времени: при скорости 2× расхождение вдвое меньше, а скорость и перемотка умножаются на неё.
struct Keeper {
    /// Больше — перематываем: скоростью догоняли бы дольше десяти секунд
    static let farMs = 250.0
    /// С этого расхождения начинаем догонять и на этом останавливаемся
    private static let startMs = 60.0, stopMs = 20.0
    private static let maxRate = 0.03
    /// После перемотки кадру нужно время: сразу мерить и перематывать снова нельзя
    private static let settleMs = 500.0, againMs = 3000.0

    /// Перемотка сама занимает время: сколько прибавлять, чтобы попасть в точку
    private var lead = 0.0
    private var seekAt = -Double.infinity
    private var learn = false
    private var chasing = false
    /// Узнали задержку перемотки — один раз поправляемся сразу, не дожидаясь `againMs`
    private var again = false

    struct Step: Equatable { var rate = 1.0; /** на сколько перемотать от места комнаты */ var seek: Double? }

    mutating func next(_ drift: Double, _ now: Double) -> Step {
        let since = now - seekAt
        if since < Self.settleMs { return Step() }
        if learn {
            learn = false
            if abs(drift) < 1500 { lead = min(max(lead - drift, 0), 600) }
        }
        let far = abs(drift), fresh = since > Self.againMs
        if far > Self.farMs, fresh || again {
            again = fresh
            seekAt = now
            learn = true
            chasing = false
            return Step(seek: lead)
        }
        chasing = far > (chasing ? Self.stopMs : Self.startMs)
        // Вблизи скорость возвращается к обычной плавно, чтобы не проскочить
        return Step(rate: chasing ? 1 - min(max(drift / 3000, -Self.maxRate), Self.maxRate) : 1)
    }
    /// Только что перемотали сами: человек или комната
    mutating func moved(_ now: Double) { seekAt = now; learn = false; chasing = false; again = true }
}

enum Reconnect {
    /// Пауза перед новой попыткой связи: 0,5 с, 1, 2… до 8; разброс — чтобы после сбоя не вернулись все разом
    static func delayMs(_ n: Int, random: Double = .random(in: 0..<1)) -> Double { min(8000, 500 * pow(2, Double(n))) * (0.75 + random / 2) }
}

/// Перемотали мимо нас: пульт Apple TV, окошко «картинки в картинке». Своих перемоток здесь быть не должно.
struct JumpWatch {
    private var last: (ms: Double, at: Double)?
    mutating func reset() { last = nil }
    mutating func jumped(_ ms: Double, _ now: Double, playing: Bool, rate: Double = 1) -> Bool {
        defer { last = (ms, now) }
        // Долго не смотрели: приложение спало, судить не по чему
        guard let last, now - last.at < 1000 else { return false }
        return abs(ms - last.ms - (playing ? (now - last.at) * rate : 0)) > 1500
    }
}

// MARK: Сообщения

enum RoomSay: Encodable, Equatable, Sendable {
    case play(Double), pause(Double), seek(Double), ready(Bool), episode(String), audio(String), rate(Double), chat(String), react(String), ping(Double)
    case sticker(String, Spot), gif(Sticker, Spot)

    /// Середина, ширина и поворот. Поворота нет — человек не поворачивал
    struct Spot: Hashable, Sendable { var x: Double; var y: Double; var size: Double; var angle: Double? }
    private enum Key: CodingKey { case type, positionMs, ready, episodeId, audioTrackId, rate, text, emoji, t, sticker, gif, x, y, size, angle }
    private struct Shown: Encodable { var url: String; var name: String; var width: Double; var height: Double; var clip: String?; var voice: String? }
    func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: Key.self)
        // Сервер ждёт целые миллисекунды
        func put(_ s: Spot) throws { try c.encode(s.x, forKey: .x); try c.encode(s.y, forKey: .y); try c.encode(s.size, forKey: .size); try c.encodeIfPresent(s.angle, forKey: .angle) }
        func at(_ type: String, _ ms: Double) throws { try c.encode(type, forKey: .type); try c.encode(Int(ms.rounded()), forKey: .positionMs) }
        switch self {
        case .play(let ms): try at("play", ms)
        case .pause(let ms): try at("pause", ms)
        case .seek(let ms): try at("seek", ms)
        case .ready(let on): try c.encode("ready", forKey: .type); try c.encode(on, forKey: .ready)
        case .episode(let id): try c.encode("episode", forKey: .type); try c.encode(id, forKey: .episodeId)
        case .audio(let id): try c.encode("audio", forKey: .type); try c.encode(id, forKey: .audioTrackId)
        case .rate(let r): try c.encode("rate", forKey: .type); try c.encode(r, forKey: .rate)
        case .chat(let s): try c.encode("chat", forKey: .type); try c.encode(s, forKey: .text)
        case .react(let e): try c.encode("react", forKey: .type); try c.encode(e, forKey: .emoji)
        case .sticker(let id, let spot):
            try c.encode("sticker", forKey: .type); try c.encode(id, forKey: .sticker)
            try put(spot)
        case .gif(let s, let spot):
            try c.encode("gif", forKey: .type); try c.encode(Shown(url: s.imageUrl ?? "", name: s.name, width: s.width, height: s.height, clip: s.clipUrl, voice: s.voice), forKey: .gif)
            try put(spot)
        case .ping(let t): try c.encode("ping", forKey: .type); try c.encode(Int(t.rounded()), forKey: .t)
        }
    }
    var text: String { (try? JSONEncoder().encode(self)).map { String(decoding: $0, as: UTF8.self) } ?? "" }
}

enum RoomHear: Decodable, Equatable, Sendable {
    case room(Room), pong(t: Double, now: ServerTime)
    /// Новые сообщения, а сразу после подключения — все прежние
    case chat([RoomLine]), react(by: String, emoji: String), sticker(StickerThrow)
    /// Писали слишком часто: текст не отправлен
    case hush(String)
    /// Сервер новее приложения
    case unknown

    private enum Key: CodingKey { case type, room, t, now, messages, by, emoji, text }
    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        self = switch try c.decode(String.self, forKey: .type) {
        case "room": .room(try c.decode(Room.self, forKey: .room))
        case "pong": .pong(t: try c.decode(Double.self, forKey: .t), now: try c.decode(ServerTime.self, forKey: .now))
        case "chat": .chat(try c.decode([RoomLine].self, forKey: .messages))
        case "react": .react(by: try c.decode(String.self, forKey: .by), emoji: try c.decode(String.self, forKey: .emoji))
        case "sticker": .sticker(try StickerThrow(from: decoder))
        case "hush": .hush(try c.decode(String.self, forKey: .text))
        default: .unknown
        }
    }
}

// MARK: Приглашение

/// Ссылка та же, что даёт сайт: у кого нет приложения, посмотрит в браузере.
enum Invite {
    static let scheme = "dalycinema"

    static func link(_ room: Room, base: URL) -> URL {
        base.appending(path: "watch/\(room.title.id)").appending(queryItems: [URLQueryItem(name: "room", value: room.id)])
    }
    enum Found: Equatable { case room(String), otherServer }
    /// nil — это не приглашение. `dalycinema://watch/…?room=…` адреса сервера не несёт: комната — на своём.
    static func parse(_ text: String, base: URL?) -> Found? {
        guard let c = URLComponents(string: text.trimmingCharacters(in: .whitespacesAndNewlines)), let scheme = c.scheme?.lowercased(),
              let id = c.queryItems?.first(where: { $0.name == "room" })?.value, UUID(uuidString: id) != nil else { return nil }
        if scheme == Self.scheme { return .room(id) }
        guard ["http", "https"].contains(scheme), c.path.hasPrefix("/watch/") else { return nil }
        return c.host?.lowercased() == base?.host()?.lowercased() && c.port == base?.port ? .room(id) : .otherServer
    }
}
