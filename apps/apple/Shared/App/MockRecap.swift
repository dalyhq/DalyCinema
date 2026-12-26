#if DEBUG
import Foundation

/// «Итоги года» встроенного сервера: 2026 — все карточки, 2025 — короткий рассказ с карточкой, которой приложение ещё не знает.
/// `-recap NO` — приглашения на главной нет; `-card 3` — рассказ начинается с этой карточки, `-hold YES` — сам не листается.
struct MockRecap {
    typealias JSON = [String: Any]
    private var seen = UserDefaults.standard.object(forKey: "recap") != nil && !UserDefaults.standard.bool(forKey: "recap")
    static let season = "Новогоднее кино"

    func invite(_ card: (String) -> JSON) -> JSON? {
        seen ? nil : ["year": 2026, "title": "Ваш 2026", "text": "Итоги года готовы", "art": card("northern-light")["backdrop"]!]
    }

    /// nil — путь не наш; `.some(nil)` — сделано, ответа нет
    mutating func answer(_ method: String, _ p: [String], card: (String) -> JSON) -> Any?? {
        guard p.first == "recap", p.count > 1 else { return nil }
        switch (method, p[1], p.count) {
        case ("GET", "years", 2): return [2026, 2025]
        case ("PUT", _, 3): seen = true; return .some(nil)
        case ("GET", "2026", 2): return ["year": 2026, "title": "Ваш 2026", "cards": full(card), "season": Self.season]
        case ("GET", "2025", 2): return ["year": 2025, "title": "Ваш 2025", "cards": short(card), "season": NSNull()]
        default: return 404
        }
    }

    private func item(_ c: JSON, _ note: String?) -> JSON { ["titleId": c["id"]!, "title": c["title"]!, "poster": c["poster"]!, "note": note ?? NSNull()] }
    private func bars(_ all: [(String, Double, Int)]) -> [JSON] { all.map { ["name": $0.0, "share": $0.1, "note": "\($0.2)\u{A0}%"] } }
    private func facts(_ all: [(String, String)]) -> [JSON] { all.map { ["name": $0.0, "value": $0.1] } }

    private func full(_ card: (String) -> JSON) -> [JSON] {
        let top = ["saito", "northern-light", "night-city", "ash-desert", "last-car"].map(card)
        let hours = ["61\u{A0}ч", "48\u{A0}ч\u{A0}20\u{A0}мин", "33\u{A0}ч\u{A0}5\u{A0}мин", "7\u{A0}ч\u{A0}48\u{A0}мин", "5\u{A0}ч\u{A0}27\u{A0}мин"]
        return [
            ["id": "cover", "look": "cover", "top": "Итоги года", "value": "Ваш 2026", "text": "Год в\u{A0}кино, который вы собрали сами", "art": card("saito")["backdrop"]!, "items": [], "bars": [], "facts": [], "guess": NSNull()],
            ["id": "time", "look": "fact", "top": "Время у\u{A0}экрана", "value": "214\u{A0}ч", "text": "МКС за\u{A0}это время облетела Землю 138\u{A0}раз", "art": card("northern-light")["backdrop"]!,
             "facts": facts([("Фильмы", "12"), ("Серии", "148"), ("Дни с\u{A0}кино", "96")])],
            ["id": "top", "look": "fact", "top": "Главное за\u{A0}год", "value": top[0]["title"]!, "text": "61\u{A0}ч и\u{A0}38\u{A0}серий. Это 28\u{A0}% вашего года", "art": card("saito")["backdrop"]!,
             "guess": ["question": "Что вы\u{A0}смотрели дольше всего?", "options": [top[1], top[0], top[2]].map { $0["title"]! }, "answer": 1]],
            ["id": "five", "look": "list", "top": "Больше всего времени", "value": "Пятёрка года", "items": zip(top, hours).map { item($0, $1) }],
            ["id": "genre", "look": "bars", "top": "Ваш жанр", "value": "Мистика", "art": card("fog-river")["backdrop"]!, "bars": bars([("Мистика", 1, 34), ("Драма", 0.79, 27), ("Фантастика", 0.53, 18), ("Триллер", 0.35, 12), ("Повседневность", 0.26, 9)]),
             "guess": ["question": "Какой жанр у\u{A0}вас главный?", "options": ["Мистика", "Драма", "Фантастика"], "answer": 0]],
            ["id": "hours", "look": "bars", "top": "Когда вы\u{A0}смотрите", "value": "Сова", "text": "Ещё одна серия\u{A0}— и\u{A0}спать", "art": card("night-city")["backdrop"]!, "bars": bars([("Утро", 0.06, 3), ("День", 0.21, 11), ("Вечер", 0.69, 36), ("Ночь", 1, 50)])],
            ["id": "day", "look": "list", "top": "Самый долгий день", "value": "14\u{A0}ноября", "text": "9\u{A0}ч\u{A0}12\u{A0}мин", "items": [top[0], card("kodama-forest"), top[4]].map { item($0, nil) }],
            ["id": "voice", "look": "fact", "top": "Голос года", "value": "Тихая гавань", "text": "Звучал в\u{A0}ваших наушниках 84\u{A0}ч", "art": card("deep-signal")["backdrop"]!],
            ["id": "together", "look": "fact", "top": "Компания года", "value": "Тимур", "text": "Вы\u{A0}смотрели вместе 11\u{A0}дней", "art": card("bench-bay")["backdrop"]!],
            ["id": "loved", "look": "fact", "top": "Лучшее за\u{A0}год", "value": card("kodama-forest")["title"]!, "text": "Ваша оценка\u{A0}— 10 из\u{A0}10", "art": card("kodama-forest")["backdrop"]!],
            ["id": "finale", "look": "finale", "top": "Итоги года", "value": "Ваш 2026", "items": top.map { item($0, nil) },
             "facts": facts([("Время", "214\u{A0}ч"), ("Досмотрено", "12\u{A0}фильмов и\u{A0}148\u{A0}серий"), ("Ваш жанр", "Мистика"), ("Вы", "Сова")])],
        ]
    }
    private func short(_ card: (String) -> JSON) -> [JSON] {
        [
            ["id": "cover", "look": "cover", "top": "Итоги года", "value": "Ваш 2025", "text": "С\u{A0}3\u{A0}октября по\u{A0}31\u{A0}декабря", "art": card("ash-desert")["backdrop"]!],
            ["id": "weather", "look": "погода", "top": "Погода года", "value": "19\u{A0}дождей", "text": "", "facts": facts([("Под дождь", "Туман над Риверс")])],
            ["id": "finale", "look": "finale", "top": "Итоги года", "value": "Ваш 2025", "items": ["ash-desert", "fog-river", "height"].map { item(card($0), nil) }, "facts": facts([("Время", "9\u{A0}ч\u{A0}12\u{A0}мин"), ("Досмотрено", "3\u{A0}фильма"), ("Вы", "Вечерний зритель")])],
        ]
    }
}
#endif
