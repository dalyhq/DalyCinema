#if DEBUG
import Foundation

/// Плагины встроенного сервера: пункты меню, страница со всеми блоками, раздел у фильма и свои аккаунты.
/// Пароль подходит любой; имя `code` просит одноразовый код 123456.
struct MockPlugins {
    struct Fault { var code: String; var message: String; var status = 409 }
    private static let none = ["state": "none"]
    private var films: [String: Any] = none
    private var diary: [String: Any] = none
    private var watching = false
    private var agent = false
    private var values: [String: Any] = [:]
    private var polls = 0
    private var dropped = false
    /// Источник прежнего вида: своей двери на сайт у него нет, вход — это поля
    private var archive: [String: Any] = [:]
    /// Свои плагины человека
    private var taken: [[String: Any]] = [Self.fresh("pl6", "night-shelf")]
    private static var login: [[String: Any]] { [
        ["key": "auth", "label": "Как входить", "kind": "choice", "options": [["value": "password", "label": "Пароль"], ["value": "cookie", "label": "Cookie"]], "default": "password"],
        ["key": "username", "label": "Имя на сайте", "kind": "text", "required": true, "when": ["key": "auth", "is": "password"]],
        ["key": "password", "label": "Пароль", "kind": "secret", "required": true, "when": ["key": "auth", "is": "password"]],
        ["key": "cookie", "label": "Cookie", "kind": "secret", "required": true, "when": ["key": "auth", "is": "cookie"]],
    ] }
    /// Каталог: ключ, имя, описание, что умеет, версия, сайт, есть ли вход
    private static let shelf: [(key: String, name: String, about: String, can: [String], version: String, site: String, login: Bool)] = [
        ("night-shelf", "Ночная полка", "Каждый вечер — новая подборка короткого кино.", ["shelves", "pages"], "1.1.0", "night.example.org", false),
        ("film-loft", "Чердак", "Ищет редкие плёнки и старые дубляжи.", ["indexer"], "2.0.1", "loft.example.org", true),
        ("marks", "Отметки", "Переносит просмотренное в ваш профиль.", ["watching", "section"], "1.3.0", "marks.example.org", true),
        ("archive", "Архив «Плёнка»", "Раздачи из архива любителей плёнки.", ["indexer"], "1.0.0", "plenka.example.org", true),
    ]
    private static func fresh(_ id: String, _ key: String, version: String = "1.0.0") -> [String: Any] {
        let c = shelf.first { $0.key == key }!
        return ["id": id, "key": key, "own": true, "enabled": true, "version": version, "update": version == c.version ? NSNull() as Any : c.version, "viaAgent": false, "commonAgent": true, "name": c.name, "site": c.site, "hosts": [c.site], "provides": c.can, "shared": false,
                "watching": c.can.contains("watching") ? false : NSNull() as Any, "ownAgent": false, "hasAgent": false, "needsAccount": c.login, "settings": c.login ? Self.login : [Any](), "values": [String: Any](), "hasSecrets": [String](), "account": none]
    }
    private static func offer(_ key: String, old: String?) -> [String: Any]? {
        guard let c = shelf.first(where: { $0.key == key }) else { return nil }
        return ["token": key, "key": key, "name": c.name, "version": c.version, "hosts": [c.site], "access": c.can.contains("shelves") ? ["titles"] : [String](), "replaces": old ?? NSNull() as Any, "newHosts": old == nil ? [String]() : ["posters.example.org"], "newAccess": [String]()]
    }
    /// Свои данные вместо входа: без пароля аккаунта нет
    private static func filled(_ p: [String: Any], _ new: [String: Any]) -> Any {
        if new["password"] as? String == "wrong" { return Fault(code: "invalid", message: "Сайт не пустил: имя или пароль не подошли", status: 400) }
        var p = p, values = p["values"] as? [String: Any] ?? [:]
        let secret = (p["hasSecrets"] as? [String] ?? []) + new.keys.filter { ["password", "cookie"].contains($0) }
        values.merge(new.filter { !["password", "cookie"].contains($0.key) }) { $1 }
        (p["values"], p["hasSecrets"], p["account"]) = (values, secret, ["state": secret.isEmpty ? "none" : "connected"])
        return p
    }

    private var mine: [[String: Any]] {
        [["id": "pl3", "name": "Фильмотека", "site": "films.example.org", "hosts": ["films.example.org", "*.films.example.org"], "shared": true, "watching": NSNull(), "ownAgent": agent, "hasAgent": true,
          "settings": [["key": "team", "label": "Любимая студия", "kind": "text", "note": "Её раздачи окажутся выше."]], "values": values, "hasSecrets": [String](), "account": films,
          "signIn": ["for": "any", "ways": [["kind": "password"], ["kind": "cookie", "hosts": ["films.example.org"]], ["kind": "token", "label": "Ключ из профиля", "note": "Профиль на сайте, раздел «Для программ»."], ["kind": "oauth", "label": "Фильмотека"]]]],
         ["id": "pl4", "name": "Дневник просмотров", "site": "diary.example.org", "hosts": ["diary.example.org"], "shared": false, "watching": watching, "ownAgent": false, "hasAgent": false,
          "settings": [Any](), "values": [String: Any](), "hasSecrets": [String](), "account": diary, "signIn": ["for": "own", "ways": [["kind": "oauth", "label": "Дневник"]]]],
         ["id": "pl5", "key": "archive", "own": false, "enabled": true, "version": "1.0.0", "viaAgent": false, "commonAgent": false, "name": "Архив «Плёнка»", "site": "plenka.example.org", "hosts": ["plenka.example.org"], "shared": true, "needsAccount": true, "watching": NSNull(),
          "ownAgent": false, "hasAgent": false, "settings": Self.login, "values": [String: Any](), "hasSecrets": [String](), "account": Self.none].merging(archive) { $1 }] + taken
    }

    /// nil — запрос не о плагинах.
    mutating func answer(_ method: String, _ p: [String], _ q: [String: String], _ b: [String: Any], card: (String) -> [String: Any]) -> Any? {
        if p.first == "me", p.dropFirst().first == "plugins" { return own(method, Array(p.dropFirst(2)), b) }
        guard p.first == "plugins" else { return nil }
        switch (method, p.dropFirst().last ?? "") {
        case ("GET", "pages"): return [["pluginId": "pl2", "plugin": "Дневник кинозала", "title": "Дневник кинозала", "audience": "everyone"]]
        case ("GET", "actions"):
            let item = ["pluginId": "pl2", "plugin": "Дневник кинозала"]
            if q["episode"] != nil { return [item.merging(["key": "note", "label": "Записать серию в дневник", "icon": "star"]) { $1 }] }
            return [item.merging(["key": "add", "label": "Записать в дневник", "icon": "star"]) { $1 },
                    item.merging(["key": "drop", "label": "Стереть записи", "icon": "trash", "confirm": "Стереть все записи об этом тайтле?"]) { $1 },
                    item.merging(["key": "open", "label": "Открыть рецензию", "icon": "link"]) { $1 }]
        case ("POST", "add"), ("POST", "note"): return ["message": "Записали в дневник", "refresh": true]
        case ("POST", "drop"): return ["message": "Записей больше нет"]
        case ("POST", "open"): return ["message": "Рецензия нашлась", "link": "https://films.example.org/r/1"]
        case ("GET", "sections"):
            return [["pluginId": "pl3", "plugin": "Фильмотека", "title": "Фильмотека", "blocks": [
                ["kind": "stats", "items": [["label": "Зрители", "value": "8,1", "note": "412 оценок"], ["label": "Критики", "value": "7,4"], ["label": "Копий", "value": "3"]]],
                ["kind": "list", "items": [["title": "Рецензия «Море молчит»", "note": "Архив «Плёнка», 2021", "link": "https://films.example.org/r/1"], ["title": "Все копии", "note": "Плёнка 35 мм, реставрация 4K", "path": "copies"]]],
            ]]]
        case ("GET", "page"): return page(q["path"] ?? "", q["q"] ?? "", Int(q["page"] ?? "1") ?? 1, card)
        case ("POST", "page"):
            if b["path"] as? String == "drop" { dropped = true }
            var next = page("", "", 1, card)
            next["message"] = b["path"] as? String == "drop" ? "Запись убрана" : "Запомнили"
            return next
        default: return 404
        }
    }

    private func page(_ path: String, _ q: String, _ n: Int, _ card: (String) -> [String: Any]) -> [String: Any] {
        let tabs: [String: Any] = ["kind": "tabs", "items": [["title": "Неделя", "path": ""], ["title": "Чего не хватает", "path": "gaps"]], "current": path]
        if path == "gaps" { return ["title": "Дневник кинозала", "blocks": [tabs, ["kind": "table", "columns": ["Сериал", "Сезон", "Серий"], "rows": [["Ночной город", "3", "2 из 10"], ["Станция Сайто", "2", "5 из 12"]]]]] }
        if path == "find" { return ["title": "Дневник кинозала", "blocks": [["kind": "search", "path": "find", "value": q], ["kind": "text", "text": "Нашли по слову «\(q)», страница \(n)"], ["kind": "pager", "path": "find", "page": n, "pages": 4, "q": q]]] }
        if path == "copies" { return ["title": "Все копии", "blocks": [["kind": "text", "text": "Плёнка и цифра"], ["kind": "image", "url": "/poster.jpg", "note": "Плакат"]]] }
        let days = zip(["пн", "вт", "ср", "чт", "пт", "сб", "вс"], [2, 0, 1, 4, 3, 4, 0]).map { ["label": $0, "value": $1] as [String: Any] }
        var lines: [[String: Any]] = [["title": "Чего не хватает", "note": "6 серий", "path": "gaps"]]
        if !dropped { lines.append(["title": "Итоги прошлой недели", "note": "Ничего не добавили", "buttons": [["label": "Собрать заново", "path": "again", "icon": "refresh"], ["label": "Убрать", "path": "drop", "icon": "trash", "confirm": "Убрать эту запись?"]]]) }
        return ["title": "Дневник кинозала", "refreshMs": 60000, "blocks": [
            tabs,
            ["kind": "stats", "items": [["label": "Добавили", "value": "14", "note": "за неделю"], ["label": "Не хватает серий", "value": "6"], ["label": "Цель на неделю", "value": "5 ч"]]],
            ["kind": "progress", "label": "Цель недели", "value": 3.5, "max": 5],
            ["kind": "chart", "title": "Новое по дням", "points": days],
            ["kind": "hologram", "text": "Блок из будущего: приложение его пропускает"],
            ["kind": "cards", "title": "Посмотрите в выходные", "items": ["savanna", "red-lipstick", "last-car", "fog-river"].map(card)],
            ["kind": "heading", "text": "Подробнее"],
            ["kind": "list", "items": lines],
            ["kind": "text", "text": "Считаем только то, что **досмотрели до титров**."],
            ["kind": "search", "path": "find", "value": "", "label": "Найти в дневнике"],
            ["kind": "divider"],
            ["kind": "form", "path": "goal", "submit": "Запомнить", "fields": [["key": "hours", "label": "Сколько часов кино в неделю", "kind": "number", "min": 1, "max": 100, "required": true], ["key": "all", "label": "Показывать цель всем", "kind": "switch"]]],
            ["kind": "button", "label": "Собрать заново", "path": "again"],
        ] as [[String: Any]]]
    }

    private mutating func own(_ method: String, _ p: [String], _ b: [String: Any]) -> Any? {
        guard let id = p.first else {
            guard method == "POST", let key = b["token"] as? String, let c = Self.shelf.first(where: { $0.key == key }) else { return method == "GET" ? mine : 400 }
            if let i = taken.firstIndex(where: { $0["key"] as? String == key }) { taken[i]["version"] = c.version; taken[i]["update"] = NSNull(); return taken[i] }
            taken.append(Self.fresh("pl\(10 + taken.count)", key, version: c.version))
            return taken.last
        }
        let version = { [taken] (key: String) in taken.first { $0["key"] as? String == key }?["version"] as? String }
        if id == "catalog" {
            return ["allowed": true, "plugins": Self.shelf.map { c in ["key": c.key, "name": c.name, "description": c.about, "provides": c.can, "version": c.version, "hosts": [c.site], "installed": version(c.key) ?? NSNull() as Any, "common": c.key == "archive"] as [String: Any] }]
        }
        if id == "inspect" { let key = b["key"] as? String ?? ""; return Self.offer(key, old: version(key)) ?? 400 }
        if let i = taken.firstIndex(where: { $0["id"] as? String == id }) {
            switch (method, p.count) {
            case ("DELETE", 1): taken.remove(at: i); return NSNull()
            case ("DELETE", _): taken[i].merge(["values": [String: Any](), "hasSecrets": [String](), "account": Self.none]) { $1 }
            case ("PATCH", _):
                if let v = b["values"] as? [String: Any] { let done = Self.filled(taken[i], v); if done is Fault { return done }; taken[i] = done as? [String: Any] ?? taken[i] }
                for k in ["enabled", "viaAgent", "watching", "ownAgent"] { if let v = b[k] as? Bool { taken[i][k] = v } }
            default: return ["ok": true]
            }
            return taken[i]
        }
        if id == "pl5" {
            if method == "DELETE" { archive = [:] } else if let v = b["values"] as? [String: Any] { let done = Self.filled(archive, v); if done is Fault { return done }; archive = done as? [String: Any] ?? [:] } else if method == "POST" { return ["ok": true] }
            return mine.first { $0["id"] as? String == id }
        }
        let one = { (m: [[String: Any]]) in m.first { $0["id"] as? String == id } ?? [:] }
        func set(_ a: [String: Any]) { if id == "pl3" { films = a } else { diary = a } }
        switch (method, p.dropFirst().joined(separator: "/")) {
        case ("PATCH", _):
            if let v = b["values"] as? [String: Any] { values.merge(v) { $1 } }
            if let w = b["watching"] as? Bool { watching = w }
            if let a = b["ownAgent"] as? Bool { agent = a }
        case ("PUT", _):
            if b["login"] as? String == "code", b["code"] as? String != "123456" { return Fault(code: "plugin_code", message: "Код из приложения сайта") }
            if b["way"] as? String == "cookie", (b["userAgent"] as? String ?? "").isEmpty { return Fault(code: "plugin_cookie_refused", message: "Сайт не пускает с этими cookie. Часто они привязаны к адресу, откуда вы входили: пустите запросы через агента на своём компьютере. Или проверьте User-Agent") }
            set(["way": b["way"] ?? "", "login": b["login"] ?? NSNull(), "state": "connected", "endsAt": b["endsAt"] ?? NSNull()])
        case ("DELETE", _): set(Self.none)
        case ("POST", "test"): return ["ok": true]
        case ("POST", "oauth"): return ["state": "s", "url": "https://films.example.org/activate", "userCode": "КИНО-42", "urlComplete": "https://films.example.org/activate?code=42", "intervalMs": 1000]
        case ("POST", "oauth/finish"):
            polls += 1
            if polls > 5 { set(["way": "oauth", "state": "connected"]) }
            return ["done": polls > 5]
        default: return 404
        }
        return one(mine)
    }
}
#endif
