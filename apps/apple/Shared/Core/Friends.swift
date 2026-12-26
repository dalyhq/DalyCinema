import Foundation

// Друзья: контракт — apps/web/app/api/types.ts.

/// Приглашения и люди, которых на этом сервере нет.
struct FriendBrief: Codable, Hashable, Sendable, Identifiable { var id: String; var name: String; var avatarUrl: String?; var since: Date }

struct Friend: Codable, Hashable, Sendable, Identifiable {
    struct Watching: Codable, Hashable, Sendable {
        var title: TitleCard
        var episode: String?
        /// Смотрит в комнате, куда можно войти
        var roomId: String?
    }
    var id: String
    var name: String
    var avatarUrl: String?
    /// Открыт ли ему этот сервер
    var here: Bool
    /// Дальше — пусто, если человек это скрыл
    var online: Bool
    var lastSeenAt: Date?
    var watching: Watching?

    /// Что друг делает сейчас
    var status: String? {
        if !here { return L("Кинотеатр сейчас не\u{00A0}открыт") }
        if let w = watching { return "\(w.roomId == nil ? L("Смотрит") : L("Смотрит в\u{00A0}комнате")): \([w.title.title, w.episode].compactMap(\.self).joined(separator: " · "))" }
        if online { return L("В\u{00A0}сети") }
        return lastSeenAt.map { L("В\u{00A0}сети \(Format.ago($0))") }
    }
}

/// Общий ли список с провайдером входа.
enum SharedFriends: String, LenientEnum { case on, login, down, off; static let fallback = SharedFriends.off }

struct FriendList: Codable, Hashable, Sendable {
    var shared: SharedFriends
    var provider: String?
    /// Личная ссылка «добавить в друзья»
    var link: String?
    var friends: [Friend]
    var away: [FriendBrief]
    var incoming: [FriendBrief]
    var outgoing: [FriendBrief]
    var isEmpty: Bool { friends.isEmpty && away.isEmpty && incoming.isEmpty && outgoing.isEmpty }
    /// Сначала те, кто смотрит, потом кто в сети
    var sorted: [Friend] {
        let weight = { (f: Friend) in f.watching != nil ? 0 : f.online ? 1 : 2 }
        return friends.enumerated().sorted { (weight($0.element), $0.offset) < (weight($1.element), $1.offset) }.map(\.element)
    }
}

enum FriendRelation: String, LenientEnum { case none, friend, incoming, outgoing; static let fallback = FriendRelation.none }
struct FoundPerson: Codable, Hashable, Sendable, Identifiable { var id: String; var name: String; var avatarUrl: String?; var relation: FriendRelation }
struct FriendAnswer: Codable, Sendable { var relation: FriendRelation }
/// open: false — человек скрыл, что смотрит
struct FriendPage: Codable, Hashable, Sendable { var friend: Friend; var open: Bool; var recent: [TitleCard]; var loved: [TitleCard] }

/// Кто из друзей смотрел тайтл.
struct TitleFriend: Codable, Hashable, Sendable, Identifiable {
    enum State: String, LenientEnum { case watched, watching, planned; static let fallback = State.watched }
    struct Last: Codable, Hashable, Sendable { var season: Int; var number: Int }
    var id: String
    var name: String
    var avatarUrl: String?
    var state: State
    var last: Last?
    var liked: Int
    /// 1…10, если друг оценил
    var score: Int?

    var status: String {
        switch state {
        case .watched: L("просмотрено")
        case .watching: last.map { L("остановка на\u{00A0}S\($0.season)E\($0.number)") } ?? L("смотрит")
        case .planned: L("в\u{00A0}списке")
        }
    }
    /// Одна тихая строка на странице тайтла. Отложившие на потом — ещё не зрители
    /// Коротко: лица рядом уже есть
    static func brief(_ list: [TitleFriend]) -> String {
        guard let a = list.first else { return "" }
        return list.count == 1 ? a.name : list.count == 2 ? L("\(a.name) и\u{00A0}\(list[1].name)") : L("\(a.name) и\u{00A0}ещё \(list.count - 1)")
    }
    static func line(_ list: [TitleFriend]) -> String {
        let seen = list.filter { $0.state != .planned }
        guard let a = seen.first else { return L("В\u{00A0}списке на\u{00A0}потом: \(list.prefix(3).map(\.name).joined(separator: ", "))") }
        guard seen.count > 1 else { return "\(a.name): \(a.status)" }
        return seen.count == 2 ? L("Среди зрителей \(a.name) и\u{00A0}\(seen[1].name)") : L("Среди зрителей \(a.name), \(seen[1].name) и\u{00A0}ещё \(seen.count - 2)")
    }
}

// MARK: Чат комнаты

/// Сообщение: нигде не хранится, вошедший видит последние сто.
struct RoomLine: Codable, Hashable, Sendable, Identifiable {
    var id: String
    var by: String
    var name: String
    var avatarUrl: String?
    var text: String
    var at: Date

    /// Чем отвечают на сцену; другого сервер не передаст
    static let faces = ["😂", "😮", "😢", "❤️", "🔥", "👏"]
    static let maxText = 500
    /// После обрыва связи разговор приходит целиком: повторы пропускаем
    static func adding(_ more: [RoomLine], to was: [RoomLine]) -> [RoomLine] {
        let known = Set(was.map(\.id))
        let fresh = more.filter { !known.contains($0.id) }
        return fresh.isEmpty ? was : (was + fresh).sorted { $0.id < $1.id }.suffix(200)
    }
    /// Подряд от одного человека — имя один раз
    static func starts(_ list: [RoomLine], _ n: Int) -> Bool {
        guard n > 0 else { return true }
        return list[n].by != list[n - 1].by || list[n].at.timeIntervalSince(list[n - 1].at) > 300
    }
}
