import Foundation

/// Свои перемены настроек в пути. Видны сразу, на сервер уходят по одной, отказ откатывает только своё, а без сети они ждут связи.
/// Правила — docs/decisions.md, «Настройки общие для всех устройств».
struct SettingsQueue {
    /// Что подтвердил сервер
    private var known: UserSettings?
    private var waiting: [(id: Int, patch: JSONBody)] = []
    private(set) var last = 0
    /// Пришло с другого устройства, пока наше было в пути
    private var missed: UserSettings?
    /// Связи нет: своё ждёт её
    private(set) var held = false
    var busy: Bool { !waiting.isEmpty }

    /// Что показывать после выбора человека.
    mutating func put(_ patch: JSONBody, over now: UserSettings) -> (id: Int, shown: UserSettings) {
        if !busy { known = now }
        // Прежнее значение того же поля уже не нужно, если ещё не ушло
        let sent = held ? 0 : 1
        waiting = waiting.enumerated().filter { i, w in i < sent || !patch.covers(w.patch) }.map(\.element)
        last += 1
        waiting.append((last, patch))
        return (last, now.changed(by: patch))
    }
    /// Что отправить следующим.
    mutating func next() -> (id: Int, patch: JSONBody)? {
        held = false
        return waiting.first
    }
    /// До сервера не достучались: всё остаётся в очереди. false — перемена уже ничья: человек вышел.
    mutating func hold(_ id: Int) -> Bool {
        guard waiting.contains(where: { $0.id == id }) else { return false }
        held = true
        return true
    }
    /// Человек вышел. Счёт идёт дальше: ответ на прежнее не примем за ответ на новое.
    mutating func forget() {
        let n = last
        self = Self()
        last = n
    }
    /// Ответ сервера; nil — отказ. `ask` — чужое пришло не в свой черёд, и лучше спросить сервер ещё раз.
    mutating func done(_ id: Int, _ answer: UserSettings?) -> (shown: UserSettings, ask: Bool)? {
        guard let i = waiting.firstIndex(where: { $0.id == id }), let was = known else { return nil }
        let patch = waiting.remove(at: i).patch
        // Старый сервер о новой настройке молчит: держим её сами
        let now = answer.map { $0.over(was.changed(by: patch)) } ?? was
        known = now
        let ask = !busy && missed.map { $0.over(now) != now } == true
        if !busy { missed = nil }
        return (over(now), ask)
    }
    /// Настройки целиком: перемена с другого устройства. nil — своё ещё в пути, и оно новее. Ждёт связи — ложится поверх.
    mutating func hear(_ s: UserSettings, over now: UserSettings) -> UserSettings? {
        if busy, !held { missed = s; return nil }
        let all = s.over(busy ? known ?? now : now)
        (known, missed) = (all, nil)
        return over(all)
    }
    private func over(_ s: UserSettings) -> UserSettings { waiting.reduce(s) { $0.changed(by: $1.patch) } }
}

extension JSONBody {
    /// Всё, что тронуто там, тронуто и здесь
    func covers(_ other: JSONBody) -> Bool {
        other.fields.allSatisfy { k, v in
            switch (fields[k], v) {
            case (nil, _): false
            case (.object(let mine)?, .object(let theirs)): JSONBody(mine).covers(JSONBody(theirs))
            case (.object?, _): false
            default: true
            }
        }
    }
}

extension UserSettings {
    /// То же с поправкой: вложенное сливается по полям, как на сервере.
    func changed(by patch: JSONBody) -> Self {
        guard let mine = try? JSONSerialization.jsonObject(with: JSONEncoder().encode(self)) as? [String: Any],
              let new = try? JSONSerialization.jsonObject(with: JSONEncoder().encode(patch)) as? [String: Any],
              let data = try? JSONSerialization.data(withJSONObject: Self.merge(mine, new)) else { return self }
        return (try? JSONDecoder().decode(Self.self, from: data)) ?? self
    }
    private static func merge(_ a: [String: Any], _ b: [String: Any]) -> [String: Any] {
        a.merging(b) { old, new in if let o = old as? [String: Any], let n = new as? [String: Any] { merge(o, n) } else { new } }
    }
    /// О чём старый сервер молчит, остаётся прежним
    fileprivate func over(_ was: Self) -> Self {
        var s = self
        s.upscale = upscale ?? was.upscale
        s.together = together ?? was.together
        s.player = player ?? was.player
        return s
    }
}

/// Что говорит сервер по /api/me/changes.
enum AccountHear: Decodable, Equatable, Sendable {
    case settings(UserSettings)
    /// У тайтла поменяли озвучку или другой выбор
    case title(String)
    /// Вход закрыт или прав больше нет
    case access(code: String)
    /// Сервер новее приложения
    case unknown

    private enum Key: CodingKey { case type, settings, titleId, code }
    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        self = switch try c.decode(String.self, forKey: .type) {
        case "settings": .settings(try c.decode(UserSettings.self, forKey: .settings))
        case "title": .title(try c.decode(String.self, forKey: .titleId))
        case "access": .access(code: try c.decodeIfPresent(String.self, forKey: .code) ?? "")
        default: .unknown
        }
    }

    /// Пауза перед новой попыткой связи: 2 с, 6, 18… до десяти минут. Старому серверу стучать чаще незачем
    static func wait(_ fails: Int, old: Bool = false) -> Double { old ? 600 : min(600, 2 * pow(3, Double(max(0, fails)))) }
}
