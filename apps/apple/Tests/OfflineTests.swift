import Foundation
import Testing

@Suite struct OfflineTests {
    private let now = Date(timeIntervalSince1970: 1_800_000_000)
    private func card(_ id: String) throws -> TitleCard {
        try APIClient.decoder.decode(TitleCard.self, from: Data(#"{"id":"\#(id)","kind":"series","anime":false,"title":"\#(id)","genres":[],"hasDub":false,"hasSubs":false,"inList":false,"liked":0,"watched":false,"addedAt":"2026-12-20T10:00:00Z"}"#.utf8))
    }
    private func session(_ episode: Episode?, next: Episode? = nil, markers: String = "[]") throws -> PlaybackSession {
        var s = try APIClient.decoder.decode(PlaybackSession.self, from: Data(#"""
        {"id":"c","title":{"id":"t","kind":"series","anime":false,"title":"Т","genres":[],"hasDub":false,"hasSubs":false,"inList":false,"liked":0,"watched":false,"addedAt":"2026-12-20T10:00:00Z"},
         "mode":"direct","url":"/api/offline/c/file","quality":"720","qualities":["720"],"durationMs":100000,"positionMs":5000,"versions":[],"selection":{},"subtitles":[],"skip":{"recap":"ask","opening":"ask","ending":"ask","credits":"ask"},"streaming":false,
         "version":{"id":"v","label":"720p","height":720,"codec":"h264","sizeBytes":1,"durationMs":100000,"audio":[],"subtitles":[],"streaming":false},"markers":\#(markers)}
        """#.utf8))
        (s.episode, s.next) = (episode, next)
        return s
    }
    private func episode(_ n: Int, season: Int = 1) -> Episode { Episode(id: "e\(season)-\(n)", season: season, number: n, available: true, hasDub: true, hasSubs: false, watched: false) }
    private func saved(_ n: Int, _ state: SavedVideo.State = .done, season: Int = 1, title: String = "t") throws -> SavedVideo {
        let e = episode(n, season: season)
        return SavedVideo(card: try card(title), episode: e, quality: .p720, state: state, session: try session(e))
    }

    /// Одновременно идёт немного, начатые и поставленные на паузу место в очереди не занимают дважды.
    @Test func queue() throws {
        let list = try [saved(1, .done), saved(2, .loading), saved(3, .preparing), saved(4, .paused), saved(5, .failed), saved(6, .waiting), saved(7, .waiting), saved(8, .waiting)]
        #expect(Offline.next(list) == ["e1-6", "e1-7"])
        #expect(Offline.next(try (1...4).map { try saved($0, .loading) } + [saved(9, .waiting)]).isEmpty)
    }

    @Test func placeMovesAndFinishes() throws {
        var d = Offline.moved(try saved(1), to: 40_000, ended: false, watchedMs: 9000, logId: "a", now: now)
        #expect(d.place == SavedPlace(positionMs: 40_000, durationMs: 100_000, watched: false, at: now, logId: "a", watchedMs: 9000) && d.progress == 0.4)
        d = Offline.moved(d, to: 50_000, ended: false, watchedMs: 10_000, logId: "a", now: now)
        #expect(d.place?.watchedMs == 19_000)
        // Почти конец — досмотрено, место с начала
        d = Offline.moved(d, to: 94_000, ended: false, watchedMs: 0, logId: "a", now: now)
        #expect(d.place?.finished == true && d.positionMs == 0 && d.seenHere)
        // Пересматривают: отметка остаётся, просмотр в истории — новый
        d = Offline.moved(d, to: 10_000, ended: false, watchedMs: 4000, logId: "b", now: now)
        #expect(d.place?.watched == true && d.place?.finished == false && d.place?.watchedMs == 4000)
        // Титры начались раньше последних процентов
        var film = try saved(2)
        film.session = try session(nil, markers: #"[{"id":"m","type":"credits","startMs":80000,"endMs":100000,"confidence":0.95,"verified":true,"source":"chapters"}]"#)
        #expect(Offline.moved(film, to: 81_000, ended: false, watchedMs: 0, logId: "c", now: now).place?.finished == true)
    }

    /// Сервер решил, чьё место свежее; но сдвинувшееся за время обмена он ещё не видел.
    @Test func placesMerge() {
        let mine = SavedPlace(positionMs: 40_000, durationMs: 100_000, at: now.addingTimeInterval(-60), logId: "a")
        let theirs = OfflineNow(titleId: "t", closed: false, positionMs: 70_000, watched: false, agoMs: 5000)
        let got = Offline.merged(mine, sent: mine, theirs, now: now)
        #expect(got?.positionMs == 70_000 && got?.sent == true && got?.at == now.addingTimeInterval(-5))
        var later = mine
        (later.positionMs, later.at) = (45_000, now)
        #expect(Offline.merged(later, sent: mine, theirs, now: now) == later)
        // Первые секунды сервер просмотром не считает и ничего не помнит: своё место остаётся
        let none = Offline.merged(mine, sent: mine, OfflineNow(titleId: "t", closed: false), now: now)
        #expect(none?.positionMs == 40_000 && none?.sent == true)
        #expect(Offline.merged(nil, sent: nil, theirs, now: now)?.positionMs == 70_000)
        #expect(Offline.merged(nil, sent: nil, OfflineNow(titleId: "t", closed: false), now: now) == nil)
    }

    @Test func nextEpisode() throws {
        var first = try saved(1)
        let list = try [first, saved(3), saved(2), saved(2, title: "other")]
        #expect(Offline.after(first, in: list)?.id == "e1-2")
        // Сервер назвал следующей другую: пропуск лишнего решает он
        first.session?.next = episode(3)
        #expect(Offline.after(first, in: list)?.id == "e1-3")
        first.session?.next = episode(4)
        #expect(Offline.after(first, in: list) == nil)
        #expect(Offline.after(try saved(1), in: [try saved(1), try saved(2, .loading)]) == nil)
    }

    @Test func groupsAndCleaning() throws {
        let list = try [saved(2), saved(1), saved(1, season: 2), saved(5, title: "b"), saved(3)]
        let g = Offline.groups(list)
        #expect(g.map(\.id) == ["t", "b"] && g[0].items.map(\.id) == ["e1-1", "e1-2", "e1-3", "e2-1"])
        var seen = Offline.moved(try saved(1), to: 99_000, ended: true, watchedMs: 0, logId: "a", now: now)
        // Сервер ещё не знает, что досмотрено: убирать рано
        #expect(Offline.stale([seen], playing: nil).isEmpty)
        seen.place?.sent = true
        #expect(Offline.stale([seen], playing: nil) == ["e1-1"] && Offline.stale([seen], playing: "e1-1").isEmpty)
        // Досмотрено когда-то раньше, а скачано, чтобы пересмотреть
        seen.seenHere = false
        #expect(Offline.stale([seen], playing: nil).isEmpty)
    }

    @Test func survivesDisk() throws {
        var d = Offline.moved(try saved(1), to: 40_000, ended: false, watchedMs: 9000, logId: "a", now: now)
        (d.copyId, d.total, d.bytes) = ("c", 10, 5)
        let e = JSONEncoder()
        e.dateEncodingStrategy = .iso8601
        #expect(try APIClient.decoder.decode(SavedVideo.self, from: e.encode(d)) == d)
    }

    @Test func statusText() throws {
        var d = try saved(1, .loading)
        (d.bytes, d.total) = (250_000_000, 1_000_000_000)
        let t = { (d: SavedVideo, held: String?) in Offline.status(d, held: held).replacingOccurrences(of: Format.nb, with: " ") }
        #expect(d.fraction == 0.25 && t(d, "Ждёт Wi-Fi") == "Ждёт Wi-Fi")
        d.state = .paused
        #expect(t(d, nil) == "Пауза · 25 %")
        (d.state, d.prepared) = (.preparing, 0.4)
        #expect(t(d, nil) == "Сервер готовит · 40 %")
        // Прежний сервер права не присылает — кнопки нет
        #expect(try APIClient.decoder.decode(Me.self, from: Data(#"{"id":"u","name":"Мира","roles":["viewer"],"settings":{"audioLangs":[],"audioStudios":[],"subtitleMode":"auto","skip":{"recap":"ask","opening":"ask","ending":"ask","credits":"ask"},"autoplayNext":true,"quality":"original"}}"#.utf8)).offline == nil)
    }
}
