import Foundation

// Плагины глазами человека: пункты меню, страницы из готовых блоков, свои аккаунты. Контракт — apps/web/app/api/types.ts.

enum PluginValue: Codable, Hashable, Sendable {
    case text(String), number(Double), flag(Bool), list([String])

    init(from decoder: any Decoder) throws {
        let c = try decoder.singleValueContainer()
        if let b = try? c.decode(Bool.self) { self = .flag(b) } else if let n = try? c.decode(Double.self) { self = .number(n) } else if let l = try? c.decode([String].self) { self = .list(l) } else { self = .text(try c.decode(String.self)) }
    }
    func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .text(let s): try c.encode(s)
        case .number(let n): try c.encode(n)
        case .flag(let b): try c.encode(b)
        case .list(let l): try c.encode(l)
        }
    }
    /// Как значение стоит в поле: число — текстом, список — строками
    var shown: String {
        switch self {
        case .text(let s): s
        case .number(let n): n == n.rounded() && abs(n) < 1e15 ? String(Int(n)) : String(n)
        case .flag(let b): b ? "true" : "false"
        case .list(let l): l.joined(separator: "\n")
        }
    }
    var json: JSONBody.Value {
        switch self {
        case .text(let s): .string(s)
        case .number(let n): .double(n)
        case .flag(let b): .bool(b)
        case .list(let l): .strings(l)
        }
    }
}

struct PluginSetting: Decodable, Hashable, Sendable, Identifiable {
    struct Option: Decodable, Hashable, Sendable { var value: String; var label: String }
    struct When: Decodable, Hashable, Sendable { var key: String; var `is`: PluginValue }
    var key: String
    var label: String
    /// Незнакомый вид поля показываем строкой
    var kind: String
    var note: String?
    var options: [Option]?
    var `default`: PluginValue?
    var required: Bool?
    var min: Double?
    var max: Double?
    var many: Bool?
    var when: When?
    var id: String { key }
}

/// Поля формы и то, что из них уйдёт на сервер.
struct PluginForm: Equatable {
    private(set) var fields: [PluginSetting]
    private var was: [String: PluginValue] = [:]
    var values: [String: PluginValue] = [:]

    init(_ fields: [PluginSetting], saved: [String: PluginValue] = [:]) {
        self.fields = fields
        for f in fields {
            values[f.key] = switch f.kind {
            case "switch": saved[f.key] ?? f.default ?? .flag(false)
            case "choice": saved[f.key] ?? f.default ?? (f.many == true ? .list([]) : .text(""))
            // Сохранённый секрет сервер не отдаёт; у остальных значение по умолчанию — подсказка в пустом поле
            case "secret": .text("")
            default: .text(saved[f.key]?.shown ?? "")
            }
        }
        was = values
    }

    /// Поля, которые сейчас уместны: условие смотрит на выбранное в форме
    var shown: [PluginSetting] {
        fields.filter { f in
            guard let w = f.when, let other = fields.first(where: { $0.key == w.key }), let now = values[w.key] else { return true }
            let used = now.shown.trimmingCharacters(in: .whitespaces).isEmpty ? other.default ?? now : now
            return used.shown == w.is.shown
        }
    }
    /// Первое, что мешает отправить; `kept` — секреты, которые уже сохранены
    func issue(_ f: PluginSetting, kept: [String] = []) -> String? {
        let text = values[f.key]?.shown.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if text.isEmpty { return f.required == true && f.default == nil && !kept.contains(f.key) ? L("Заполните поле") : nil }
        guard f.kind == "number" else { return nil }
        guard let n = Self.number(text) else { return L("Здесь нужно число") }
        if let lo = f.min, n < lo { return L("Не меньше \(PluginValue.number(lo).shown)") }
        if let hi = f.max, n > hi { return L("Не больше \(PluginValue.number(hi).shown)") }
        return nil
    }
    /// «2,5» пишут не реже, чем «2.5»
    private static func number(_ s: String) -> Double? { Double(s.replacingOccurrences(of: ",", with: ".")) }
    private func sent(_ f: PluginSetting) -> PluginValue {
        let v = values[f.key] ?? .text("")
        let text = v.shown.trimmingCharacters(in: .whitespacesAndNewlines)
        switch f.kind {
        case "number": return Self.number(text).map { .number($0) } ?? .text("")
        case "list" where !text.isEmpty: return .list(text.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty })
        case "switch", "choice": return v
        default: return .text(text)
        }
    }
    /// Вся форма: так её ждёт страница плагина
    var all: [String: JSONBody.Value] { Dictionary(uniqueKeysWithValues: shown.map { ($0.key, sent($0).json) }) }
    /// Только изменённое: пустая строка убирает сохранённое
    var changes: [String: JSONBody.Value] {
        Dictionary(uniqueKeysWithValues: shown.filter { values[$0.key] != was[$0.key] }.map { ($0.key, sent($0).json) })
    }
}

// MARK: Меню

struct PluginAction: Decodable, Hashable, Sendable, Identifiable {
    var pluginId: String
    var plugin: String
    var key: String
    var label: String
    var icon: String?
    var confirm: String?
    var id: String { "\(pluginId)/\(key)" }
    var symbol: String { Self.symbol(icon) }
    static func symbol(_ name: String?) -> String {
        switch name {
        case "refresh": "arrow.clockwise"
        case "link": "arrow.up.right"
        case "download": "arrow.down.circle"
        case "star": "star"
        case "bell": "bell"
        case "trash": "trash"
        default: "puzzlepiece.extension"
        }
    }
}
struct PluginDone: Decodable, Sendable { var message: String?; var link: String?; var refresh: Bool? }

// MARK: Страницы

struct PluginDoor: Decodable, Hashable, Sendable, Identifiable {
    var pluginId: String
    var plugin: String
    var title: String
    var icon: String?
    var audience: String
    var id: String { pluginId }
}
struct PluginPage: Decodable, Sendable {
    var title: String
    var blocks: [PluginBlock]
    var message: String?
    var refreshMs: Int?
}
struct PluginSection: Decodable, Sendable, Identifiable {
    var pluginId: String
    var plugin: String
    var icon: String?
    var title: String
    var blocks: [PluginBlock]
    var id: String { pluginId }
}

struct PluginStat: Decodable, Hashable, Sendable { var label: String; var value: String; var note: String? }
struct PluginPress: Decodable, Hashable, Sendable { var label: String; var path: String; var icon: String?; var confirm: String? }
struct PluginLine: Decodable, Hashable, Sendable {
    var title: String
    var note: String?
    /// Место внутри страницы плагина
    var path: String?
    /// Или ссылка наружу
    var link: String?
    var buttons: [PluginPress]?
}
struct PluginTab: Decodable, Hashable, Sendable { var title: String; var path: String }
struct PluginPoint: Decodable, Hashable, Sendable { var label: String; var value: Double }

/// Из чего собрана страница. Чего приложение ещё не знает, того на странице просто нет.
enum PluginBlock: Decodable, Sendable {
    case heading(String)
    case text(String)
    case divider
    case stats([PluginStat])
    case table(columns: [String], rows: [[String]])
    case list([PluginLine])
    case cards(title: String?, [TitleCard])
    case form(path: String, fields: [PluginSetting], submit: String)
    case button(PluginPress)
    case chart(title: String, unit: String?, [PluginPoint])
    case image(url: String, note: String?)
    case progress(label: String, value: Double, max: Double, note: String?)
    case tabs([PluginTab], current: String)
    case search(path: String, value: String, label: String?)
    case pager(path: String, page: Int, pages: Int, q: String)
    case unknown

    private enum Key: CodingKey { case kind, text, items, columns, rows, title, path, fields, submit, label, confirm, unit, points, url, note, value, max, current, page, pages, q }
    init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        self = (try? Self.known(c)) ?? .unknown
    }
    private static func known(_ c: KeyedDecodingContainer<Key>) throws -> Self {
        func text(_ k: Key) throws -> String { try c.decode(String.self, forKey: k) }
        func maybe(_ k: Key) throws -> String? { try c.decodeIfPresent(String.self, forKey: k) }
        switch try text(.kind) {
        case "heading": return .heading(try text(.text))
        case "text": return .text(try text(.text))
        case "divider": return .divider
        case "stats": return .stats(try c.decode([PluginStat].self, forKey: .items))
        case "table": return .table(columns: try c.decode([String].self, forKey: .columns), rows: try c.decode([[String]].self, forKey: .rows))
        case "list": return .list(try c.decode([PluginLine].self, forKey: .items))
        case "cards": return .cards(title: try maybe(.title), try c.decode([TitleCard].self, forKey: .items))
        case "form": return .form(path: try text(.path), fields: try c.decode([PluginSetting].self, forKey: .fields), submit: try text(.submit))
        case "button": return .button(PluginPress(label: try text(.label), path: try text(.path), confirm: try maybe(.confirm)))
        case "chart": return .chart(title: try text(.title), unit: try maybe(.unit), try c.decode([PluginPoint].self, forKey: .points))
        case "image": return .image(url: try text(.url), note: try maybe(.note))
        case "progress": return .progress(label: try text(.label), value: try c.decode(Double.self, forKey: .value), max: try c.decode(Double.self, forKey: .max), note: try maybe(.note))
        case "tabs": return .tabs(try c.decode([PluginTab].self, forKey: .items), current: try text(.current))
        case "search": return .search(path: try text(.path), value: try maybe(.value) ?? "", label: try maybe(.label))
        case "pager": return .pager(path: try text(.path), page: try c.decode(Int.self, forKey: .page), pages: try c.decode(Int.self, forKey: .pages), q: try maybe(.q) ?? "")
        default: return .unknown
        }
    }
}

/// Место внутри страницы: путь, что ищут, какая по счёту страница.
struct PluginPlace: Hashable, Sendable {
    var path = ""
    var q: String?
    var page: Int?
}

// MARK: Свои аккаунты

struct PluginLogin: Decodable, Hashable, Sendable {
    var kind: String
    var label: String?
    var note: String?
    var hosts: [String]?
    /// Способы, которые приложение умеет показать
    static let known = ["password", "cookie", "token", "oauth"]
}
struct PluginSignIn: Decodable, Hashable, Sendable {
    var ways: [PluginLogin]
    var shown: [PluginLogin] { ways.filter { PluginLogin.known.contains($0.kind) } }
}
struct PluginAccount: Decodable, Hashable, Sendable {
    var way: String?
    var login: String?
    var userAgent: String?
    /// none, connected, login
    var state: String
    var error: String?
    var endsAt: Date?
}
struct MyPlugin: Decodable, Hashable, Sendable, Identifiable {
    enum Mood { case none, connected, login, soon, shared, free, off }
    var id: String
    var key: String?
    /// Свой: человек поставил его сам, и работает он только у него. Сервер постарше ни о своих, ни о версиях не знает
    var own: Bool?
    var enabled: Bool?
    var version: String?
    /// Версия новее из каталога: её человек ставит сам
    var update: String?
    /// Свой плагин ходит через общего домашнего агента; commonAgent — такой есть и на связи
    var viaAgent: Bool?
    var commonAgent: Bool?
    /// Без своего входа или настроек у человека не заработает
    var needsAccount: Bool?
    var name: String
    var icon: String?
    var site: String?
    var hosts: [String]
    var settings: [PluginSetting]
    var values: [String: PluginValue]
    var hasSecrets: [String]
    var signIn: PluginSignIn?
    var noOauth: Bool?
    var account: PluginAccount
    var shared: Bool
    /// Рассказывать ли о просмотре; nil — плагин не просит
    var watching: Bool?
    var ownAgent: Bool
    var hasAgent: Bool

    func mood(_ now: Date = .now) -> Mood {
        switch account.state {
        case _ where enabled == false: .off
        case "login": .login
        // За три дня до конца уже пора предупредить
        case "connected": account.endsAt.map { $0.timeIntervalSince(now) < 3 * 86400 } == true ? .soon : .connected
        // Вводить нечего — и подключать нечего
        default: own == true ? needsAccount == true ? .none : .free : shared ? .shared : .none
        }
    }
    /// Есть ли человеку что заполнить
    var asks: Bool { signIn?.shown.isEmpty == false || !settings.isEmpty }
}

// MARK: Каталог

struct MyCatalog: Decodable, Sendable {
    struct Item: Decodable, Hashable, Sendable, Identifiable {
        var key: String
        var name: String
        var description: String
        var version: String
        var icon: String?
        var provides: [String]?
        /// Какая версия стоит у самого человека
        var installed: String?
        /// Такой же уже работает для всех
        var common: Bool?
        var id: String { key }
        var newer: Bool { installed != nil && installed != version }
        var can: String { (provides ?? []).compactMap(Self.word).joined(separator: ", ") }
        private static func word(_ s: String) -> String? {
            switch s {
            case "indexer": L("раздачи")
            case "subtitles": L("субтитры")
            case "shelves": L("полки")
            case "actions": L("пункты в\u{00A0}меню")
            case "pages": L("своя страница")
            case "watching": L("отметки о\u{00A0}просмотре")
            case "section": L("блок у\u{00A0}фильма")
            case "metadata": L("описания")
            default: nil
            }
        }
    }
    var allowed: Bool
    var plugins: [Item]
}
/// Плагин перед установкой: сервер уже проверил файл и говорит, куда он ходит и что читает.
struct PluginOffer: Decodable, Hashable, Sendable {
    var token: String
    var name: String
    var hosts: [String]?
    var access: [String]?
    var replaces: String?
    var newHosts: [String]?
    var newAccess: [String]?
    /// При обновлении спрашиваем, только если он захотел большего
    var asks: Bool { replaces == nil || newHosts?.isEmpty == false || newAccess?.isEmpty == false }
    var rights: String {
        let update = replaces != nil, sites = (update ? newHosts : hosts) ?? [], reads = (update ? newAccess : access) ?? []
        let names = sites.prefix(4).map { $0.replacing("*.", with: "") }.reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }.joined(separator: ", ")
        let where_ = sites.isEmpty ? update ? nil : L("В\u{00A0}интернет не\u{00A0}ходит.") : update ? L("Теперь будет ходить и\u{00A0}на\u{00A0}\(names).") : sites.count > 4 ? L("Ходит на\u{00A0}\(names) и\u{00A0}ещё \(sites.count - 4).") : L("Ходит на\u{00A0}\(names).")
        return [where_, reads.contains("titles") ? L("Видит названия из\u{00A0}каталога сервера.") : nil, update ? nil : L("Работать будет только у\u{00A0}вас.")].compactMap(\.self).joined(separator: "\n")
    }
}
struct PluginOAuthStart: Decodable, Sendable {
    var state: String
    var url: String
    var userCode: String?
    var urlComplete: String?
    var intervalMs: Int?
}
