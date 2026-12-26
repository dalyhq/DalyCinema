import Foundation

// Скачивание для просмотра без сети: договор с сервером и то, что можно решить без сети и диска.

struct OfflineOrder: Codable, Hashable, Sendable {
    var titleId: String
    var episodeId: String?
    /// Дорожка другой серии тоже годится: сервер подберёт такую же
    var audioTrackId: String?
    var quality: Quality?
    var caps: ClientCaps?
}
struct OfflineOptions: Codable, Hashable, Sendable {
    struct Size: Codable, Hashable, Sendable { var quality: Quality; var height: Int; var sizeBytes: Int }
    var audio: [AudioTrack]
    var audioTrackId: String?
    var qualities: [Size]
}
struct OfflineCopy: Codable, Hashable, Sendable {
    enum State: String, LenientEnum { case queued, preparing, ready, failed; static let fallback = State.queued }
    var id: String
    var state: State
    var progress: Double?
    var sizeBytes: Int
    /// Только в ответе на просьбу
    var session: PlaybackSession?
}
/// Как обстоит дело на сервере после обмена местами
struct OfflineNow: Codable, Hashable, Sendable {
    var titleId: String
    var episodeId: String?
    /// Тайтл больше не открыт этому человеку
    var closed: Bool
    var positionMs: Int?
    var watched: Bool?
    var agoMs: Int?
}

/// Где остановились в скачанном
struct SavedPlace: Codable, Hashable, Sendable {
    var positionMs = 0
    var durationMs = 0
    /// Досмотрено хоть раз; нынешний просмотр досмотрен, если место при этом нулевое
    var watched = false
    var at: Date
    /// Сервер об этом месте знает
    var sent = false
    /// Просмотр в истории: повтор отправки его не удвоит
    var logId: String
    var watchedMs = 0
    var finished: Bool { watched && positionMs == 0 }
}

/// Одно скачанное видео: фильм или серия.
struct SavedVideo: Codable, Hashable, Sendable, Identifiable {
    enum State: String, Codable, Sendable { case waiting, preparing, loading, paused, done, failed }
    var card: TitleCard
    var episode: Episode?
    var quality: Quality
    var audioTrackId: String?
    var state = State.waiting
    /// Копия на сервере, пока её не забрали
    var copyId: String?
    /// Сколько сервер уже приготовил, 0…1
    var prepared: Double?
    var bytes = 0
    var total = 0
    var error: String?
    var session: PlaybackSession?
    var place: SavedPlace?
    /// Досмотрено здесь, а не когда-то раньше: такое можно убирать само
    var seenHere = false

    var id: String { Self.id(card.id, episode?.id) }
    static func id(_ title: String, _ episode: String?) -> String { episode ?? title }
    var active: Bool { state == .preparing || state == .loading }
    var fraction: Double { total > 0 ? min(1, Double(bytes) / Double(total)) : 0 }
    var watched: Bool { place?.watched ?? episode?.watched ?? card.watched }
    var positionMs: Int { place?.positionMs ?? session?.positionMs ?? 0 }
    var durationMs: Int { session?.durationMs ?? episode?.durationMs ?? 0 }
    var progress: Double { positionMs > 0 && durationMs > 0 ? min(1, Double(positionMs) / Double(durationMs)) : 0 }
}

enum Offline {
    /// Столько загрузок идёт сразу: в фоне система будит нас редко, и следующая должна быть уже начата
    static let atOnce = 4
    /// Место, которое не занимаем никогда
    static let spareBytes = 500_000_000

    /// Что начинать теперь, по порядку очереди.
    static func next(_ items: [SavedVideo]) -> [SavedVideo.ID] {
        let free = atOnce - items.count(where: \.active)
        return items.filter { $0.state == .waiting }.prefix(max(0, free)).map(\.id)
    }

    /// Просмотр скачанного сдвинулся: `ended` — доиграло само.
    static func moved(_ d: SavedVideo, to ms: Int, ended: Bool, watchedMs: Int, logId: String, now: Date) -> SavedVideo {
        guard let s = d.session else { return d }
        var d = d
        let tail = Playback.tailStart(s.markers, durationMs: s.durationMs) ?? s.durationMs
        let done = ended || (s.durationMs > 0 && (ms >= tail || ms * 100 >= s.durationMs * 93))
        let same = d.place.flatMap { $0.logId == logId ? $0 : nil }
        d.place = SavedPlace(positionMs: done ? 0 : ms, durationMs: s.durationMs, watched: done || d.watched, at: now, logId: logId, watchedMs: (same?.watchedMs ?? 0) + watchedMs)
        if done { d.seenHere = true }
        return d
    }

    /// Ответ сервера уже учёл наше место: он и есть правда. Но если за время обмена место сдвинулось, наше свежее.
    static func merged(_ place: SavedPlace?, sent: SavedPlace?, _ n: OfflineNow, now: Date) -> SavedPlace? {
        guard place == sent else { return place }
        guard let ago = n.agoMs else {
            // Сервер места не запомнил: слишком рано, чтобы это считать просмотром
            var p = place
            p?.sent = true
            return p
        }
        return SavedPlace(positionMs: n.positionMs ?? 0, durationMs: place?.durationMs ?? 0, watched: n.watched ?? false, at: now.addingTimeInterval(-Double(ago) / 1000), sent: true,
                          logId: place?.logId ?? "", watchedMs: place?.watchedMs ?? 0)
    }

    /// Скачанная следующая серия: та, что назвал сервер, а без неё — ближайшая по номеру.
    static func after(_ d: SavedVideo, in items: [SavedVideo]) -> SavedVideo? {
        guard let e = d.episode else { return nil }
        let ready = items.filter { $0.state == .done && $0.card.id == d.card.id }
        if let n = d.session?.next { return ready.first { $0.episode?.id == n.id } }
        return ready.filter { ($0.episode?.season, $0.episode?.number) == (e.season, e.number + 1) }.first
    }

    struct Group: Identifiable, Hashable { var card: TitleCard; var items: [SavedVideo]; var id: String { card.id } }
    /// Последнее скачанное — выше; серии — по порядку.
    static func groups(_ items: [SavedVideo]) -> [Group] {
        var order: [String] = []
        for d in items.reversed() where !order.contains(d.card.id) { order.append(d.card.id) }
        let by = Dictionary(grouping: items, by: \.card.id)
        return order.compactMap { id in
            guard let list = by[id], let last = list.last else { return nil }
            return Group(card: last.card, items: list.sorted { ($0.episode?.season ?? 0, $0.episode?.number ?? 0) < ($1.episode?.season ?? 0, $1.episode?.number ?? 0) })
        }
    }

    /// Что убрать само: досмотренное здесь, о чём сервер уже знает.
    static func stale(_ items: [SavedVideo], playing: SavedVideo.ID?) -> [SavedVideo.ID] {
        items.filter { $0.state == .done && $0.seenHere && $0.id != playing && $0.place?.finished == true && $0.place?.sent == true }.map(\.id)
    }

    /// Одной строкой под названием. `held` — ждём Wi-Fi или сети.
    static func status(_ d: SavedVideo, held: String?) -> String {
        switch d.state {
        case .waiting: held ?? L("В\u{00A0}очереди")
        case .preparing: held ?? d.prepared.map { L("Сервер готовит · \(Int($0 * 100))\u{00A0}%") } ?? L("Сервер готовит")
        case .loading: held ?? (d.total > 0 ? L("\(Format.size(d.bytes)) из\u{00A0}\(Format.size(d.total))") : L("Скачивается"))
        case .paused: L("Пауза · \(Int(d.fraction * 100))\u{00A0}%")
        case .failed: d.error ?? L("Не\u{00A0}скачалось")
        case .done: d.positionMs > 0 ? "\(Format.left(max(0, d.durationMs - d.positionMs))) · \(Format.size(d.total))" : [d.watched ? L("Просмотрено") : Format.quality(d.quality), Format.size(d.total)].joined(separator: " · ")
        }
    }
}

extension PlaybackSession {
    /// Играет скачанное: сервер о просмотре узнаёт потом
    var isLocal: Bool { url.hasPrefix("file:") }
}
