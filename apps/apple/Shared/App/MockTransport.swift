#if DEBUG
import CoreText
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Сервер внутри приложения: `-mock`. Отвечает теми же JSON, что и настоящий, поэтому проверяет и разбор.
/// Тайтлы вымышлены (design/fixtures), кадры — Lorem Picsum. Видео берётся с http://127.0.0.1:4699,
/// его готовит scripts/mock-video.sh. `-at <мс>` — откуда начать, `-mockUrl /v.m3u8` — ролик без звука, с .mp4 на конце — файл как есть
/// (когда звуковая система Mac занята или спит, симулятор иначе не двигает время).
/// `-mock finder` — раздачи только смотрят; `-mock downloader` — раздачи и просмотр из них; `-mock nosources` — то же без источников.
/// `-mock room` — Тимур уже смотрит вместе и зовёт; в остальных он приходит следом.
/// `-mock old` — сервер до своих полок; `-mock nokey` — витрины нет: не задан ключ TMDB; `-mock slow` — витрина отстаёт от своего; `-mock long` — длинные названия и описания;
/// `-away 24` — сериал не смотрели столько дней;
/// `-spoil YES` — «Без спойлеров» включено; `-trailer /t.mp4` — у каждого тайтла есть трейлер.
/// `-mock push` — сервер умеет уведомления Apple, `-mock pushed` — они уже включены;
/// `-mock demo` — сервер без загрузок, заявок, внешних каталогов и аниме, на экране входа — демо и вход по имени (пароль key); `-gate YES` — начать с экрана подключения, `-guest YES` — с экрана входа,
/// `-upscale auto|light|fine|max`, `-upscaleClean YES` — улучшение картинки; `-upscaleLog YES` — его кадры в системный журнал;
/// `-staff YES` — вошёл администратор, и в базе остались прежние слежения и заявки;
/// `-mock agent` — администратор с домашним агентом (Mac, состояние — `-agentState`).
actor MockTransport: Transport {
    /// Одна картинка с разными звуками и видео
    nonisolated(unsafe) static let samples: [[String: Any]] = [("m1", "Бум", "💥", "orange", "boom"), ("m2", "Плак", "😭", "blue", "tears"), ("m3", "Ква", "🐸", "green", "crown"), ("m4", "Барабаны", "🥁", "red", "crown")].map {
        ["id": $0.0, "name": $0.1, "imageUrl": "/stickers/\($0.4).png", "soundUrl": "/api/stickers/\($0.0)/sound/1", "soundIcon": $0.2, "soundColor": $0.3, "width": 1, "height": 1, "mine": true, "by": "Лев"]
    }
    private var memes = MockTransport.samples
    static var stickers: [Sticker] { (try? JSONSerialization.data(withJSONObject: samples)).flatMap { try? APIClient.decoder.decode([Sticker].self, from: $0) } ?? [] }
    static let base = URL(string: UserDefaults.standard.string(forKey: "mockBase") ?? "http://127.0.0.1:4699")!
    private let scenario: String
    private var inList: Set<String> = ["ash-desert", "bridge-aoi", "savanna"]
    private var liked: [String: Int] = ["saito": 1]
    private var score: [String: Int] = [:]
    private var watched: Set<String> = ["red-lipstick"]
    private var hidden: Set<String> = []
    private var position: [String: Int] = [:]
    private var prefs: [String: Any] = [:]
    private var polls = 0
    /// Раздачи: тайтл — сколько раз спросили страницу после выбора
    private var streams: [String: Int] = [:]
    private var refused = false
    private var gate = MockGate()
    private var shelves = MockShelves()
    /// Заведённые из витрины
    private var adopted: Set<String> = []
    private var settings: [String: Any] = [
        "audioLangs": ["ru", "orig"], "audioStudios": ["anilibria"], "subtitleLang": "ru", "subtitleMode": "forced",
        "skip": ["recap": "ask", "opening": "ask", "ending": "ask", "credits": "ask"], "autoplayNext": true, "quality": "original",
        "noSpoilers": UserDefaults.standard.bool(forKey: "spoil"),
        "upscale": ["mode": UserDefaults.standard.string(forKey: "upscale") ?? "off", "clean": UserDefaults.standard.bool(forKey: "upscaleClean")] as [String: Any],
    ]

    private static let phone: [String: any Sendable] = ["id": "1", "name": "iPhone", "platform": "ios", "current": true, "lastSeenAt": "2026-12-22T08:00:00Z"]
    private var pushed: [[String: Any]]
    private var social: MockSocial
    private var plugins = MockPlugins()
    private var lists = MockLists()
    private var recap = MockRecap()
    private var room: MockRoom?
    private var line: AsyncStream<String>.Continuation?

    private static let staff = UserDefaults.standard.bool(forKey: "staff")
    init(scenario: String) {
        self.scenario = scenario
        if scenario != "old" { settings["privateSession"] = false }
        pushed = scenario == "pushed" ? [Self.phone, ["id": "3", "name": "Chrome, Mac", "platform": "web", "current": false, "lastSeenAt": "2026-12-21T21:10:00Z"]] : []
        social = MockSocial(downloader: scenario == "downloader" || scenario == "nosources" || Self.staff)
        if scenario == "room" { room = MockRoom(id: Self.roomId, titleId: "saito", episode: "saito-2-3", mine: false) }
    }

    // MARK: Смотреть вместе

    static let roomId = "019b0000-0000-7000-8000-000000000001"
    nonisolated func socket(_ request: URLRequest) -> any Socket { request.url?.path() == "/api/me/changes" ? Quiet() : MockSocket(self) }
    /// О переменах с других устройств встроенный сервер не говорит
    private struct Quiet: Socket {
        var status: Int? { 404 }
        func send(_: String) async throws {}
        func receive() async throws -> String { throw URLError(.badServerResponse) }
        func close() {}
    }
    private func roomJSON() -> [String: Any]? {
        guard let room else { return nil }
        let e = room.episode.map { $0.split(separator: "-") }
        return room.json(card: card(room.titleId), episode: e.map { episode(room.titleId, Int($0[$0.count - 2]) ?? 1, Int($0[$0.count - 1]) ?? 1) })
    }
    private func tellRoom() {
        guard let r = roomJSON(), let d = try? JSONSerialization.data(withJSONObject: ["type": "room", "room": r]) else { return }
        line?.yield(String(decoding: d, as: UTF8.self))
    }
    func enter(_ line: AsyncStream<String>.Continuation) async {
        guard room != nil else { return line.finish() }
        self.line = line
        room?.enter("u", "Мира")
        tellRoom()
        if scenario == "room", talks.isEmpty { talk("t", "Тимур", "Чай готов, жду"); talk("t", "Тимур", "Включай, как сядешь") } else { shout(["type": "chat", "messages": talks]) }
        guard room?.mine == true else {
            try? await Task.sleep(for: .seconds(9))
            talk("t", "Тимур", "Сейчас будет та самая сцена"); shout(["type": "react", "by": "t", "emoji": "🔥"])
            return
        }
        try? await Task.sleep(for: .seconds(6))
        room?.enter("t", "Тимур"); tellRoom()
        try? await Task.sleep(for: .seconds(4))
        room?.ready("t", true); tellRoom()
    }
    func exit() { line = nil; room?.leave("u") }
    func hear(_ text: String) {
        guard let m = try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any] else { return }
        if m["type"] as? String == "ping" { line?.yield(#"{"type":"pong","t":\#(m["t"] as? Int ?? 0),"now":"\#(MockRoom.time())"}"#); return }
        room?.hear(m)
        if let text = m["text"] as? String, m["type"] as? String == "chat" {
            talk("u", "Мира", text)
            Task { try? await Task.sleep(for: .seconds(1.5)); talk("t", "Тимур", "Ага, тоже это вижу"); shout(["type": "react", "by": "t", "emoji": "😂"]) }
            return
        }
        if m["type"] as? String == "sticker", let id = m["sticker"] as? String, let s = (Sticker.drawings + Sticker.emoji + MockTransport.stickers).first(where: { $0.id == id }) {
            throwSticker("u", "Мира", s, m["x"] as? Double ?? 0.5, m["y"] as? Double ?? 0.5, m["size"] as? Double ?? 0.2, m["angle"] as? Double)
            Task { try? await Task.sleep(for: .seconds(1)); throwSticker("t", "Тимур", Sticker.emoji[0], 0.75, 0.4, 0.14) }
            return
        }
        if m["type"] as? String == "gif", let g = m["gif"] as? [String: Any], let url = g["url"] as? String {
            throwSticker("u", "Мира", Sticker(id: url, name: g["name"] as? String ?? "", imageUrl: url, clipUrl: g["clip"] as? String, width: g["width"] as? Double ?? 1, height: g["height"] as? Double ?? 1), m["x"] as? Double ?? 0.5, m["y"] as? Double ?? 0.5, m["size"] as? Double ?? 0.2, m["angle"] as? Double)
            return
        }
        if m["type"] as? String == "react" { return shout(["type": "react", "by": "u", "emoji": m["emoji"] ?? ""]) }
        tellRoom()
    }
    private var thrown = 0
    private func throwSticker(_ by: String, _ name: String, _ s: Sticker, _ x: Double, _ y: Double, _ size: Double, _ angle: Double? = nil) {
        thrown += 1
        var o: [String: Any] = ["id": s.id, "name": s.name, "width": s.width, "height": s.height, "mine": false]
        o["imageUrl"] = s.imageUrl
        (o["clipUrl"], o["soundIcon"], o["soundColor"]) = (s.clipUrl, s.soundIcon, s.soundColor)
        var m: [String: Any] = ["type": "sticker", "id": String(format: "%06x", thrown * 37), "by": by, "name": name, "sticker": o, "x": x, "y": y, "size": size]
        m["angle"] = angle
        shout(m)
    }
    private var talks: [[String: Any]] = []
    private func shout(_ m: [String: Any]) { if let d = try? JSONSerialization.data(withJSONObject: m) { line?.yield(String(decoding: d, as: UTF8.self)) } }
    private func talk(_ by: String, _ name: String, _ text: String) {
        let m = ["id": String(format: "%06d", talks.count), "by": by, "name": name, "text": text, "at": MockRoom.time()]
        talks.append(m)
        shout(["type": "chat", "messages": [m]])
    }

    static func fromArguments() -> MockTransport? {
        let a = ProcessInfo.processInfo.arguments
        // Снимкам Mac аргументы не передать, у них — настройка `mock`
        guard let i = a.firstIndex(of: "-mock") else { return UserDefaults.standard.string(forKey: "mock").map(MockTransport.init) }
        return MockTransport(scenario: a.indices.contains(i + 1) && !a[i + 1].hasPrefix("-") ? a[i + 1] : "full")
    }

    struct T { var id, kind, title, original: String; var year: Int; var genres: [String]; var rating: Double; var age: String; var img, seasons, episodes, minutes: Int; var overview: String; var anime = false }
    static let titles: [T] = [
        T(id: "northern-light", kind: "series", title: "Северный свет", original: "Northern Light", year: 2025, genres: ["Драма", "Фантастика"], rating: 8.1, age: "16+", img: 1022, seasons: 2, episodes: 16, minutes: 52, overview: "Метеоролог на полярной станции замечает, что северное сияние каждую ночь повторяет один и тот же рисунок."),
        T(id: "saito", kind: "series", title: "Станция Сайто", original: "Saitō-eki no Yoru", year: 2023, genres: ["Мистика", "Драма", "Повседневность"], rating: 8.6, age: "16+", img: 242, seasons: 2, episodes: 24, minutes: 24, overview: "Последний поезд с пригородной станции Сайто каждую ночь увозит одного пассажира, которого утром никто не помнит. Школьница Мио помнит всех.", anime: true),
        T(id: "night-city", kind: "series", title: "Ночной город", original: "Night City", year: 2021, genres: ["Криминал", "Триллер"], rating: 7.8, age: "18+", img: 274, seasons: 3, episodes: 30, minutes: 48, overview: "Ночной таксист становится единственным свидетелем, которому верят обе стороны войны за город."),
        T(id: "hotel-midnight", kind: "series", title: "Отель «Полночь»", original: "Hotel Midnight", year: 2024, genres: ["Драма", "Детектив"], rating: 7.5, age: "16+", img: 1078, seasons: 1, episodes: 8, minutes: 55, overview: "В отеле каждую ночь гаснет свет в одном и том же номере."),
        T(id: "savanna", kind: "series", title: "Дикая планета: Саванна", original: "Wild Planet: Savanna", year: 2023, genres: ["Документальный", "Природа"], rating: 8.9, age: "0+", img: 1074, seasons: 1, episodes: 6, minutes: 50, overview: "Год из жизни прайда на краю пересыхающей реки."),
        T(id: "red-lipstick", kind: "movie", title: "Красная помада", original: "Red Lipstick", year: 2023, genres: ["Нуар", "Триллер"], rating: 7.9, age: "18+", img: 1027, seasons: 0, episodes: 0, minutes: 118, overview: "Певица из ночного клуба узнаёт себя на фотографии с места преступления, сделанной до её рождения."),
        T(id: "deep-signal", kind: "movie", title: "Сигнал из глубины", original: "Deep Signal", year: 2024, genres: ["Фантастика", "Триллер"], rating: 7.4, age: "16+", img: 1019, seasons: 0, episodes: 0, minutes: 124, overview: "Экипаж исследовательского судна ловит сигнал со дна."),
        T(id: "last-car", kind: "movie", title: "Последний вагон", original: "Last Car", year: 2025, genres: ["Триллер", "Боевик"], rating: 8.0, age: "18+", img: 1033, seasons: 0, episodes: 0, minutes: 109, overview: "Ночной поезд метро не останавливается на станциях."),
        T(id: "ash-desert", kind: "movie", title: "Пустыня Аш", original: "Ash Desert", year: 2024, genres: ["Фантастика", "Приключения"], rating: 8.3, age: "12+", img: 184, seasons: 0, episodes: 0, minutes: 156, overview: "Караван переселенцев идёт через пустыню, которая каждую ночь меняет карту."),
        T(id: "bench-bay", kind: "movie", title: "Скамейка у залива", original: "The Bench by the Bay", year: 2022, genres: ["Мелодрама"], rating: 7.1, age: "12+", img: 129, seasons: 0, episodes: 0, minutes: 101, overview: "Двое незнакомцев каждый вечер садятся на одну скамейку и молчат."),
        T(id: "fog-river", kind: "movie", title: "Туман над Риверс", original: "Fog over Rivers", year: 2021, genres: ["Мистика", "Детектив"], rating: 6.9, age: "16+", img: 1064, seasons: 0, episodes: 0, minutes: 112, overview: "В городке, где туман не рассеивается уже месяц, пропадает почтальон."),
        T(id: "height", kind: "movie", title: "Высота", original: "Height", year: 2026, genres: ["Фантастика", "Драма"], rating: 7.6, age: "12+", img: 1031, seasons: 0, episodes: 0, minutes: 131, overview: "Архитектор самой высокой башни мира понимает, что её верхние этажи никто не строил."),
        T(id: "bridge-aoi", kind: "series", title: "Мост над Аои", original: "Aoi no Hashi", year: 2024, genres: ["Романтика", "Драма"], rating: 8.2, age: "12+", img: 249, seasons: 1, episodes: 13, minutes: 24, overview: "Двое студентов переписываются через записки на перилах моста.", anime: true),
        T(id: "ring-of-light", kind: "series", title: "Кольцо света", original: "Hikari no Wa", year: 2025, genres: ["Фантастика", "Меха", "Экшен"], rating: 7.9, age: "16+", img: 1079, seasons: 1, episodes: 12, minutes: 24, overview: "Пилоты орбитального кольца защищают последний город Земли.", anime: true),
        T(id: "sakura-fog", kind: "series", title: "Сакура в тумане", original: "Kiri no Sakura", year: 2022, genres: ["Повседневность", "Комедия"], rating: 7.7, age: "6+", img: 257, seasons: 2, episodes: 24, minutes: 24, overview: "Кафе у канала, три подруги и весна, которая решила не заканчиваться.", anime: true),
        T(id: "kodama-forest", kind: "movie", title: "Лес Кодама", original: "Kodama no Mori", year: 2020, genres: ["Фэнтези", "Приключения"], rating: 8.4, age: "12+", img: 1021, seasons: 0, episodes: 0, minutes: 108, overview: "Девочка уходит в туманный лес за потерянным эхом.", anime: true),
    ]
    static let outside: [T] = [
        T(id: "archipelago", kind: "series", title: "Тихий архипелаг", original: "Quiet Archipelago", year: 2024, genres: ["Драма", "Детектив"], rating: 7.9, age: "16+", img: 1015, seasons: 2, episodes: 16, minutes: 47, overview: "Картограф приезжает на острова, которых нет ни на одной карте, и находит там собственный почерк."),
        T(id: "lighthouse", kind: "movie", title: "Тихий маяк", original: "Stillwater Light", year: 2021, genres: ["Мистика"], rating: 7.2, age: "12+", img: 1011, seasons: 0, episodes: 0, minutes: 97, overview: "Смотритель маяка отвечает на сигналы корабля, который затонул сто лет назад."),
        T(id: "lamplighter", kind: "series", title: "Фонарщик с Верхней улицы", original: "The Lamplighter", year: 2026, genres: ["Драма", "Детектив"], rating: 8.4, age: "12+", img: 1039, seasons: 3, episodes: 24, minutes: 45, overview: "Каждый вечер он зажигает сорок фонарей. Однажды сорок первый загорается сам — на улице, которой нет на карте."),
        T(id: "paper-boats", kind: "movie", title: "Бумажные лодки", original: "Paper Boats", year: 2026, genres: ["Драма"], rating: 7.6, age: "12+", img: 1043, seasons: 0, episodes: 0, minutes: 104, overview: "Две сестры спускают по реке письма, которые так и не решились отправить."),
        T(id: "falling-stars", kind: "series", title: "Станция падающих звёзд", original: "Hoshi no Eki", year: 2026, genres: ["Фантастика", "Приключения"], rating: 8.0, age: "12+", img: 1016, seasons: 1, episodes: 12, minutes: 24, overview: "Грузовой лифт на орбиту обслуживают трое школьников и один очень старый кот.", anime: true),
        T(id: "salt-road", kind: "series", title: "Соляная дорога", original: "Salt Road", year: 2022, genres: ["История", "Приключения"], rating: 7.7, age: "16+", img: 1018, seasons: 2, episodes: 16, minutes: 50, overview: "Караван везёт соль через перевал, где по ночам кто-то переставляет вехи."),
        T(id: "glass-pilot", kind: "movie", title: "Стеклянный пилот", original: "The Glass Pilot", year: 2025, genres: ["Фантастика", "Драма"], rating: 7.3, age: "12+", img: 1035, seasons: 0, episodes: 0, minutes: 117, overview: "Испытатель планеров видит в отражении кабины полёт, который ещё не состоялся."),
        T(id: "winter-garden", kind: "movie", title: "Зимний сад", original: "Fuyu no Niwa", year: 2024, genres: ["Фэнтези"], rating: 8.1, age: "6+", img: 1040, seasons: 0, episodes: 0, minutes: 96, overview: "Мальчик ухаживает за садом, который цветёт только под снегом.", anime: true),
    ]
    static func find(_ id: String) -> T? { (titles + outside).first { $0.id == id } }
    /// `-mock long`: названия как у ранобэ и описания в несколько абзацев; длина у соседних разная
    private func stretched(_ t: T) -> T {
        guard scenario == "long", let n = (Self.titles + Self.outside).firstIndex(where: { $0.id == t.id }) else { return t }
        var t = t
        t.original += [" and the Long Way Home", " — The Night Conductor Who Remembered Every Passenger but Forgot His Own Name"][n % 2]
        t.title += [", или Как я проспал последнюю электричку", " и ночной проводник, который помнил всех пассажиров, кроме самого себя, а утром снова стоял на том же перроне"][n % 2]
        t.overview = Array(repeating: t.overview, count: 6).joined(separator: " ")
        return t
    }
    private var downloader: Bool { scenario == "downloader" || scenario == "nosources" }
    /// Витрина: всё кино, своё — с отметкой
    private func wide(_ section: String?) -> [[String: Any]] {
        var all: [T] = []
        for i in 0..<max(Self.titles.count, Self.outside.count) { all += [Self.outside, Self.titles].compactMap { $0.indices.contains(i) ? $0[i] : nil } }
        return all.map(discovered).filter { d in
            let anime = d["anime"] as! Bool, kind = d["kind"] as! String
            return switch section { case "movies", "movie": kind == "movie" && !anime; case "series": kind == "series" && !anime; case "anime": anime; default: true }
        }
    }
    private func discovered(_ t: T) -> [String: Any] {
        let t = stretched(t)
        let own = Self.titles.contains { $0.id == t.id }
        var d: [String: Any] = ["provider": "mock", "id": (Self.titles + Self.outside).firstIndex { $0.id == t.id }!, "kind": t.kind, "anime": t.anime, "title": t.title, "originalTitle": t.original, "year": t.year, "overview": t.overview,
                                "posterUrl": Self.img(t.img, 600, 900), "backdropUrl": Self.img(t.img, 1920, 1080), "rating": t.rating, "genres": t.genres, "available": own || !missing(t.id)]
        if own || adopted.contains(t.id) { d["titleId"] = t.id }
        d["dub"] = dub(t)
        d["premiere"] = premiere(t.id)
        return d
    }
    // MARK: Своя озвучка: `-dub ask` — сервер предлагает студию

    private static let studios = [("jaskier", "Jaskier"), ("anilibria", "AniLibria"), ("harbour", "Тихая гавань")].map { ["id": $0.0, "name": $0.1] }
    private var asking: Bool { UserDefaults.standard.string(forKey: "dub") == "ask" }
    private var mine: [[String: String]] { (settings["audioStudios"] as? [String] ?? []).compactMap { id in Self.studios.first { $0["id"] == id } } }
    private func dub(_ t: T) -> [String: Any]? {
        guard t.anime, let s = mine.first, Self.titles.contains(where: { $0.id == t.id }) else { return nil }
        return ["studio": s["name"]!, "here": t.id != "bridge-aoi"]
    }
    private func reach(_ t: T) -> [[String: Any]] {
        guard dub(t) != nil else { return [] }
        return mine.enumerated().map { n, s in
            var r: [String: Any] = ["studioId": s["id"]!, "studio": s["name"]!, "all": false, "here": t.kind == "movie" ? [String: Int]() : ["season": 1, "episode": 8 - n]]
            if t.kind != "movie", n == 0 { r["release"] = ["season": 2, "episode": 3] }
            return r
        }
    }
    private static let shelves: [(String, String, String?, String)] = [
        ("trending", "Сейчас смотрят", nil, "all movies series anime"), ("for-you", "Для вас", "По оценкам и тому, что вы досматриваете", "all"), ("because", "Похоже на «Станцию Сайто»", nil, "all"),
        ("movies-now", "Новинки кино", nil, "all"), ("movies-out", "Уже в хорошем качестве", nil, "movies"), ("movies-cinema", "Пока только в кино", nil, "movies"), ("movies-short", "До полутора часов", nil, "movies"), ("movies-long", "На весь вечер", nil, ""), ("series-popular", "Популярные сериалы", nil, "all series"), ("series-whole", "Можно смотреть целиком", "Последний сезон вышел полностью", "series"), ("anime-season", "Что взять в этом сезоне", nil, "all anime"), ("movies-top", "Высокие оценки", nil, "all movies"), ("upcoming", "Скоро выйдут", nil, "all movies"),
    ]
    private static let moods = [("season", "Всё"), ("season-10751", "Семейное"), ("season-35", "Комедии"), ("season-10749", "Романтика"), ("season-16", "Мультфильмы"), ("season-27", "Страшное")]
    /// Своё настроение — свой набор, чтобы было видно, что полка сменилась
    private func seasonal(_ id: String) -> [String: Any] {
        let all = ofShelf(id, "all"), n = Self.moods.firstIndex { $0.0 == id } ?? 0
        return ["id": id, "title": MockRecap.season, "reason": "До Нового года 8\u{A0}дней", "items": Array(all[(n * 3)...] + all[..<(n * 3)]), "more": true, "tabs": Self.moods.map { ["id": $0.0, "title": $0.1] }]
    }
    private func ofShelf(_ id: String, _ section: String?) -> [[String: Any]] {
        wide(section).filter { d in
            let movie = d["kind"] as! String == "movie", anime = d["anime"] as! Bool
            if id == "movies-cinema" { return d["premiere"] != nil }
            return id.hasPrefix("movies") || id == "upcoming" ? movie : id.hasPrefix("series") ? !movie && !anime : id.hasPrefix("anime") ? anime : true
        }.enumerated().map { n, d in
            guard id == "anime-season" else { return d }
            return d.merging(["reason": ["Потому что вам понравилось: «Станция Сайто»", "Ваш жанр: мистика", "Режиссёр: Харуто Иноуэ"][n % 3], "match": 96 - n * 4]) { $1 }
        }
    }
    private func explore(_ section: String) -> [String: Any] {
        if scenario == "nokey" || scenario == "empty" { return ["enabled": false, "spotlight": [Any](), "shelves": [Any](), "brands": [Any]()] }
        var shelves = Self.shelves.enumerated().filter { $0.element.3.split(separator: " ").contains(Substring(section)) }.map { n, s in
            let all = ofShelf(s.0, section), cut = min(n * 2, all.count / 2)
            var x: [String: Any] = ["id": s.0, "title": s.1, "items": Array(all[cut...] + all[..<cut]), "more": s.0 != "because"]
            x["reason"] = s.2
            if s.0 == "movies-short" { x["choices"] = [["id": "movies-short", "title": "До полутора часов"], ["id": "movies-long", "title": "На весь вечер"]] }
            return x
        }
        // Сразу за «Для вас», как у настоящего
        if section == "all", scenario != "old" { shelves.insert(seasonal("season"), at: min(2, shelves.count)) }
        if section == "movies" { return ["enabled": true, "spotlight": Array(wide(section).prefix(5)), "shelves": shelves, "brands": brands, "sagas": (0..<Self.sagas.count).map { saga($0) }] }
        return ["enabled": scenario != "demo", "spotlight": Array(wide(section).prefix(5)), "shelves": shelves, "brands": brands]
    }
    // MARK: Ещё в кино и саги

    private var waits: Set<String> = []
    /// Дни считаются от сегодняшнего: иначе снимки однажды покажут прошлое
    private static func day(_ n: Int) -> String { Date.now.addingTimeInterval(Double(n) * 86400).formatted(.iso8601.year().month().day()) }
    private func premiere(_ id: String) -> [String: Any]? {
        let days: [String: (Int, Int?)] = ["paper-boats": (-20, 22), "glass-pilot": (-34, nil), "winter-garden": (-6, 40)]
        guard missing(id), let days = days[id] else { return nil }
        var out: [String: Any] = ["showing": true, "cinema": Self.day(days.0), "waiting": waits.contains(id)]
        out["home"] = days.1.map(Self.day)
        return out
    }
    private static let sagas: [(String, [(String, String)], Int)] = [
        ("Северный ветер", [("Северный ветер", "deep-signal"), ("Северный ветер: Обратный путь", "fog-river"), ("Северный ветер: Последний маяк на краю замёрзшего моря", "height"), ("Северный ветер: Оттепель", "lighthouse"), ("Северный ветер: Возвращение", "")], 2),
        ("Смотритель", [("Смотритель", "bench-bay"), ("Смотритель и море", "ash-desert"), ("Смотритель возвращается домой", "last-car")], 1),
        ("Полуночный трамвай", [("Полуночный трамвай", "last-car"), ("Полуночный трамвай 2", "red-lipstick")], 0),
    ]
    private func saga(_ n: Int, parts all: Bool = false) -> [String: Any] {
        let (name, titles, seen) = Self.sagas[n]
        let parts = titles.enumerated().map { i, t -> [String: Any] in
            var item = discovered(Self.find(t.1) ?? Self.find("winter-garden")!)
            let out = !t.1.isEmpty
            item["title"] = t.0; item["year"] = 2015 + i * 3; item["originalTitle"] = nil; item["premiere"] = nil
            return ["item": item, "date": out ? "\(2015 + i * 3)-03-14" : Self.day(200), "out": out, "watched": out && i < seen, "progress": n == 0 && i == seen ? 0.35 : 0]
        }
        let next = parts.first { $0["out"] as! Bool && !($0["watched"] as! Bool) }!
        var s: [String: Any] = ["id": "s\(n)", "name": name, "total": parts.count { $0["out"] as! Bool }, "watched": seen, "next": next, "backdropUrl": (next["item"] as! [String: Any])["backdropUrl"]!]
        if all { s["parts"] = parts }
        return s
    }
    private static let all = titles + outside
    /// Как у настоящей: страницы разной длины, вторая пустая
    private func explorePage(_ id: String, _ q: [String: String]) -> Any {
        if id.hasPrefix("season-"), (q["page"] ?? "1") == "1" { return seasonal(id).merging(["page": 1, "pages": 1]) { $1 } }
        guard let title = Self.shelves.first(where: { $0.0 == id })?.1 ?? (id == "season" ? MockRecap.season : nil) ?? brands.first(where: { $0["id"] as? String == id })?["name"] as? String ?? (id == "all" ? "Весь каталог" : nil) else { return 404 }
        var all = (0..<4).flatMap { n in
            ofShelf(id, q["section"]).map { d in var d = d; d["id"] = (d["id"] as! Int) + n * 1000; if n > 0 { d["titleId"] = nil; d["available"] = false }; return d }
        }.filter { d in
            let kind = q["kind"].map { k in k == "anime" ? d["anime"] as! Bool : d["kind"] as! String == k } ?? true
            return kind && MockShelves.fits(Self.all[(d["id"] as! Int) % 1000], q, wide: true) && (q["unseen"] == nil || !watched.contains(d["titleId"] as? String ?? ""))
        }
        if q["sort"] == "rating" { all.sort { $0["rating"] as! Double > $1["rating"] as! Double } }
        if q["sort"] == "new" { all.sort { $0["year"] as! Int > $1["year"] as! Int } }
        var pages = [Array(all.prefix(7)), [], Array(all.dropFirst(7).prefix(40)), Array(all.dropFirst(47))]
        while pages.count > 1, pages.last!.isEmpty { pages.removeLast() }
        let page = Int(q["page"] ?? "1")!
        return ["title": title, "items": pages.indices.contains(page - 1) ? pages[page - 1] : [], "page": page, "pages": pages.count, "total": all.count]
    }

    /// Вымышленные студии: цветная плашка и эмблема с буквами, чёрный, белый и цветной логотип, без логотипа и с битым адресом
    private let brands: [[String: Any]] = [
        ["id": "meridian", "name": "Meridian", "logoUrl": MockTransport.logo("MERIDIAN", plate: CGColor(red: 0.85, green: 0.14, blue: 0.16, alpha: 1), ink: CGColor(gray: 1, alpha: 1))],
        ["id": "nordlys", "name": "Nordlys Pictures", "logoUrl": MockTransport.logo("nordlys", ink: CGColor(gray: 0, alpha: 1))],
        ["id": "lantern", "name": "Lantern", "logoUrl": MockTransport.logo("LAN", emblem: CGColor(red: 0.02, green: 0.1, blue: 0.4, alpha: 1), ink: CGColor(red: 1, green: 0.8, blue: 0.2, alpha: 1))],
        ["id": "tidewater", "name": "Tidewater Television"],
        ["id": "halfmoon", "name": "Half Moon", "logoUrl": MockTransport.logo("half moon", ink: CGColor(gray: 1, alpha: 1))],
        ["id": "kawa", "name": "Kawa Animation", "logoUrl": "data:image/png;base64,broken"],
        ["id": "orchard", "name": "Orchard Row", "logoUrl": MockTransport.logo("ORCHARD", ink: CGColor(red: 0.16, green: 0.6, blue: 0.36, alpha: 1))],
    ]
    /// Названия картинками: светлая, цветная и битая — вместо неё должен остаться текст. У остальных тайтлов картинки нет
    private static let logos = [
        "northern-light": logo("СЕВЕРНЫЙ СВЕТ", ink: CGColor(gray: 1, alpha: 1)),
        "saito": logo("станция сайто", ink: CGColor(red: 1, green: 0.8, blue: 0.4, alpha: 1)),
        "red-lipstick": "data:image/png;base64,broken",
    ]
    private static func logo(_ text: String, plate: CGColor? = nil, emblem: CGColor? = nil, ink: CGColor) -> String {
        let c = CGContext(data: nil, width: 600, height: 180, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        if let plate { c.setFillColor(plate); c.fill(CGRect(x: 0, y: 0, width: 600, height: 180)) }
        if let emblem { c.setFillColor(emblem); c.fillEllipse(in: CGRect(x: 60, y: 0, width: 480, height: 180)) }
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [.init(kCTFontAttributeName as String): CTFontCreateWithName("Onest-Bold" as CFString, 104, nil), .init(kCTForegroundColorAttributeName as String): ink]))
        let w = CTLineGetTypographicBounds(line, nil, nil, nil), k = min(1, 560 / w)
        c.translateBy(x: 300 - w * k / 2, y: 54); c.scaleBy(x: k, y: k)
        CTLineDraw(line, c)
        let data = NSMutableData()
        let out = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil)!
        CGImageDestinationAddImage(out, c.makeImage()!, nil)
        CGImageDestinationFinalize(out)
        return "data:image/png;base64," + (data as Data).base64EncodedString()
    }
    private func missing(_ id: String) -> Bool { Self.outside.contains { $0.id == id } && streams[id, default: 0] < 2 }
    static let names = ["Тот, кто остался", "Расписание без номеров", "Перрон под снегом", "Голоса из радиорубки", "Кто купил билет", "Семь минут тишины", "Туннель без света", "Станция, которой нет", "Мио и смотритель", "Обратный поезд", "Все пассажиры", "Последний рейс"]
    static let stills = [227, 232, 1036, 1078, 1033, 1064, 117, 220, 1021, 249, 257, 1022]

    // MARK: Ответы

    private var copies = MockCopies()
    func send(_ r: URLRequest) async throws -> (Data, Int) {
        try await Task.sleep(for: .milliseconds(180))
        if scenario == "offline" { throw APIError.offline("Не удалось подключиться к серверу") }
        let c = URLComponents(url: r.url!, resolvingAgainstBaseURL: true)!
        let q = Dictionary((c.queryItems ?? []).map { ($0.name, $0.value ?? "") }, uniquingKeysWith: { a, _ in a })
        let body = r.httpBody.flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any] ?? [:]
        // Тайтл заводится несколько секунд
        if c.path == "/api/discover", r.httpMethod == "POST" { try await Task.sleep(for: .seconds(3)) }
        if scenario == "slow", c.path == "/api/explore" { try await Task.sleep(for: .seconds(8)) }
        if c.path.hasSuffix("/releases") { try await Task.sleep(for: .seconds(2)) }
        // Первый запуск из раздачи: долгое ожидание и отказ, со второй попытки — видео
        if c.path == "/api/playback", let id = body["titleId"] as? String, streams[id] != nil {
            try await Task.sleep(for: .seconds(6))
            if !refused {
                refused = true
                return (Data(#"{"error":{"code":"no_peers","message":"Раздача не отвечает: сейчас нет участников"}}"#.utf8), 503)
            }
        }
        let out = answer(r.httpMethod ?? "GET", c.path, q, body)
        if let e = out as? Int { return (Data(#"{"error":{"code":"mock","message":"Проверочная ошибка"}}"#.utf8), e) }
        if let e = out as? MockGate.Refusal { return (try JSONSerialization.data(withJSONObject: ["error": ["code": "mock", "message": e.text]]), e.status) }
        if let e = out as? MockPlugins.Fault { return (try JSONSerialization.data(withJSONObject: ["error": ["code": e.code, "message": e.message]]), e.status) }
        guard let out else { return (Data(), 204) }
        return (try JSONSerialization.data(withJSONObject: out, options: .fragmentsAllowed), 200)
    }

    private func answer(_ method: String, _ path: String, _ q: [String: String], _ b: [String: Any]) -> Any? {
        let p = path.split(separator: "/").map(String.init)
        if scenario == "error", path != "/api/me", path != "/api/auth/methods" { return 500 }
        if scenario != "old", let out = gate.answer(method, Array(p.dropFirst()), b, admin: scenario == "nosources") { return out }
        if scenario != "old", let out = lists.answer(method, Array(p.dropFirst()), q, b) { return out }
        if scenario != "old", scenario != "empty", let out = recap.answer(method, Array(p.dropFirst()), card: { self.card($0) }) { return out }
        if let out = plugins.answer(method, Array(p.dropFirst()), q, b, card: { self.card($0) }) { return out }
        if let out = social.answer(method, Array(p.dropFirst()), q, b, card: { self.card($0) }) { return out }
        if scenario == "old", path.hasPrefix("/api/shelves") { return 404 }
        switch (method, p.dropFirst().joined(separator: "/")) {
        case (_, let s) where p.count > 1 && p[1] == "offline" && !s.isEmpty: return copies.answer(method, Array(p.dropFirst(2)), b) { self.playback($0) }
        case ("GET", "stickers"): return memes
        case ("PATCH", let s) where s.hasPrefix("stickers/"):
            guard let i = memes.firstIndex(where: { "stickers/\($0["id"] ?? "")" == s }) else { return 404 }
            (memes[i]["name"], memes[i]["soundIcon"], memes[i]["soundColor"]) = (b["name"], b["icon"], b["color"])
            return memes[i]
        case ("GET", "gifs"): return UserDefaults.standard.string(forKey: "gifs").map { ["api": $0, "who": "demo", "filter": "medium"] as [String: Any] } ?? NSNull() as Any
        case ("GET", "rooms"): return roomJSON().map { [$0] } ?? [[String: Any]]()
        case ("POST", "rooms"):
            room = MockRoom(id: Self.roomId, titleId: b["titleId"] as? String ?? "saito", episode: b["episodeId"] as? String, mine: true)
            return roomJSON()
        case ("GET", "auth/methods"): return ["serverName": "Домашний кинозал", "version": "0.1.0", "oidc": ["name": "daly.rest"], "password": true, "demo": scenario == "demo", "local": scenario == "demo"]
        case ("POST", "auth/device/start"): return ["deviceCode": "d", "userCode": "K7QM-24", "verifyUrl": "http://127.0.0.1:4699/tv?code=K7QM24", "intervalMs": 2000, "expiresInMs": 600_000]
        case ("POST", "auth/device/poll"): polls += 1; return polls > 30 ? ["status": "ok", "token": "t"] : ["status": "pending"]
        case ("GET", "me"):
            if scenario == "login" || gate.outside { return 401 }
            return gate.abilities(scenario).merging(["id": "u", "name": "Мира", "offline": true, "email": "mira@example.com", "roles": scenario == "waiting" ? [] : downloader ? (scenario == "nosources" ? ["viewer", "admin"] : ["viewer", "downloader", "approver"]) : scenario == "finder" ? ["viewer", "finder"] : scenario == "agent" || Self.staff ? ["viewer", "admin"] : ["viewer"], "settings": settings, "ownAgent": ["agent", "finder"].contains(scenario) || downloader, "ownPlugins": scenario != "old"]) { $1 }
        case ("PATCH", "me/settings"):
            for (k, v) in b {
                if let new = v as? [String: Any], var old = settings[k] as? [String: Any] { old.merge(new) { $1 }; settings[k] = old } else { settings[k] = v }
            }
            return settings
        case ("GET", "me/push"): return ["key": "", "apple": scenario.hasPrefix("push"), "devices": pushed]
        case ("PUT", "me/push"): if b["renew"] == nil { pushed.insert(Self.phone, at: 0) }; return nil
        case ("POST", "me/push/test"): return ["ok": true]
        case ("DELETE", let s) where s.hasPrefix("me/push/"): pushed.removeAll { $0["id"] as? String == String(s.dropFirst(8)) }; return nil
        case ("GET", "me/devices"):
            return [["id": "1", "name": "iPhone", "platform": "ios", "current": true, "lastSeenAt": "2026-12-22T08:00:00Z", "createdAt": "2026-12-01T08:00:00Z"],
                    ["id": "2", "name": "Apple TV в гостиной", "platform": "tvos", "current": false, "lastSeenAt": "2026-12-21T21:10:00Z", "createdAt": "2026-12-01T08:00:00Z"]]
        // Домашний агент: только Mac, `-mock agent`
        case ("GET", "admin/agent") where scenario == "agent":
            let state = UserDefaults.standard.string(forKey: "agentState") ?? "off"
            let mine = !["off", "missing", "other", "bad_token"].contains(state)
            var out: [String: Any] = ["online": state == "online" || state == "other", "homeNetwork": false, "thisComputer": false]
            if !["off", "missing"].contains(state) { out["token"] = ["id": mine ? "mine" : "other", "createdAt": "2026-12-20T10:00:00Z"]; out["host"] = mine && state != "replaced" ? "Mac Миры" : "Mac mini в гостиной" }
            return out
        case ("POST", "admin/agent/token") where scenario == "agent": return ["id": "mine", "token": "mock"]
        case ("GET", "me/agents"):
            let own = UserDefaults.standard.string(forKey: "ownState") ?? "off", none = UserDefaults.standard.bool(forKey: "noComputers")
            var list: [[String: Any]] = none ? [] : [["id": "c2", "name": "Ноутбук в спальне", "os": "windows", "main": false, "online": false, "lastSeenAt": "2026-12-21T21:10:00Z"]]
            if own == "online" { list.insert(["id": "mine", "name": "Mac Миры", "os": "macos", "main": false, "online": true, "lastSeenAt": "2026-12-22T08:00:00Z"], at: 0) }
            return ["allowed": true, "max": 5, "computers": list, "shared": ["online": true]] as [String: Any]
        case ("POST", "me/agents"): return ["id": "mine", "token": "mock"]
        // Сервер подключён к DalyHub: `-hub YES`, состояние агента — `-homeState`
        case ("GET", "me/hub"):
            guard UserDefaults.standard.bool(forKey: "hub") else { return ["connected": false, "account": false] }
            let on = UserDefaults.standard.string(forKey: "homeState") ?? "off"
            return ["connected": true, "account": true, "name": "Дом у озера", "url": "https://hub.example", "sub": "00000000-0000-0000-0000-000000000001",
                    "agent": ["own": on == "off" ? NSNull() as Any : ["name": on == "standby" ? "Mac mini в гостиной" : "Mac Миры", "online": on != "offline"] as [String: Any], "shared": ["name": "Сервер в кладовке", "online": true]]] as [String: Any]
        case ("POST", "me/hub/computer"): return ["machineId": "00000000-0000-0000-0000-0000000000aa", "token": "dham_mock", "hubUrl": "https://hub.example", "tunnelUrl": "wss://hub.example/api/agent/tunnel", "sub": "00000000-0000-0000-0000-000000000001"]
        case ("GET", "admin/indexers") where scenario == "agent":
            return [["id": "i1", "name": "Северная полка", "kind": "torznab", "viaAgent": true], ["id": "i2", "name": "Открытый архив", "kind": "html", "viaAgent": false],
                    ["id": "i3", "name": "Архив радиоспектаклей", "kind": "plugin", "viaAgent": true]]
        case ("GET", "admin/plugins") where scenario == "agent": return [["id": "p1", "name": "Архив радиоспектаклей", "viaAgent": true]]
        case ("GET", "home"): return scenario == "empty" ? ["spotlight": [Any](), "shelves": [Any]()] : home()
        case ("GET", "watching"): return scenario == "empty" ? [Any]() : watching(q["section"] ?? "all")
        case ("GET", "titles"): return list(q)
        case ("GET", "genres"):
            let all = filter(q).flatMap(\.genres)
            return Dictionary(grouping: all, by: \.self).map { ["name": $0.key, "count": $0.value.count] as [String: Any] }.sorted { ($0["name"] as! String) < ($1["name"] as! String) }
        case ("GET", "search"): return search(q["q"] ?? "")
        case ("POST", "playback"): return playback(b)
        case ("GET", "discover"):
            let k = (q["q"] ?? "").lowercased()
            return ["items": Self.outside.filter { $0.title.lowercased().contains(k) }.map(discovered)]
        case ("POST", "discover"):
            let id = (Self.titles + Self.outside)[(b["id"] as? Int ?? 0) % 1000].id
            adopted.insert(id)
            return ["id": id]
        case ("GET", "studios"): return Self.studios
        case ("GET", "anime/dubs"): return ["studios": mine, "suggest": asking ? Self.studios[0] : NSNull() as Any]
        case ("GET", "explore"): return explore(q["section"] ?? "all")
        // old — сервер до своих полок: один жанр и один год
        case ("GET", "explore/filters"): return scenario == "old" ? 404 : MockShelves.fields(q["section"])
        case ("GET", "explore/genres"): return MockShelves.fields(nil)["genres"]
        case ("GET", "titles/facets"): return MockShelves.facets(filter(q))
        case ("GET", "shelves/rows"): return shelves.all.filter { q["on"] == "home" ? $0["home"] as! Bool : $0["section"] as? String == q["on"] }.map(ownRow)
        case ("GET", "downloads"): return streams.keys.map { ["id": "d-\($0)", "state": "watch", "keep": false, "titleId": $0] as [String: Any] }
        case ("POST", "downloads"):
            let id = b["titleId"] as? String ?? "", keep = b["keep"] as? Bool ?? true
            streams[id] = 0
            return ["id": "d-\(id)", "state": keep ? "downloading" : "watch", "keep": keep, "titleId": id]
        default: break
        }
        if p.dropFirst().first == "shelves" { return shelves.answer(method, p.count > 2 ? p[2] : nil, b) }
        guard p.count >= 3 else { return nil }
        let id = p[2]
        switch (method, p[1], p.count > 3 ? p[3] : "") {
        case ("GET", "rooms", _): return room?.id == id ? roomJSON() : 404
        case ("DELETE", "rooms", _): room = nil; line?.finish(); line = nil
        case ("GET", "explore", _): return explorePage(id, q)
        case ("GET", "sagas", _): return Int(id.dropFirst()).flatMap { Self.sagas.indices.contains($0) ? saga($0, parts: true) : nil } ?? 404
        case ("PUT", "titles", "wait"): waits.insert(id)
        case ("DELETE", "titles", "wait"): waits.remove(id)
        case ("GET", "titles", ""):
            if let n = streams[id] { streams[id] = n + 1 }
            return detail(id) ?? 404
        case ("GET", "titles", "glance"):
            var g: [String: Any] = ["card": card(id), "target": target(id)]
            if let url = UserDefaults.standard.string(forKey: "trailer") { g["trailer"] = ["url": url, "durationMs": 20_000] as [String: Any] }
            return g
        case ("GET", "titles", "recall"): return recall(id)
        case ("GET", "titles", "releases"): return releases(series: Self.find(id)?.kind == "series", season: q["season"].flatMap { Int($0) })
        case ("GET", "titles", "versions"): return ["versions": versions(streaming: streams[id] != nil), "selection": selection()]
        case ("GET", "titles", "episodes"): return (1...12).map { episode(id, Int(q["season"] ?? "1") ?? 1, $0) }
        case ("GET", "titles", "similar"): return ["kodama-forest", "fog-river", "hotel-midnight", "bridge-aoi", "northern-light", "last-car"].filter { $0 != id }.map { card($0) }
        case ("GET", "titles", "soundtrack"): return scenario == "old" ? 404 : ["soundtrack": Self.soundtracks[id] ?? NSNull() as Any]
        case ("PUT", "titles", "list"): inList.insert(id)
        case ("DELETE", "titles", "list"): inList.remove(id)
        case ("PUT", "titles", "status"): if ["paused", "dropped"].contains(b["status"] as? String) { hidden.insert(id) }
        case ("PUT", "titles", "rating"): liked[id] = b["value"] as? Int
        case ("PUT", "titles", "score"): score[id] = b["score"] as? Int; liked[id] = Score.liked(score[id])
        case ("PUT", "titles", "watched"): if b["watched"] as? Bool == true { watched.insert(b["episodeId"] as? String ?? id) } else { watched.remove(b["episodeId"] as? String ?? id) }
        case ("PUT", "titles", "prefs"): prefs.merge(b) { $1 }; return prefs
        case ("DELETE", "continue", _): hidden.insert(id)
        case ("GET", "people", _): return ["id": id, "name": "Хана Като", "photo": Self.img(1005, 400, 400), "bio": "Актриса озвучивания. Голос Мио в «Станции Сайто».", "titles": ["saito", "bridge-aoi", "kodama-forest"].map { card($0) }]
        case ("POST", "playback", _): if let ms = b["positionMs"] as? Int { position[id] = ms }
        default: break
        }
        return nil
    }

    /// Что нашлось в DalyWave: у сериала и у фильма, у остальных саундтрека нет
    private static var soundtracks: [String: Any] { [
        "saito": ["id": "a1", "playlist": false, "title": "Станция Сайто: музыка из сериала", "artist": "Рэн Акияма", "year": 2023, "trackCount": 24,
                  "appUrl": "dalywave://play?type=album&id=a1&server=https%3A%2F%2Fwave.example", "webUrl": "https://wave.example/album/a1"] as [String: Any],
        "last-car": ["id": "p1", "playlist": true, "title": "Последний вагон", "artist": NSNull(), "year": NSNull(), "trackCount": 12,
                     "appUrl": "dalywave://play?type=playlist&id=p1&server=https%3A%2F%2Fwave.example", "webUrl": "https://wave.example/playlist/p1"] as [String: Any],
    ] }

    static func img(_ id: Int, _ w: Int, _ h: Int) -> String { "https://picsum.photos/id/\(id)/\(w)/\(h)" }

    private func card(_ id: String, reason: String? = nil) -> [String: Any] {
        let t = stretched(Self.find(id) ?? Self.titles[0])
        var c: [String: Any] = [
            "id": t.id, "kind": t.kind, "anime": t.anime, "title": t.title, "originalTitle": t.original, "year": t.year, "rating": t.rating, "ageRating": t.age,
            "runtimeMs": t.minutes * 60_000, "genres": t.genres, "overview": t.overview, "poster": Self.img(t.img, 600, 900), "backdrop": Self.img(t.img, 1920, 1080),
            "seasonCount": t.seasons, "episodeCount": t.episodes, "hasDub": true, "hasSubs": t.anime, "height": t.anime ? 1080 : 2160,
            "inList": inList.contains(t.id), "liked": liked[t.id] ?? 0, "watched": watched.contains(t.id), "addedAt": "2026-12-20T10:00:00Z",
        ]
        if let logo = Self.logos[t.id] { c["logo"] = logo }
        if let n = score[t.id] { c["myScore"] = n }
        if let reason { c["reason"] = reason }
        c["dub"] = dub(t)
        return c
    }
    private func target(_ id: String) -> [String: Any] {
        var t = place(id)
        let days = UserDefaults.standard.integer(forKey: "away")
        if t["episodeId"] != nil { t["recall"] = Date.now.addingTimeInterval(-86_400 * Double(max(2, days))).formatted(.iso8601) }
        return t
    }
    private func recall(_ id: String) -> [String: Any] {
        let t = target(id), n = t["episode"] as! Int, season = t["season"] as! Int
        return ["target": t, "episodes": (max(1, n - 4)..<n).reversed().map { episode(id, season, $0) }]
    }
    private func place(_ id: String) -> [String: Any] {
        let t = Self.find(id) ?? Self.titles[0]
        let d = t.minutes * 60_000
        if id == "saito" { return ["titleId": id, "episodeId": "saito-2-7", "season": 2, "episode": 7, "episodeTitle": Self.names[6], "positionMs": 92_000, "durationMs": 1_450_000, "state": "resume"] }
        if t.kind == "series" { return ["titleId": id, "episodeId": "\(id)-1-4", "season": 1, "episode": 4, "episodeTitle": "Тишина в эфире", "positionMs": d * 38 / 100, "durationMs": d, "state": "resume"] }
        return ["titleId": id, "positionMs": id == "red-lipstick" ? d * 72 / 100 : 0, "durationMs": d, "state": id == "red-lipstick" ? "resume" : "start"]
    }
    private func shelf(_ id: String, _ title: String, _ reason: String?, _ ids: [String], query: String? = nil) -> [String: Any] {
        var s: [String: Any] = ["id": id, "kind": "titles", "title": title, "items": ids.map { card($0) }]
        s["reason"] = reason; s["query"] = query
        return s
    }
    private func home() -> [String: Any] {
        let cont = [("saito", 117), ("northern-light", 1022), ("red-lipstick", 1027), ("night-city", 274), ("sakura-fog", 257)].filter { !hidden.contains($0.0) }.map {
            ["title": card($0.0), "target": target($0.0), "still": Self.img($0.1, 640, 360), "updatedAt": "2026-12-21T20:00:00Z"] as [String: Any]
        }
        return ["recap": scenario == "old" ? NSNull() : recap.invite { card($0) } ?? NSNull() as Any,
                "spotlight": [["card": card("northern-light", reason: "Новый сезон · все 8 серий уже на сервере"), "target": target("northern-light")]],
                "shelves": [["id": "continue", "kind": "continue", "title": "Продолжить просмотр", "items": cont],
                            shelf("for-you", "Для вас", "По тому, что вы досматриваете до конца", ["last-car", "ash-desert", "ring-of-light", "hotel-midnight", "deep-signal", "bridge-aoi", "height"]),
                            shelf("because", "Потому что вы смотрите «Станцию Сайто»", "Тихая мистика и ночные города", ["kodama-forest", "fog-river", "hotel-midnight", "bridge-aoi", "northern-light"]),
                            shelf("added", "Недавно добавлено", nil, ["height", "savanna", "bench-bay", "deep-signal", "sakura-fog", "night-city"], query: "sort=added&order=desc")]]
    }
    /// «Мои сериалы»: можно включить, есть не всё, нет на сервере, ждём, дата неизвестна
    private func watching(_ section: String) -> [[String: Any]] {
        let place = { (season: Int, episode: Int, days: Double) in
            ["season": season, "episode": episode, "date": Date(timeIntervalSinceNow: days * 86400).formatted(.iso8601.year().month().day())] as [String: Any]
        }
        let cases: [(id: String, img: Int, left: Int, ready: Int, absent: [String: Any]?, next: [String: Any]?)] = [
            ("northern-light", 1022, 3, 3, nil, place(1, 7, 6)), ("night-city", 274, 5, 2, place(1, 6, -9), place(1, 9, 1)),
            ("hotel-midnight", 1078, 2, 0, place(2, 1, -3), place(2, 3, 4)), ("savanna", 1074, 0, 0, nil, place(2, 1, 22)), ("lamplighter", 1039, 0, 0, nil, nil),
        ]
        return cases.filter { section != "anime" && !hidden.contains($0.id) }.map { c in
            var x: [String: Any] = ["title": card(c.id), "left": c.left, "ready": c.ready]
            if c.ready > 0 { x["target"] = target(c.id); x["still"] = Self.img(c.img, 640, 360) }
            x["absent"] = c.absent; x["next"] = c.next
            return x
        }
    }
    private func filter(_ q: [String: String]) -> [T] {
        Self.titles.filter { t in
            (q["kind"].map { $0 == t.kind } ?? true) && (q["anime"].map { ($0 == "true") == t.anime } ?? true)
                && (q["genre"].map { t.genres.contains($0) } ?? true) && (q["year"].map { String(t.year) == $0 } ?? true) && MockShelves.fits(t, q, wide: false) && (q["unplayed"] == nil || !watched.contains(t.id)) && (q["inList"] == "true" ? inList.contains(t.id) : true)
        }
    }
    private func list(_ q: [String: String]) -> [String: Any] {
        if scenario == "empty" { return ["items": [Any](), "total": 0] }
        let t = filter(q)
        return ["items": t.map { card($0.id) }, "total": t.count]
    }
    private func ownRow(_ s: [String: Any]) -> [String: Any] {
        let section = s["section"] as! String
        var q = Dictionary(uniqueKeysWithValues: (URLComponents(string: "?\(s["query"]!)")!.queryItems ?? []).map { ($0.name, $0.value ?? "") })
        q["section"] = section
        if s["source"] as? String == "all" { return ["shelf": s, "items": (explorePage("all", q) as! [String: Any])["items"]!, "more": true] }
        q["anime"] = String(section == "anime")
        if section != "anime" { q["kind"] = section == "movies" ? "movie" : "series" }
        return ["shelf": s, "items": filter(q).map { card($0.id) }, "more": false]
    }
    private func search(_ s: String) -> [String: Any] {
        let k = s.lowercased()
        let t = Self.titles.filter { $0.title.lowercased().contains(k) || $0.original.lowercased().contains(k) }
        let e = Self.names.enumerated().filter { $0.element.lowercased().contains(k) }.map { ["titleId": "saito", "titleName": "Станция Сайто", "episode": episode("saito", 2, $0.offset + 1)] as [String: Any] }
        return ["titles": t.map { card($0.id) }, "episodes": e, "people": cast().filter { ($0["name"] as! String).lowercased().contains(k) }]
    }
    private func cast() -> [[String: Any]] {
        [("Хана Като", "Мио Сайто", 1005), ("Кайто Ямада", "Тацуя Мори", 203), ("Дзюн Ито", "Смотритель", 22), ("Сора Нисида", "Рин", 1011)].map {
            ["id": $0.0, "name": $0.0, "role": $0.1, "photo": Self.img($0.2, 400, 400), "job": "actor"]
        }
    }
    private func episode(_ id: String, _ season: Int, _ n: Int) -> [String: Any] {
        let eid = "\(id)-\(season)-\(n)", saito = id == "saito"
        let seen = watched.contains(eid) || (saito && (season == 1 || n < 7))
        return ["id": eid, "season": season, "number": n, "title": Self.names[(n - 1) % 12], "overview": n == 7 ? "Мио идёт по путям в туннель, куда уезжает поезд, и впервые видит, где он останавливается." : "Ночной поезд снова приходит без расписания, и на перроне остаётся кто-то лишний.",
                "still": Self.img(Self.stills[(n - 1) % 12], 640, 360), "durationMs": 1_450_000, "available": !(saito && season == 2 && n == 12), "hasDub": n < 10, "hasSubs": true,
                "positionMs": saito && season == 2 && n == 7 ? 92_000 : 0, "watched": seen]
    }
    /// Осмотр раздач: первая оказалась без перевода, у второй озвучек больше обещанного
    nonisolated func lines(_ request: URLRequest) -> AsyncThrowingStream<String, any Error> {
        AsyncThrowingStream { out in
            let task = Task {
                let q = request.url.flatMap { URLComponents(url: $0, resolvingAgainstBaseURL: true)?.queryItems } ?? []
                await self.look(q.first { $0.name == "season" }?.value.flatMap { Int($0) }, out)
                out.finish()
            }
            out.onTermination = { _ in task.cancel() }
        }
    }
    private func look(_ season: Int?, _ out: AsyncThrowingStream<String, any Error>.Continuation) async {
        guard var rows = releases(series: season != nil, season: season)["items"] as? [[String: Any]], rows.count > 2 else { return }
        func say(_ event: String, _ data: [String: Any]) {
            out.yield("event: \(event)")
            out.yield("data: " + String(decoding: (try? JSONSerialization.data(withJSONObject: data)) ?? Data(), as: UTF8.self))
        }
        let ru: [[String: Any]] = [["lang": "ru", "voice": "dub", "studio": "Северный дубляж", "channels": 6], ["lang": "ru", "voice": "multi", "studio": "Тихая студия", "channels": 2], ["lang": "en", "voice": "original", "channels": 6]]
        rows[0].merge(["langs": ["en"], "studios": [String](), "original": true, "inside": ["state": "checked", "container": "MKV", "codec": "hevc", "bitrate": 21_400_000, "audio": [ru[2]], "subs": [Any](), "files": 8] as [String: Any]]) { $1 }
        rows[1].merge(["voice": "dub", "original": true, "inside": ["state": "checked", "container": "MKV", "codec": "hevc", "bitrate": 5_400_000, "audio": ru, "subs": [["lang": "ru"], ["lang": "en"]], "files": 8] as [String: Any]]) { $1 }
        rows[2].merge(["inside": ["state": "silent", "audio": [Any](), "subs": [Any](), "files": 8] as [String: Any]]) { $1 }
        for i in 0 ... 3 {
            if i > 0 { try? await Task.sleep(for: .milliseconds(900)); say("items", ["source": "look", "items": [rows[i - 1]], "tookMs": 900 * i]) }
            say("look", ["done": i, "total": 3])
        }
        say("end", ["total": 3, "order": ["r1", "r0", "r2"], "best": "r1"])
    }
    private func releases(series: Bool, season: Int?) -> [String: Any] {
        if scenario == "nosources" { return ["items": [Any](), "failed": [Any](), "indexers": 0] }
        let failed = [["indexer": "Полка", "error": "Не отвечает"], ["indexer": "Чердак", "error": "Подключите свой аккаунт", "code": "plugin_account"]]
        // Второй сезон не нашёлся нигде
        if season == 2 { return ["items": [Any](), "failed": failed, "indexers": 3] }
        let rows: [(Int, String, Double, Int, [String], String, Bool)] = [
            (2160, "hevc", 48.6, 12, ["Северный дубляж"], "Архив", false), (1080, "hevc", 14.2, 84, ["Северный дубляж", "Тихая студия"], "Архив", true), (720, "h264", 6.1, 3, [], "Витрина", false),
        ]
        return ["items": rows.enumerated().map { i, r in
            var x: [String: Any] = ["id": "r\(i)", "title": "Mock.Title.\(r.0)p.WEB-DL.\(r.1)", "indexer": r.5, "sizeBytes": Int(r.2 * 1e9), "seeders": r.3, "height": r.0, "codec": r.1, "langs": ["ru", "en"], "studios": r.4, "source": "magnet:?xt=urn:btih:\(i)", "seasons": series ? [season ?? 1] : [Int](), "recommended": r.6]
            if series { x["episodes"] = ["from": 1, "to": 8] }
            return x
        }, "failed": failed, "indexers": 3]
    }
    private func versions(streaming: Bool = false) -> [[String: Any]] {
        let audio: [[String: Any]] = [
            ["id": "jaskier", "lang": "ru", "langName": "Русский", "studioId": "jaskier", "studio": "Jaskier", "dubType": "multi", "codec": "eac3", "channels": 6, "external": true, "offsetMs": 0, "default": true],
            ["id": "anilibria", "lang": "ru", "langName": "Русский", "studioId": "anilibria", "studio": "AniLibria", "dubType": "multi", "codec": "aac", "channels": 2, "external": false, "offsetMs": 0, "default": false],
            ["id": "ja", "lang": "ja", "langName": "Японский", "dubType": "original", "codec": "flac", "channels": 2, "external": true, "offsetMs": 120, "default": false],
        ]
        let subs: [[String: Any]] = [
            ["id": "signs", "lang": "ru", "langName": "Русский", "title": "Надписи и песни", "format": "ass", "forced": true, "sdh": false, "external": false, "default": true],
            ["id": "full", "lang": "ru", "langName": "Русский", "title": "Полные", "format": "ass", "forced": false, "sdh": false, "external": false, "default": false],
            ["id": "en", "lang": "en", "langName": "Английский", "title": "Full", "format": "srt", "forced": false, "sdh": false, "external": true, "default": false, "uploaded": true, "offsetMs": 150],
        ]
        return [("bd", "1080p BluRay", 1080, "hevc", 1_400_000_000), ("web", "720p WEB-DL", 720, "h264", 650_000_000)].map {
            ["id": $0.0, "label": $0.1, "width": $0.2 * 16 / 9, "height": $0.2, "codec": $0.3, "sizeBytes": $0.4, "durationMs": 1_450_000, "container": "mkv", "streaming": streaming, "audio": audio, "subtitles": subs]
        }
    }
    private func selection() -> [String: Any] {
        let audio = prefs["audioLang"] as? String == "ja" ? "ja" : prefs["audioStudioId"] as? String ?? "jaskier"
        let subs: Any = switch prefs["subtitleMode"] as? String { case "off": NSNull(); case "always": prefs["subtitleLang"] as? String == "en" ? "en" : "full"; default: "signs" }
        return ["versionId": prefs["versionHeight"] as? Int == 720 ? "web" : "bd", "audioTrackId": audio, "subtitleTrackId": subs]
    }
    private func detail(_ id: String) -> [String: Any]? {
        guard let t = Self.find(id) else { return nil }
        var d = card(id)
        d["ratings"] = [["source": "tmdb", "name": "TMDB", "value": t.rating, "max": 10], ["source": "imdb", "name": "IMDb", "value": t.rating - 0.3, "max": 10]] + (t.anime ? [["source": "anilist", "name": "AniList", "value": 84, "max": 100]] : [])
        d["countries"] = [t.anime ? "Япония" : "Норвегия"]
        d["dubs"] = reach(t)
        d["studios"] = [t.anime ? "Studio Kawara" : "Nordlys Pictures"]
        d["nativeTitle"] = id == "saito" ? "斎藤駅の夜" : nil
        d["available"] = !missing(id)
        d["target"] = missing(id) ? nil : target(id)
        d["seasons"] = (0..<t.seasons).map { ["id": "\(id)-s\($0 + 1)", "number": $0 + 1, "year": t.year + $0 * 2, "episodeCount": 12, "watchedCount": $0 == 0 ? 12 : 6] as [String: Any] }
        d["versions"] = missing(id) ? [] : versions(streaming: streams[id] != nil)
        d["selection"] = selection()
        d["prefs"] = [String: Any]()
        d["cast"] = cast()
        d["crew"] = [["id": "h", "name": "Харуто Иноуэ", "job": "Режиссёр"], ["id": "y", "name": "Юки Танабэ", "job": "Композитор"]]
        d["franchise"] = id != "saito" ? [[String: Any]]() : [("Перед рассветом", 2024, "OVA, предыстория", 220, "bridge-aoi", false, true), ("Станция Сайто", 2023, "Сериал", 242, "saito", true, true), ("Последний рейс", 2026, "Фильм", 117, "last", false, false)].map {
            ["titleId": $0.4, "title": $0.0, "year": $0.1, "relation": $0.2, "backdrop": Self.img($0.3, 640, 360), "current": $0.5, "watched": !$0.5 && $0.6, "available": $0.6]
        }
        d["externalIds"] = [String: Any]()
        d["premiere"] = premiere(id)
        d["saga"] = id == "deep-signal" ? ["id": "s0", "name": "Северный ветер"] : nil
        d.merge(social.marks(id) { self.card($0) }) { $1 }
        return d
    }
    private func playback(_ b: [String: Any]) -> [String: Any] {
        let id = b["titleId"] as? String ?? "saito"
        let series = Self.find(id)?.kind == "series"
        let eid = b["episodeId"] as? String ?? (series ? target(id)["episodeId"] as? String : nil)
        let parts = eid?.split(separator: "-").map(String.init) ?? []
        let season = parts.dropLast().last.flatMap { Int($0) } ?? 1, n = parts.last.flatMap { Int($0) } ?? 1
        let all = versions()
        let v = all.first { $0["id"] as? String == b["versionId"] as? String } ?? all[0]
        var sel = selection()
        if let a = b["audioTrackId"] as? String { sel["audioTrackId"] = a }
        if let s = b["subtitleTrackId"] { sel["subtitleTrackId"] = s }
        // Ролик короче серии: отметки сжаты под 3 минуты
        let start = position["last"] ?? (UserDefaults.standard.object(forKey: "at") as? String).flatMap { Int($0) } ?? 22_000
        var s: [String: Any] = [
            "id": "sess", "title": card(id), "mode": UserDefaults.standard.string(forKey: "mockUrl")?.hasSuffix(".mp4") == true ? "direct" : "hls", "streaming": streams[id] != nil, "url": UserDefaults.standard.string(forKey: "mockUrl") ?? "/master.m3u8", "decision": ["video": "copy", "audio": "transcode", "reason": "FLAC"], "quality": b["quality"] ?? "original",
            "qualities": ["original", "720", "480"], "durationMs": 180_000, "positionMs": start, "version": v, "versions": all, "selection": sel,
            "subtitles": (v["subtitles"] as! [[String: Any]]).map { $0.merging(["vttUrl": "/subs.vtt", "partMs": streams[id] == nil ? NSNull() : 30_000 as Any]) { $1 } }, "fonts": [String](),
            "markers": [("recap", 0, 14, 0.9), ("opening", 20, 62, 0.95), ("ending", 140, 168, 0.85), ("preview", 168, 180, 0.9)].map {
                ["id": $0.0, "type": $0.0, "startMs": $0.1 * 1000, "endMs": $0.2 * 1000, "confidence": $0.3, "verified": false, "source": "audio"] as [String: Any]
            },
            "skip": settings["skip"]!, "storyboard": ["url": "/sb-{n}.jpg", "width": 320, "height": 180, "columns": 5, "rows": 4, "intervalMs": 5000, "count": 36],
        ]
        if series {
            s["episode"] = episode(id, season, n)
            if n < 11 { s["next"] = episode(id, season, n + 1) }
        }
        return s
    }
}
#endif
