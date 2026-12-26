import Foundation

struct EpisodePlace: Codable, Hashable, Sendable {
    var season: Int
    var episode: Int
    var title: String?
    /// День выхода, «2026-12-29»
    var date: String?
}

/// Сериал, который человек смотрит: что включить, чего ещё нет на сервере и чего ждать.
struct MyShow: Codable, Hashable, Sendable, Identifiable {
    enum State: Sendable { case play, absent, wait }
    var title: TitleCard
    /// Сколько вышло и не просмотрено; ready — сколько из них есть на сервере
    var left: Int
    var ready: Int
    var target: PlayTarget?
    var still: String?
    var absent: EpisodePlace?
    var next: EpisodePlace?
    var id: String { title.id }
    var state: State { target != nil ? .play : left > 0 ? .absent : .wait }
}

extension Format {
    private static func place(_ p: EpisodePlace) -> String { L("\(p.season) сезон · \(p.episode) серия") }

    /// «завтра», «29 декабря», а через полгода и дальше — ещё и год
    static func day(_ date: String, now: Date = .now) -> String? {
        let p = date.split(separator: "-").compactMap { Int($0) }
        let calendar = Calendar.current
        guard p.count == 3, let at = calendar.date(from: DateComponents(year: p[0], month: p[1], day: p[2])) else { return nil }
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: now), to: at).day ?? 0
        if days == 0 { return L("сегодня") }
        if days == 1 { return L("завтра") }
        let f = DateFormatter()
        f.locale = Lang.now.locale
        f.dateFormat = days > 180 ? "d MMMM yyyy" : "d MMMM"
        return f.string(from: at)
    }

    /// Под карточкой: какая серия, сколько осталось и, своей строкой, когда новая
    /// Под карточкой — одна строка: что дальше и сколько осталось
    static func brief(_ s: MyShow, now: Date = .now) -> String {
        let all = show(s, now: now)
        guard s.state == .play else { return all.sub }
        return L("\(all.sub) · осталось \(s.left)")
    }
    static func show(_ s: MyShow, now: Date = .now) -> (sub: String, note: String) {
        let next = s.next?.date.flatMap { day($0, now: now) }
        if s.state == .wait {
            guard let p = s.next, let next else { return (L("Вышедшее просмотрено"), L("Дата новой серии неизвестна")) }
            return (L("Новая серия \(next)"), place(p))
        }
        let left = plural(s.left, "Осталась\u{00A0}{n} серия", "Осталось\u{00A0}{n} серии", "Осталось\u{00A0}{n} серий").replacing("{n}", with: "\(s.left)")
            + (s.ready > 0 && s.ready < s.left ? L(", на\u{00A0}сервере\u{00A0}— \(s.ready)") : "")
        let sub = s.target.map { place($0) ?? "" } ?? (s.absent.map { "\(place($0)) · " } ?? "") + L("на\u{00A0}сервере нет")
        return (sub, [left, next.map { L("Новая серия \($0)") }].compactMap(\.self).joined(separator: "\n"))
    }
}
