import AVFoundation
import Foundation
import Network
import Observation

/// Комната в плеере: связь, часы и общее место. Пока она есть, управление плеера идёт сюда.
/// Логика — apps/web/app/composables/useTogether.ts.
@MainActor @Observable
final class Together {
    private static let tick: Duration = .milliseconds(250)
    private static let pingMs = 5000.0
    /// Столько тишины — и связь считаем оборванной: сама система замечает это не скоро
    private static let deadMs = 13_000.0
    /// Короткую подгрузку после перемотки не объявляем: из-за неё остановились бы все
    private static let notReadyMs = 400.0

    let id: String
    private(set) var room: Room?
    private(set) var linked = false
    /// Кого ждём
    var waits: [String] { room?.waits(besides: me) ?? [] }
    var isHost: Bool { room != nil && room?.host.id == me }

    @ObservationIgnored private weak var player: PlayerModel?
    @ObservationIgnored private let api: APIClient
    @ObservationIgnored private let me: String?
    @ObservationIgnored private var clock = ServerClock()
    @ObservationIgnored private var keeper = Keeper()
    @ObservationIgnored private var jumps = JumpWatch()
    @ObservationIgnored private var socket: (any Socket)?
    @ObservationIgnored private var outbox: AsyncStream<String>.Continuation?
    /// Растёт с каждой попыткой связи: ответы прежних не в счёт
    @ObservationIgnored private var run = 0
    @ObservationIgnored private var tries = 0
    @ObservationIgnored private var heard = 0.0
    @ObservationIgnored private var pinged = 0.0
    @ObservationIgnored private var told: Bool?
    @ObservationIgnored private var doubtSince: Double?
    /// Комнату создали здесь: место в ней задаём мы, а не она нам
    @ObservationIgnored private(set) var leading: Bool
    @ObservationIgnored private var first: CheckedContinuation<Void, Never>?
    @ObservationIgnored private var retry: Task<Void, Never>?
    @ObservationIgnored private var beat: Task<Void, Never>?
    @ObservationIgnored private var net: NWPathMonitor?
    @ObservationIgnored private var closed = false

    init(id: String, leading: Bool, player: PlayerModel, me: String?) {
        self.id = id
        self.leading = leading
        self.player = player
        self.me = me
        api = player.api
    }

    private var local: Double { Date.now.timeIntervalSince1970 * 1000 }
    /// Место комнаты
    var position: Double {
        let d = player?.durationMs ?? 0
        return room?.position(at: clock.now(local), durationMs: d > 0 ? Double(d) : .infinity) ?? 0
    }

    // MARK: Вход и выход

    /// Ждём первое состояние комнаты, но не вечно: фильм важнее
    func join() async {
        connect()
        beat = Task { [weak self] in
            while !Task.isCancelled {
                self?.pulse()
                try? await Task.sleep(for: Self.tick)
            }
        }
        let monitor = NWPathMonitor()
        monitor.pathUpdateHandler = { [weak self] p in
            guard p.status == .satisfied else { return }
            Task { @MainActor in self?.online() }
        }
        monitor.start(queue: .global(qos: .utility))
        net = monitor
        await withCheckedContinuation { c in
            first = c
            arrived()
            Task { try? await Task.sleep(for: .seconds(5)); release() }
        }
    }
    func leave() {
        guard !closed else { return }
        closed = true
        run += 1
        release()
        retry?.cancel()
        beat?.cancel()
        net?.cancel()
        hangUp()
        linked = false
        room = nil
        stuck = []
        hand = nil
    }
    private func release() { first?.resume(); first = nil }
    /// Знаем и комнату, и который час на сервере — можно вставать на место
    private func arrived() { if room != nil, clock.known { release() } }

    // MARK: Связь

    private func connect() {
        retry?.cancel()
        run += 1
        let own = run
        guard let s = api.socket("/api/rooms/\(id)/live") else { return }
        socket = s
        heard = local
        told = nil
        doubtSince = nil
        // Отправляет один: «перемотай» и «играй» не должны поменяться местами
        let (queue, out) = AsyncStream.makeStream(of: String.self)
        outbox = out
        Task { for await m in queue { guard (try? await s.send(m)) != nil else { break } } }
        Task { [weak self] in
            var opened = false
            while let text = try? await s.receive() {
                guard let self, own == self.run else { return }
                heard = local
                if !opened { opened = true; greet(own) }
                if let m = try? APIClient.decoder.decode(RoomHear.self, from: Data(text.utf8)) { hear(m) }
            }
            if let self, own == self.run { lost() }
        }
    }
    /// Часы сверяем сразу несколькими короткими вопросами
    private func greet(_ own: Int) {
        Task { [weak self] in
            for _ in 0..<5 {
                guard let self, own == self.run else { return }
                ping()
                try? await Task.sleep(for: .milliseconds(150))
            }
        }
    }
    private func hear(_ m: RoomHear) {
        switch m {
        case .pong(let t, let now): clock.pong(sent: t, now: now.ms, got: local); arrived()
        case .room(let r): tries = 0; linked = true; take(r)
        case .chat(let more): listen(more)
        case .react(let by, let emoji): fly(by, emoji)
        case .sticker(let s): stick(s)
        case .hush(let text): if draft.isEmpty { draft = text }; player?.tell(L("Слишком часто, подождите пару секунд"))
        case .unknown: break
        }
    }
    private func hangUp() {
        outbox?.finish()
        outbox = nil
        socket?.close()
        socket = nil
    }
    private func lost() {
        guard !closed else { return }
        run += 1
        hangUp()
        linked = false
        let wait = Reconnect.delayMs(tries)
        tries += 1
        retry?.cancel()
        retry = Task { [weak self] in
            guard (try? await Task.sleep(for: .milliseconds(wait))) != nil else { return }
            await self?.check()
        }
    }
    /// Комнату могли закрыть: спрашиваем, прежде чем стучаться снова
    private func check() async {
        do {
            let r: Room = try await api.get("/api/rooms/\(id)")
            guard !closed, !linked else { return }
            take(r)
            connect()
        } catch let e as APIError where e.isNotFound {
            if !closed { player?.roomClosed() }
        } catch is CancellationError {} catch { lost() }
    }
    private func online() {
        guard !closed, !linked, tries > 0 else { return }
        tries = 0
        retry?.cancel()
        retry = Task { [weak self] in await self?.check() }
    }

    private func say(_ m: RoomSay) { outbox?.yield(m.text) }
    private func ping() { pinged = local; say(.ping(local)) }

    private func take(_ r: Room) {
        let was = room
        if let was {
            let names = r.joined(since: was)
            if !names.isEmpty { player?.tell(L("Теперь с\u{00A0}вами: \(names.joined(separator: ", "))")) }
        }
        // С новой серией сервер ждёт всех заново: прежнее «на месте» больше не считается
        if let was, was.episode?.id != r.episode?.id { told = false }
        room = r
        pace(r, was)
        arrived()
        if let was, let e = r.episode, was.episode?.id != e.id { player?.follow(e) }
        tick()
    }

    // MARK: Разговор

    private(set) var chat: [RoomLine] = []
    /// Недописанное переживает закрытие панели
    var draft = ""
    /// На сколько убежали от комнаты вперёд, мс — для журнала передачи
    @ObservationIgnored private(set) var drift: Double?
    /// Клавиши плеера молчат, пока человек пишет
    var typing = false
    /// Панель с чатом открыта: непрочитанного нет, и поверх видео ничего не показываем
    var reading = false { didSet { readAll(); if reading { latest = [] } } }
    /// Последние сообщения поверх видео и реакции, пока летят
    private(set) var latest: [RoomLine] = []
    private(set) var faces: [Face] = []
    private var seen = ""
    @ObservationIgnored private var talked = false
    @ObservationIgnored private var flown = 0
    struct Face: Identifiable, Equatable { let id: Int; let emoji: String; let name: String }

    var unread: Int { reading ? 0 : chat.filter { $0.id > seen && $0.by != me }.count }
    func isMine(_ m: RoomLine) -> Bool { m.by == me }
    /// Заблокировали: новое сервер уже не пришлёт, а прежнее убираем сами
    func drop(_ id: String) { chat.removeAll { $0.by == id }; latest.removeAll { $0.by == id }; stuck.removeAll { $0.by == id } }
    func write() {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard linked, !text.isEmpty else { return }
        draft = ""
        say(.chat(text))
    }
    func react(_ emoji: String) { say(.react(emoji)) }

    private func readAll() { if let id = chat.last?.id { seen = id } }
    private func listen(_ more: [RoomLine]) {
        let was = Set(chat.map(\.id))
        chat = RoomLine.adding(more, to: chat)
        // Разговор до нашего прихода — не новость
        let before = !talked
        talked = true
        if before || reading { return readAll() }
        let now = chat.filter { !was.contains($0.id) && $0.by != me }.suffix(3)
        guard !now.isEmpty else { return }
        latest = (latest + now).suffix(3)
        let ids = Set(now.map(\.id))
        Task { [weak self] in try? await Task.sleep(for: .seconds(7)); self?.latest.removeAll { ids.contains($0.id) } }
    }
    private func fly(_ by: String, _ emoji: String) {
        flown += 1
        let id = flown
        faces = (faces + [Face(id: id, emoji: emoji, name: room?.people.first { $0.id == by }?.name ?? "")]).suffix(12)
        Task { [weak self] in try? await Task.sleep(for: .seconds(2.6)); self?.faces.removeAll { $0.id == id } }
    }

    // MARK: Стикеры

    private(set) var stuck: [StickerThrow] = []
    /// Что держим в руке: на кадре виден предпросмотр, касание приклеит его туда
    var hand: Sticker? { didSet { if hand?.id != oldValue?.id { turn = nil }; sent = false } }
    /// Видео крупнее: у каждого вида свой размер
    var handSize: Double {
        get { sizes[hand?.clipUrl == nil ? 0 : 1] }
        set { sizes[hand?.clipUrl == nil ? 0 : 1] = min(Sticker.sizes.upperBound, max(Sticker.sizes.lowerBound, newValue)); sent = false }
    }
    private var sizes = [Sticker.startSize, Sticker.clipSize]
    /// Куда прилетит, в долях картинки
    var spot = CGPoint(x: 0.5, y: 0.42) { didSet { sent = false } }
    /// nil — человек не поворачивал: тогда мем чуть наклонится сам
    var turn: Double? { didSet { sent = false } }
    /// Только что бросили: предпросмотр не закрывает прилетевшее, пока его снова не тронут
    private(set) var sent = false
    /// Вместо ленты чата открыт выбор стикеров
    var trayOpen = false { didSet { if !trayOpen { hand = nil } } }
    @ObservationIgnored private var throttle = Throttle()

    private func stick(_ s: StickerThrow) {
        guard player?.app?.settings?.together?.stickers ?? true else { return }
        // Гифку сначала загружаем: пустое место никого не насмешит. Опоздала на весь срок — уже не к месту
        let since = ContinuousClock.now
        if let film = s.sticker.clipUrl.flatMap({ player?.api.resolve($0) }) {
            Task { [weak self] in
                let long = try? await AVURLAsset(url: film).load(.duration).seconds
                guard since.duration(to: .now) < Sticker.stick else { return }
                var s = s
                // Видео не открылось — останется немая картинка
                guard let long, long.isFinite, long > 0 else { s.sticker.clipUrl = nil; self?.show(s); return }
                self?.show(s, for: .seconds(min(Sticker.clipLong, long) + 0.3))
            }
            return
        }
        guard s.sticker.foreign else { return show(s) }
        Task { [weak self] in
            guard await StickerStore.shared.clip(s.sticker, nil) != nil, since.duration(to: .now) < Sticker.stick else { return }
            self?.show(s)
        }
    }
    private func show(_ s: StickerThrow, for time: Duration = Sticker.stick) {
        stuck = (stuck + [s]).suffix(10)
        Task { [weak self] in try? await Task.sleep(for: time); self?.stuck.removeAll { $0.id == s.id } }
    }
    func hurl() {
        guard let hand, linked else { return }
        guard throttle.allows(local) else { player?.tell(L("Слишком часто, подождите пару секунд")); return }
        sent = true
        let at = RoomSay.Spot(x: spot.x, y: spot.y, size: handSize, angle: turn?.rounded())
        guard hand.gif != nil else { return say(.sticker(hand.id, at)) }
        say(.gif(hand, at))
        if let api = player?.api { Task { await GifSearch.shared(hand, api) } }
    }

    // MARK: Общее место

    /// Своё действие видно сразу, сервер его подтвердит
    func play() { command(.playing, position) { .play($0) } }
    func pause() { command(.paused, player?.exactMs ?? 0) { .pause($0) } }
    func seek(to ms: Double) {
        place(ms)
        command(nil, ms) { .seek($0) }
    }
    func episode(_ id: String) { if room?.episode?.id != id { say(.episode(id)) } }

    /// Своя скорость, которую сервер ещё не подтвердил
    @ObservationIgnored private var askedRate: (rate: Double, until: Double)?
    func setRate(_ rate: Double) {
        guard room != nil else { return }
        askedRate = (rate, local + 3000)
        // Дальше место считается с новой скоростью, поэтому сначала закрепляем нынешнее
        room?.positionMs = position
        room?.at = ServerTime(ms: clock.now(local))
        room?.rate = rate
        player?.pace(Float(rate))
        say(.rate(rate))
    }
    /// Скорость комнаты. Создатель приносит свою
    private func pace(_ r: Room, _ was: Room?) {
        guard !leading, let p = player else { return }
        if let a = askedRate, a.rate == r.speed || local > a.until { askedRate = nil }
        guard askedRate == nil, p.rate != Float(r.speed) else { return }
        p.pace(Float(r.speed))
        if was != nil, let by = r.people.first(where: { $0.id == r.rateBy }) { p.tell(L("\(by.name): скорость \(Format.speed(p.rate))")) }
    }

    /// Своя озвучка, которую сервер ещё не подтвердил: его прежний ответ её не отменяет
    @ObservationIgnored private var asked: (id: String, until: Double)?
    /// Уже включённая здесь озвучка комнаты
    @ObservationIgnored private var tuned: (sound: Room.Sound, session: String)?
    func voice(_ id: String) {
        asked = (id, local + 3000)
        say(.audio(id))
    }
    /// Озвучка общая: включаем такую же у себя. Нет похожей — остаётся своя
    private func tune(_ r: Room, _ p: PlayerModel) {
        guard let want = r.audio, let s = p.session else { return }
        if let a = asked, a.id == want.id || local > a.until { asked = nil }
        guard asked == nil, tuned?.sound != want || tuned?.session != s.id else { return }
        let again = tuned?.sound == want
        tuned = (want, s.id)
        guard let a = want.same(in: s.version.audio), a.id != p.audioId else { return }
        p.choose(audio: a, quiet: true)
        if !again { p.tell(L("\(want.by): озвучка «\(a.studio ?? Format.tongue(a.lang, a.langName))»")) }
    }

    private func command(_ state: RoomState?, _ ms: Double, _ message: (Double) -> RoomSay) {
        guard room != nil else { return }
        if let state { room?.state = state }
        room?.positionMs = ms
        room?.at = ServerTime(ms: clock.now(local))
        say(message(ms))
        tick()
    }
    private func place(_ ms: Double) {
        player?.place(Int(ms.rounded()), quiet: true)
        keeper.moved(local)
    }

    private var settled: Bool {
        guard let player, player.phase == .ready, let s = player.session, let room else { return false }
        return s.episode?.id == room.episode?.id
    }

    private func pulse() {
        tick()
        tellReady()
        guard socket != nil else { return }
        if local - heard > Self.deadMs { lost() } else if local - pinged >= Self.pingMs { ping() }
    }

    private func tick() {
        guard let r = room, let p = player else { return }
        guard settled else {
            jumps.reset()
            // Серию сменили, пока открывалась прежняя
            if p.phase == .ready, let e = r.episode { p.follow(e) }
            return
        }
        let now = local
        if leading {
            // Комната только что создана: приводим её к своему месту
            guard linked else { return }
            leading = false
            let mine = p.seeking ? Double(p.positionMs) : p.exactMs
            command(nil, mine) { .seek($0) }
            command(.playing, mine) { .play($0) }
            if let id = p.audioId { voice(id) }
            if Double(p.rate) != r.speed { setRate(Double(p.rate)) }
            return
        }
        tune(r, p)
        guard !p.seeking else { jumps.reset(); return }
        let mine = p.exactMs
        if outside(p, r, mine, now) { return }

        // Дальше просим сами: прежние просьбы человека комната уже знает
        if r.state == .playing, !p.halted { p.agree() }

        let want = position
        // Последние полсекунды плеер не перематывает: там серия уже кончилась
        let last = p.durationMs > 0 ? Double(p.durationMs - 500) : .infinity
        if r.state == .paused {
            p.halt()
            if abs(mine - min(want, last)) > 120 { place(min(want, last)) }
            return
        }
        if p.atEnd || want >= last { return }
        if p.halted { p.run(); return }
        guard p.running, clock.known else { return }
        // Телевизор по AirPlay отвечает с задержкой и скорости не слушается: дёргать его ради долей секунды незачем
        if p.externalPlayback, abs(mine - want) < 2000 { return }
        drift = mine - want
        let step = keeper.next((mine - want) / r.speed, now)
        if let seek = step.seek { p.place(Int((want + seek * r.speed).rounded()), quiet: true) }
        p.chase(Float(step.rate))
        #if DEBUG
        if UserDefaults.standard.bool(forKey: "roomLog") { NSLog("room %.0f ms, rate %.3f, at %.1f of %.1f%@", mine - want, step.rate, mine, now, step.seek == nil ? "" : ", seek") }
        #endif
    }

    /// Паузу, пуск и перемотку нажали мимо нас: наушники, «картинка в картинке», пульт Apple TV.
    private func outside(_ p: PlayerModel, _ r: Room, _ mine: Double, _ now: Double) -> Bool {
        // Своё действие плеер выполняет не мгновенно
        guard now - p.askedAt > 700 else { jumps.reset(); return false }
        if jumps.jumped(mine, now, playing: p.running, rate: r.speed) {
            keeper.moved(now)
            command(nil, mine) { .seek($0) }
            return true
        }
        if p.asked, p.halted, !p.atEnd, r.state == .playing { p.agree(); pause(); return true }
        if !p.asked, !p.halted, r.state == .paused { p.agree(); play(); return true }
        return false
    }

    // MARK: Готовность

    private func tellReady() {
        guard linked else { return }
        let ready = settled && player?.canRun == true
        guard ready != told else { doubtSince = nil; return }
        if !ready, told == true {
            let since = doubtSince ?? local
            doubtSince = since
            if local - since < Self.notReadyMs { return }
        }
        doubtSince = nil
        told = ready
        say(.ready(ready))
    }
}
