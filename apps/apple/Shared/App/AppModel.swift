import Foundation
import Observation

/// Маршрут внутри раздела.
enum Route: Hashable, Sendable {
    case title(String, card: TitleCard? = nil)
    /// Тайтл, которого на сервере нет; releases — сразу открыть раздачи
    case missing(DiscoverItem, releases: Bool = false)
    case explore(String, title: String, scope: Scope)
    case person(String, name: String)
    case list(title: String, query: String)
    case settings
    case part(SettingsPart)
    case blocked
    case problem
    case studios
    /// Своя полка целиком и все свои полки
    case own(OwnShelf)
    #if !os(tvOS)
    case shelves
    #endif
    case collection(String, title: String)
    case saga(String, name: String)
    case requests
    case notices
    case friends
    case friend(String, name: String)
    /// Страница плагина; path — место внутри неё
    case plugin(String, title: String, path: String)
    /// Свои аккаунты на сайтах плагинов и один из них
    case plugins
    case account(String, name: String)
    /// Каталог, откуда человек ставит плагины себе
    case pluginCatalog
    case computers
    #if !os(tvOS)
    case push
    case downloads
    /// Импорт и экспорт просмотренного
    case lists
    #endif
    #if os(macOS)
    case agent
    #endif

    /// Вид экрана без номеров и названий: для сообщения о проблеме
    var kind: String {
        if case .part(let p) = self { return "settings-" + Trail.word("\(p)") }
        return Trail.word(Mirror(reflecting: self).children.first?.label ?? "\(self)")
    }
}

/// Состояние приложения: сервер, вход, человек, что сейчас играет.
@MainActor @Observable
final class AppModel {
    enum Phase: Equatable {
        case launching
        case server(error: String?)
        case login(AuthMethods, error: String?)
        case waiting(Me)
        case offline(String)
        case ready(Me)
    }

    private(set) var phase: Phase = .launching
    private(set) var api: APIClient?
    private(set) var player: PlayerModel?
    /// Плеер свёрнут в «картинку в картинке»: звук идёт, экран закрыт
    var playerVisible = false
    /// Растёт, когда просмотр или отметки изменили главную и страницы тайтлов
    private(set) var revision = 0
    private(set) var toast: Toast?
    /// Язык приложения. Сменился — всё на экране строится заново
    private(set) var lang = Lang.now.code
    func speak(_ code: String?) {
        Lang.chosen = code
        settle()
    }
    private func settle(_ server: String? = nil) {
        Lang.server(server)
        guard lang != Lang.now.code else { return }
        lang = Lang.now.code
        revision += 1
    }
    let inbox = Inbox()
    #if !os(tvOS)
    let push = DevicePush()
    let downloads = Downloads()
    #endif
    /// Куда ведёт нажатое уведомление; забирает главная
    var jump: Route?
    let shelves = OwnShelves()
    #if os(macOS)
    let agent: AgentModel
    /// Личный: ходит только за хозяина этого входа. Живёт рядом с общим
    let ownAgent: AgentModel
    var agents: [AgentModel] { [agent, ownAgent] }
    /// Агент DalyHub, один на все приложения Daly. Сервер подключён к Хабу — он вместо прежних двух
    let homeAgent: HomeAgent
    #if SELF_UPDATE
    let updates = Updates()
    #endif
    init(agent: AgentModel = AgentModel(), ownAgent: AgentModel = AgentModel(.own), homeAgent: HomeAgent = HomeAgent()) {
        (self.agent, self.ownAgent, self.homeAgent) = (agent, ownAgent, homeAgent)
    }
    #endif
    /// «В подборку»: открыто для этого тайтла
    var collecting: TitleCard?
    /// «Напомнить, что было»: открыто для этого тайтла
    var recalling: RecallAsk?
    /// «Итоги года»: открыты за этот год
    var recapping: RecapAsk?
    /// Посмотрели или закрыли: приглашение уходит с главной сразу, не дожидаясь сервера
    private(set) var recapped: Set<Int> = []
    func seenRecap(_ year: Int) async {
        recapped.insert(year)
        // Не дошло — сервер позовёт ещё раз, говорить об этом незачем
        do { try await api?.call("PUT", "/api/recap/\(year)/seen") } catch APIError.unauthorized { handle(APIError.unauthorized) } catch {}
    }
    /// Только что досмотренный тайтл: его страница один раз спросит, понравилось ли
    var finished: String?
    /// «Посоветовать другу»: открыто для этого тайтла
    var advising: TitleCard?
    /// «Без спойлеров»: серии, которые человек открыл сам. До перезапуска
    var revealed: Set<String> = []

    struct Toast: Equatable, Identifiable { let id = UUID(); var text: String }

    static let serverKey = "server"
    private let defaults = UserDefaults.standard
    private var transport: any Transport = NetworkTransport()
    /// Адрес демо-сервера из Info.plist; пустой — кнопки «Попробовать демо» на экране подключения нет
    static let demoServer = (Bundle.main.object(forInfoDictionaryKey: "DCDemoServer") as? String).flatMap { $0.isEmpty ? nil : $0 }

    var me: Me? { if case .ready(let me) = phase { me } else { nil } }
    /// Без сети — те, что были в последний раз
    var settings: UserSettings? {
        #if os(tvOS)
        me?.settings
        #else
        me?.settings ?? downloads.owner?.settings
        #endif
    }
    var serverHost: String {
        guard let b = api?.base, let h = b.host() else { return "" }
        return b.port.map { "\(h):\($0)" } ?? h
    }

    // MARK: Подключение

    func launch() async {
        // На Mac окно открывают снова, а приложение при этом живёт дальше. «Повторить» зовёт сюда же
        switch phase {
        case .launching where api == nil, .offline: break
        default: return
        }
        #if DEBUG
        if let mock = MockTransport.fromArguments() {
            // С экрана подключения: -gate YES
            if defaults.bool(forKey: "gate") { transport = mock; phase = .server(error: nil); return }
            let base = defaults.bool(forKey: "agentHttp") ? URL(string: "http://192.168.1.5:8500")! : MockTransport.base
            return await launch(with: APIClient(base: base, token: "mock", transport: mock))
        }
        if let s = defaults.string(forKey: "debugServer"), let u = URL(string: s) {
            return await launch(with: APIClient(base: u, token: defaults.string(forKey: "debugToken")))
        }
        #endif
        guard let s = defaults.string(forKey: Self.serverKey), let url = URL(string: s) else { phase = .server(error: nil); return }
        api = APIClient(base: url, token: Keychain.read(url.absoluteString))
        attachAgent()
        if api?.token == nil { await showLogin() } else { await loadMe() }
    }
    #if DEBUG
    func launch(with client: APIClient) async {
        api = client
        attachAgent()
        await loadMe()
        openFromArguments()
    }
    #endif
    private func attachAgent() {
        #if os(macOS)
        for a in agents { a.attach(self) }
        homeAgent.attach(self)
        #endif
    }

    func connect(_ input: String) async {
        if let methods = await reach(input) { phase = .login(methods, error: nil) }
    }
    private func reach(_ input: String) async -> AuthMethods? {
        let list = ServerAddress.candidates(input)
        guard !list.isEmpty else { phase = .server(error: L("Похоже, в адресе опечатка")); return nil }
        var last: String?
        for url in list {
            do {
                let client = APIClient(base: url, transport: transport)
                let methods: AuthMethods = try await client.first("/api/auth/methods")
                api = client
                settle(methods.language)
                defaults.set(url.absoluteString, forKey: Self.serverKey)
                return methods
            } catch is CancellationError { return nil } catch APIError.badResponse {
                last = L("По этому адресу отвечает не DalyCinema")
            } catch { last = last ?? error.localizedDescription }
        }
        phase = .server(error: last)
        return nil
    }

    /// Демо с экрана подключения: сервер из Info.plist и сразу гость на нём
    func tryDemo() async {
        guard let server = Self.demoServer, let methods = await reach(server) else { return }
        guard methods.demo == true else { phase = .login(methods, error: nil); return }
        do { try await enter("demo") } catch { phase = .login(methods, error: error.localizedDescription) }
    }
    /// Вход без сайта: гостем (`demo`) или по имени и паролю (`local`)
    func enter(_ way: String, _ who: [String: JSONBody.Value] = [:]) async throws {
        struct Answer: Decodable { var token: String }
        guard let api else { return }
        let body = JSONBody(who.merging(["name": .string(DeviceInfo.name), "platform": .string(Caps.current().platform)]) { $1 })
        let r: Answer = try await api.send("POST", "/api/auth/\(way)", body)
        await signedIn(token: r.token)
    }

    /// Вход с другого устройства человека: подтверждаем им свой, отдельный. Возвращает, что пошло не так
    func enter(_ pass: Pass) async -> String? {
        let client = APIClient(base: pass.server, transport: transport)
        do {
            let methods: AuthMethods = try await client.first("/api/auth/methods")
            let start: DeviceStart = try await client.send("POST", "/api/auth/device/start", JSONBody(["name": .string(DeviceInfo.name), "platform": .string(Caps.current().platform)]))
            do {
                try await APIClient(base: pass.server, token: pass.token, transport: transport).call("POST", "/api/auth/device/\(start.userCode)/approve")
            } catch APIError.unauthorized {
                pass.drop()
                return L("Тот вход уже отозван. Войдите заново.")
            }
            let r: DevicePoll = try await client.send("POST", "/api/auth/device/poll", JSONBody(["deviceCode": .string(start.deviceCode)]))
            guard let token = r.token else { return L("Код устарел. Попробуйте ещё раз") }
            api = client
            settle(methods.language)
            defaults.set(pass.server.absoluteString, forKey: Self.serverKey)
            await signedIn(token: token)
            return nil
        } catch { return error.localizedDescription }
    }
    /// Другим устройствам человека не нужно входить заново
    private func sharePass(_ me: Me) {
        guard me.enters, me.guest != true, let api, let token = api.token, api.transport is NetworkTransport else { return }
        Pass(server: api.base, userId: me.id, name: me.name, token: token).keep()
    }

    func showLogin(error: String? = nil) async {
        guard let api else { phase = .server(error: nil); return }
        do {
            phase = .login(try await APIClient(base: api.base, transport: api.transport).first("/api/auth/methods"), error: error)
        } catch is CancellationError {} catch { phase = .offline(error.localizedDescription) }
    }

    func signedIn(token: String) async {
        guard let base = api?.base else { return }
        Keychain.write(token, base.absoluteString)
        api?.token = token
        attachAgent()
        await loadMe()
    }

    func loadMe() async {
        guard let api else { return }
        #if !os(tvOS)
        downloads.prepare(self)
        // Сеть есть, а сервер молчит: скачанное не ждёт, пока истечёт весь срок
        let hurry = Task {
            try? await Task.sleep(for: .seconds(4))
            if !Task.isCancelled, phase == .launching, downloads.owner != nil { phase = .offline(L("Сервер не отвечает")) }
        }
        defer { hurry.cancel() }
        #endif
        do {
            var me: Me = try await api.first("/api/me")
            // Выбранное без сети новее того, что помнит сервер
            if wishes.busy { me.settings = wishes.hear(me.settings, over: me.settings) ?? settings ?? me.settings }
            self.api?.features = me.features
            settle(me.language)
            phase = me.enters ? .ready(me) : .waiting(me)
            fresh = true
            Crashes.start(self)
            sharePass(me)
            #if os(macOS)
            for a in agents { a.check(me) }
            Task { await homeAgent.check(me) }
            #endif
            #if !os(tvOS)
            downloads.connected(me)
            #endif
            await sendWishes()
        } catch APIError.unauthorized {
            forgetToken()
            await showLogin()
        } catch is CancellationError {} catch { phase = .offline(error.localizedDescription) }
    }

    #if os(macOS)
    /// Окна может не быть, а роль сняли или вход отозвали. Сеть пропала — ничего не меняем.
    func recheck() async {
        guard let api, api.token != nil else { return }
        do {
            let me: Me = try await api.get("/api/me")
            for a in agents { a.check(me) }
            await homeAgent.check(me)
        } catch APIError.unauthorized { handle(APIError.unauthorized) } catch {}
    }
    #endif

    func signOut() async {
        await closePlayer()
        #if os(macOS)
        for a in agents { await a.turnOff() }
        #endif
        try? await api?.call("POST", "/api/auth/logout")
        await leave()
    }
    /// На устройстве не остаётся ни входа, ни скачанного
    private func leave(_ note: String? = nil) async {
        #if !os(tvOS)
        downloads.wipe()
        #endif
        forgetToken()
        await showLogin(error: note)
    }
    func deleteAccount() async {
        await closePlayer()
        do { try await api?.call("DELETE", "/api/me") } catch { return handle(error) }
        await leave(L("Аккаунт удалён вместе со\u{00A0}всеми данными"))
    }

    func changeServer() async {
        await closePlayer()
        #if os(macOS)
        for a in agents { await a.turnOff() }
        #endif
        #if !os(tvOS)
        downloads.wipe()
        #endif
        forgetToken()
        defaults.removeObject(forKey: Self.serverKey)
        api = nil
        phase = .server(error: nil)
    }

    /// Ссылка `dalycinema://…` из другого приложения: место в нашем или приглашение.
    func open(_ url: URL) async {
        // Приложение могло запуститься от этого нажатия
        for _ in 0..<50 where me == nil && (phase == .launching) { try? await Task.sleep(for: .milliseconds(100)) }
        let elsewhere = AppLink.elsewhere(url, base: api?.base)
        if let link = AppLink(url) { return await follow(link, elsewhere) }
        guard me != nil else { return say(L("Войдите, а\u{00A0}потом откройте приглашение ещё раз")) }
        switch Invite.parse(url.absoluteString, base: api?.base) {
        case .room(let id): await join(room: id, elsewhere: elsewhere)
        case .otherServer: say(L("Это приглашение на\u{00A0}другой сервер"))
        case nil: break
        }
    }

    #if os(tvOS)
    /// Верхней полке: куда идти и под кем. Нет связи — остаётся прежнее, вышли — ничего
    func shareDoor() {
        switch phase {
        case .ready:
            guard let api, let token = api.token, api.transport is NetworkTransport else { return }
            TopShelf.Door.keep(TopShelf.Door(server: api.base, token: token, lang: lang))
        case .login, .server: TopShelf.Door.keep(nil)
        default: break
        }
    }
    #endif
    private func follow(_ link: AppLink, _ elsewhere: Bool) async {
        guard me != nil else { return say(L("Войдите, а\u{00A0}потом откройте ссылку ещё раз")) }
        switch link {
        case .play(let id, let episode, let at):
            guard await has(id, elsewhere) else { return }
            play(PlaybackRequest(titleId: id, episodeId: episode), at: at)
        case .title(let id):
            guard await has(id, elsewhere) else { return }
            await closePlayer()
            jump = .title(id)
        case .find(let key):
            await closePlayer()
            guard let api, let d = try? await Explore.fetch(api, .all).spotlight.first(where: { $0.key == key }) else { return }
            jump = d.titleId.map { .title($0) } ?? .missing(d)
        }
    }

    /// Адрес в ссылке не наш: свой сервер под другим именем тайтл знает, чужой — нет
    private func has(_ title: String, _ elsewhere: Bool) async -> Bool {
        guard elsewhere else { return true }
        do { try await api?.call("GET", "/api/titles/\(title)"); return true }
        catch let e as APIError where e.isNotFound { say(L("Эта ссылка на\u{00A0}другой сервер")) } catch { handle(error) }
        return false
    }

    private func forgetToken() {
        #if !os(tvOS)
        push.forget()
        downloads.halt()
        #endif
        if let base = api?.base { Keychain.write(nil, base.absoluteString) }
        // Вышли здесь — этим входом больше никому не войти
        if let token = api?.token { Pass.all().first { $0.token == token }?.drop() }
        api?.token = nil
        api?.features = nil
        (adopted, listed, waits) = ([:], [:], [:])
        rooms = []
        wishes.forget()
        (sending, changed) = (nil, [:])
        (recapping, recapped) = (nil, [])
        inbox.clear()
        shelves.clear()
        #if os(macOS)
        for a in agents { a.forget() }
        homeAgent.forget()
        #endif
    }

    /// 401 посреди работы: вход отозвали на сайте.
    func handle(_ error: any Error) {
        if error is CancellationError { return }
        if let e = error as? APIError, e == .unauthorized {
            forgetToken()
            Task { await closePlayer(); await showLogin(error: L("Вход на этом устройстве отозван")) }
            return
        }
        say(error.localizedDescription)
    }

    func say(_ text: String) {
        let t = Toast(text: text)
        toast = t
        Task {
            try? await Task.sleep(for: .seconds(3.5))
            if toast == t { toast = nil }
        }
    }

    /// Данные поменялись: открытые страницы обновятся
    func touch() { revision += 1 }

    // MARK: Настройки и действия с тайтлами

    /// Выбор виден сразу, на сервер уходят только тронутые поля. Отказ — возвращаем прежнее, нет сети — отправим, когда появится.
    func updateSettings(_ body: JSONBody) async {
        guard let settings else { return }
        let (id, shown) = wishes.put(body, over: settings)
        // Войти ещё не удалось: своё уйдёт следом за входом
        if me == nil { _ = wishes.hold(id) }
        show(shown)
        await sendWishes()
    }
    /// Своё уходит по одному и по порядку. Связи нет — остаётся в очереди и ждёт её.
    func sendWishes() async {
        if let sending { return await sending.value }
        guard let api, me != nil, wishes.busy else { return }
        let mine = Task {
            var ask = false
            while let (id, patch) = wishes.next() {
                var answer: UserSettings?
                var problem: (any Error)?
                do { answer = try await api.send("PATCH", "/api/me/settings", patch) } catch let e as APIError where e.isAway {
                    // Пока ждали, человек мог выйти
                    guard wishes.hold(id) else { return }
                    // Связь, скорее всего, пропала и там: listen() откроет её заново, а перед этим отправит своё
                    link?.close()
                    break
                } catch { problem = error }
                guard let r = wishes.done(id, answer) else { return }
                show(r.shown)
                if let problem { handle(problem) }
                ask = ask || r.ask
            }
            sending = nil
            if ask { await reread() }
        }
        sending = mine
        await mine.value
    }
    @ObservationIgnored private(set) var wishes = SettingsQueue()
    @ObservationIgnored private var sending: Task<Void, Never>?
    /// Открытая связь /api/me/changes
    @ObservationIgnored var link: (any Socket)?
    func hear(_ s: UserSettings) {
        guard let me, let s = wishes.hear(s, over: me.settings) else { return }
        show(s)
    }
    private func show(_ s: UserSettings) {
        guard let was = settings else { return }
        if s != was {
            if var me {
                me.settings = s
                phase = .ready(me)
                #if !os(tvOS)
                downloads.keep(me)
                #endif
            } else {
                #if !os(tvOS)
                if var owner = downloads.owner { owner.settings = s; downloads.keep(owner) }
                #endif
            }
        }
        player?.settingsChanged(from: was)
    }
    /// Сервер ещё раз сказал, кто вошёл и что ему можно.
    func take(_ new: Me) {
        guard let me else { return }
        guard new.enters else { Task { await closePlayer(); await loadMe() }; return }
        api?.features = new.features
        settle(new.language)
        var next = new
        next.settings = me.settings
        if next != me { phase = .ready(next) }
        hear(new.settings)
    }
    /// Связь с сервером только что была: перечитывать нечего
    @ObservationIgnored var fresh = false
    private var changed: [String: Int] = [:]
    private var woke = 0
    /// nil — любого: пока приложения не было на экране, мог поменяться какой угодно
    func touch(title: String?) { if let title { changed[title, default: 0] += 1 } else { woke += 1 } }
    /// Растёт, когда страницу тайтла пора перечитать
    func version(of title: String) -> Int { revision + woke + changed[title, default: 0] }

    /// Возвращает новое состояние; при ошибке — прежнее.
    func setInList(_ id: String, _ on: Bool) async -> Bool {
        do {
            try await api?.call(on ? "PUT" : "DELETE", "/api/titles/\(id)/list")
            listed[id] = on
            say(on ? L("Добавлено в «Мой список»") : L("Убрано из «Моего списка»"))
            revision += 1
            return on
        } catch { handle(error); return !on }
    }
    func rate(_ id: String, _ value: Int) async -> Bool {
        do { try await api?.call("PUT", "/api/titles/\(id)/rating", JSONBody(["value": .int(value)])); rates[id] = value; return true } catch { handle(error); return false }
    }
    /// Поставленные отсюда: карточки на полках о них ещё не знают
    private var rates: [String: Int] = [:]
    func liked(_ id: String?, _ known: Int?) -> Bool { (id.flatMap { rates[$0] } ?? known) == 1 }
    func toggleLike(_ item: GlanceItem, _ now: Bool) async {
        do {
            let id = if let d = item.wide { try await adopt(d) } else { item.card.id }
            if await rate(id, now ? 0 : 1) { say(now ? L("Больше не в понравившихся") : L("Запомнили: вам нравится")) }
        } catch { handle(error) }
    }
    func score(_ id: String, _ n: Int?) async -> Bool {
        do {
            try await api?.call("PUT", "/api/titles/\(id)/score", JSONBody(["score": n.map { .int($0) } ?? .null]))
            let liked = Score.liked(n)
            if liked != 0 { say(liked > 0 ? L("Будем советовать больше похожего") : L("Будем советовать такое реже")) }
            return true
        } catch { handle(error); return false }
    }
    func setWatched(_ id: String, _ on: Bool, season: Int? = nil, episodeId: String? = nil) async {
        var b: [String: JSONBody.Value] = ["watched": .bool(on)]
        if let season { b["season"] = .int(season) }
        if let episodeId { b["episodeId"] = .string(episodeId) }
        do {
            try await api?.call("PUT", "/api/titles/\(id)/watched", JSONBody(b))
            revision += 1
        } catch { handle(error) }
    }
    func hideFromContinue(_ id: String) async {
        do { try await api?.call("DELETE", "/api/continue/\(id)"); revision += 1 } catch { handle(error) }
    }

    // MARK: Всё кино

    /// Заведённые отсюда: ответ витрины о них ещё не знает
    private var adopted: [String: String] = [:]
    private var adopting: [String: Task<String, any Error>] = [:]
    /// В «Моём списке»; о тайтлах витрины сервер этого не говорит
    private var listed: [String: Bool] = [:]
    /// О каких фильмах просили сказать только что
    var waits: [String: Bool] = [:]

    enum Answer: String { case more, less, hide }
    /// Ответ на совет: полки пересчитываются сразу.
    func answer(_ d: DiscoverItem, _ value: Answer) async {
        var b: [String: JSONBody.Value] = ["value": .string(value.rawValue)]
        if let id = titleId(d) { b["titleId"] = .string(id) } else {
            b["external"] = .object(["source": .string(d.provider), "id": .int(d.id), "kind": .string(d.kind.rawValue)])
        }
        do {
            try await api?.call("PUT", "/api/feedback", JSONBody(b))
            let text = switch value { case .more: L("Будем советовать больше похожего"); case .less: L("Будем советовать такое реже"); case .hide: L("Больше не покажем") }
            say(text)
            revision += 1
        } catch let e as APIError where e.isNotFound { say(L("Сервер старше приложения и этого ещё не умеет")) } catch { handle(error) }
    }

    func titleId(_ d: DiscoverItem) -> String? { d.titleId ?? adopted[d.key] }
    func inList(_ d: DiscoverItem) -> Bool { titleId(d).flatMap { listed[$0] } ?? false }
    func inList(_ c: TitleCard) -> Bool { listed[c.id] ?? c.inList }

    /// Заводит тайтл с описанием и сезонами. Идёт несколько секунд и не прерывается, если со страницы ушли.
    func adopt(_ d: DiscoverItem) async throws -> String {
        if let id = titleId(d) { return id }
        guard let api else { throw CancellationError() }
        let task = adopting[d.key] ?? Task {
            defer { adopting[d.key] = nil }
            let t: DiscoveredTitle = try await api.send("POST", "/api/discover", JSONBody([
                "provider": .string(d.provider), "id": .int(d.id), "kind": .string(d.kind.rawValue), "anime": .bool(d.anime),
            ]), timeout: APIClient.patient)
            adopted[d.key] = t.id
            return t.id
        }
        adopting[d.key] = task
        return try await task.value
    }
    func toggleList(_ d: DiscoverItem) async {
        do { _ = await setInList(try await adopt(d), !inList(d)) } catch { handle(error) }
    }

    // MARK: Плеер

    /// at — с этого места, а не с того, что помнит сервер
    func play(_ request: PlaybackRequest, at: Int? = nil, room: (id: String, mine: Bool)? = nil) {
        guard let api else { return }
        let old = player
        let p = PlayerModel(api: api, request: request)
        p.app = self
        player = p
        Trail.screen("player")
        playerVisible = true
        Task { await old?.close(); await p.start(room: room, at: at) }
    }
    func play(_ t: PlayTarget) { play(PlaybackRequest(titleId: t.titleId, episodeId: t.episodeId)) }

    /// Адрес из уведомления — страница сайта: тайтлы, заявки и друзья есть и здесь. nil — открыто без экрана или только на сайте.
    func route(_ href: String, _ kind: NoticeKind) -> Route? {
        if href.hasPrefix("/requests"), me?.usesRequests == true { return .requests }
        if href.hasPrefix("/title/") { return .title(String(href.dropFirst(7).prefix { $0 != "?" && $0 != "/" })) }
        if href.hasPrefix("/friends") { return .friends }
        if href == "/settings/plugins" { return .plugins }
        if href.hasPrefix("/plugin/") { return .plugin(String(href.dropFirst(8).prefix { $0 != "?" && $0 != "/" }), title: "", path: "") }
        if kind == .invite, let id = URLComponents(string: href)?.queryItems?.first(where: { $0.name == "room" })?.value { Task { await join(room: id) } }
        return nil
    }

    // MARK: Смотреть вместе

    /// Открытые сейчас комнаты: их видит каждый, кому доступен тайтл
    private(set) var rooms: [Room] = []
    func refreshRooms() async {
        guard let api, me != nil else { return }
        // Без комнат тоже можно: о сбое молчим
        if let r: [Room] = try? await api.get("/api/rooms"), r != rooms { rooms = r }
    }

    /// Открывает комнату и входит в неё: место в ней наше.
    func openRoom(_ titleId: String, episode: String?) async {
        do {
            let r: Room? = try await api?.send("POST", "/api/rooms", JSONBody(["titleId": .string(titleId)].merging(episode.map { ["episodeId": .string($0)] } ?? [:]) { $1 }))
            if let r { enter(r, mine: true) }
        } catch { handle(error) }
    }
    func join(room id: String, elsewhere: Bool = false) async {
        // Уже там
        if let p = player, p.together?.id == id { playerVisible = true; return }
        do {
            let r: Room? = try await api?.get("/api/rooms/\(id)")
            if let r { enter(r, mine: false) }
        } catch let e as APIError where e.isNotFound { say(elsewhere ? L("Это приглашение на\u{00A0}другой сервер") : L("Комната закрыта")) } catch { handle(error) }
    }
    private func enter(_ r: Room, mine: Bool) { play(PlaybackRequest(titleId: r.title.id, episodeId: r.episode?.id), room: (r.id, mine)) }

    func closePlayer() async {
        guard let p = player else { return }
        playerVisible = false
        player = nil
        if p.over { finished = p.session?.title.id }
        await p.close()
        #if !os(tvOS)
        await downloads.closed()
        #endif
        revision += 1
    }

    #if DEBUG
    private(set) var debugRoute: Route?
    private(set) var debugTab: String?
    /// Для снимков: `-open title:saito`, `-open play:saito`, `-open explore:trending`, `-tab search`
    private func openFromArguments() {
        debugTab = defaults.string(forKey: "tab")
        guard let s = defaults.string(forKey: "open") else { return }
        let p = s.split(separator: ":", maxSplits: 1).map(String.init)
        guard p.count == 2 else { return }
        switch p[0] {
        case "title": debugRoute = .title(p[1])
        case "person": debugRoute = .person(p[1], name: "")
        case "explore": debugRoute = .explore(p[1], title: "", scope: .all)
        case "collection": debugRoute = .collection(p[1], title: "")
        case "saga": debugRoute = .saga(p[1], name: "")
        case "recap": recapping = Int(p[1]).map { RecapAsk(year: $0) }
        #if os(macOS)
        case "screen" where p[1] == "agent": debugRoute = .agent
        #endif
        #if !os(tvOS)
        case "screen" where p[1] == "push": debugRoute = .push
        case "screen" where p[1] == "downloads": debugRoute = .downloads
        case "screen" where p[1] == "lists": debugRoute = .lists
        #endif
        case "plugin": debugRoute = .plugin(p[1], title: "", path: "")
        case "account": debugRoute = .account(p[1], name: "")
        case "friend": debugRoute = .friend(p[1], name: "")
        #if !os(tvOS)
        case "screen" where p[1] == "shelves": debugRoute = .shelves
        #endif
        case "screen" where p[1] == "settings": debugRoute = .settings
        case "settings": debugRoute = ["watching": .part(.watching), "sound": .part(.sound), "devices": .part(.devices), "account": .part(.account), "blocked": .blocked, "problem": .problem][p[1]]
        case "screen": debugRoute = p[1] == "studios" ? .studios : p[1] == "plugins" ? .plugins : p[1] == "plugin-catalog" ? .pluginCatalog : p[1] == "requests" ? .requests : p[1] == "friends" ? .friends : p[1] == "computers" ? .computers : .notices
        case "join": Task { await join(room: p[1]) }
        case "room":
            let e = p[1].split(separator: "/").map(String.init)
            Task { await openRoom(e[0], episode: e.count > 1 ? e[1] : nil) }
        case "play":
            let e = p[1].split(separator: "/").map(String.init)
            play(PlaybackRequest(titleId: e[0], episodeId: e.count > 1 ? e[1] : nil))
        default: break
        }
    }
    #endif
}

/// Уведомления и заявки, которые ждут решения: числа у колокольчика и в меню.
@MainActor @Observable
final class Inbox {
    private(set) var unread = 0
    private(set) var pending = 0
    private(set) var items: [Notice]?
    private(set) var error: String?

    func clear() { (unread, pending, items, error) = (0, 0, nil, nil) }

    func refresh(_ app: AppModel) async {
        guard let api = app.api, let me = app.me else { return }
        do {
            let r: NoticeList = try await api.get("/api/notifications")
            // Модуль выключили, а новости о прежнем остались. Место на диске касается любого сервера
            let shown = r.items.filter { n in
                switch n.kind {
                case .request, .approved, .declined: me.has(\.requests)
                case .problem: me.has(\.downloads) || n.href == "/admin/system" || n.href == "/settings/plugins"
                default: true
                }
            }
            (unread, items, error) = (shown.count == r.items.count ? r.unread : shown.count { !$0.read }, shown, nil)
        } catch is CancellationError {} catch let e as APIError where e.isNotFound {
            // Старый сервер уведомлений не шлёт
            items = []
        } catch { self.error = error.localizedDescription }
        // Число у меню необязательно
        guard me.canApprove, let r: [TitleRequest] = try? await api.get("/api/requests", ["state": "pending"]) else { return }
        pending = r.count
    }
    /// Без списка — прочитано всё. Видно сразу, а при сбое возвращается как было.
    func read(_ app: AppModel, _ ids: [String]? = nil) async {
        let was = (items, unread)
        let fresh = { (n: Notice) in !n.read && (ids?.contains(n.id) ?? true) }
        let n = items?.filter(fresh).count ?? 0
        if ids != nil, n == 0 { return }
        items = items?.map { var x = $0; if fresh($0) { x.read = true }; return x }
        unread = ids == nil ? 0 : max(0, unread - n)
        do { try await app.api?.call("POST", "/api/notifications/read", JSONBody(ids.map { ["ids": .strings($0)] } ?? [:])) } catch {
            (items, unread) = was
            app.handle(error)
        }
    }
}

/// Загрузка одного ответа с состояниями «ждём / есть / ошибка».
@MainActor @Observable
final class Loader<T: Sendable> {
    private(set) var value: T?
    private(set) var error: String?
    private(set) var loading = false
    var settled: Bool { value != nil || error != nil }

    func load(_ app: AppModel, _ work: @Sendable (APIClient) async throws -> T) async {
        guard let api = app.api else { return }
        // Повтор после ошибки: видно, что снова ждём
        if value == nil { error = nil }
        loading = true
        defer { loading = false }
        do {
            let v = try await work(api)
            try Task.checkCancellation()
            value = v
            error = nil
        } catch is CancellationError {} catch APIError.unauthorized { app.handle(APIError.unauthorized) } catch {
            // Старое содержимое полезнее экрана ошибки
            if value == nil { self.error = error.localizedDescription } else { app.say(error.localizedDescription) }
        }
    }
    func mutate(_ f: (inout T) -> Void) { if var v = value { f(&v); value = v } }
}
