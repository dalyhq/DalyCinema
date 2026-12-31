import Foundation
import Testing

private func marker(_ type: MarkerType, _ from: Int, _ to: Int, _ confidence: Double = 0.95, verified: Bool = false) -> Marker {
    Marker(id: "\(type)-\(from)", type: type, startMs: from * 1000, endMs: to * 1000, confidence: confidence, verified: verified)
}
private let saito = [marker(.recap, 0, 52), marker(.opening, 58, 148), marker(.ending, 1310, 1400, 0.7), marker(.preview, 1400, 1450)]

@Suite struct VTTTests {
    @Test func whyRecommended() throws {
        func item(_ extra: String) throws -> DiscoverItem {
            try APIClient.decoder.decode(DiscoverItem.self, from: Data(#"{"provider":"tmdb","id":7,"kind":"movie","anime":false,"title":"Т","available":false,"genres":[]\#(extra)}"#.utf8))
        }
        #expect(try item("").why == nil && item(#","match":null,"reason":"Ваш жанр: драма""#).why == "Ваш жанр: драма")
        #expect(try item(#","match":87,"reason":"Ваш жанр: драма""#).why == "Подходит на 87\(Format.nb)% · Ваш жанр: драма")
    }

    @Test func myShows() throws {
        func text(_ extra: String) throws -> String {
            let s = try APIClient.decoder.decode(MyShow.self, from: Data(#"{"title":{"id":"t","kind":"series","anime":false,"title":"Т","genres":[],"hasDub":false,"hasSubs":false,"inList":false,"liked":0,"watched":false,"addedAt":"2026-12-20T10:00:00Z"},\#(extra)}"#.utf8))
            let now = Calendar.current.date(from: DateComponents(year: 2026, month: 12, day: 23, hour: 23, minute: 50))!
            let t = Format.show(s, now: now)
            return "\(t.sub) | \(t.note)".replacingOccurrences(of: Format.nb, with: " ")
        }
        let target = #""target":{"titleId":"t","episodeId":"e","season":1,"episode":4,"positionMs":0,"durationMs":100,"state":"next"}"#
        #expect(try text(#""left":3,"ready":3,\#(target),"next":{"season":1,"episode":7,"date":"2026-12-24"}"#) == "1 сезон · 4 серия | Осталось 3 серии\nНовая серия завтра")
        #expect(try text(#""left":21,"ready":2,\#(target)"#) == "1 сезон · 4 серия | Осталась 21 серия, на сервере — 2")
        #expect(try text(#""left":1,"ready":0,"target":null,"absent":{"season":2,"episode":1,"title":null,"date":"2026-12-20"}"#) == "2 сезон · 1 серия · на сервере нет | Осталась 1 серия")
        #expect(try text(#""left":0,"ready":0,"next":{"season":3,"episode":1,"date":"2027-09-02"}"#) == "Новая серия 2 сентября 2027 | 3 сезон · 1 серия")
        #expect(try text(#""left":0,"ready":0"#) == "Вышедшее просмотрено | Дата новой серии неизвестна")
    }

    @Test func parsesCuesSettingsAndMarkup() {
        let cues = VTT.parse("""
        \u{FEFF}WEBVTT\r
        \r
        STYLE\r
        ::cue { color: red }\r
        \r
        NOTE просто заметка\r
        \r
        1\r
        00:01.500 --> 00:03.000\r
        Мио <i>помнит</i> всех &amp; <b.loud>всё</b>\r
        \r
        01:00:00.000 --> 01:00:02.250 line:5% align:center\r
        Песня\r
        в две строки\r
        \r
        мусор --> 00:10.000\r
        нет времени\r
        """)
        #expect(cues.count == 2)
        #expect(cues[0].startMs == 1500 && cues[0].endMs == 3000 && !cues[0].top)
        #expect(cues[0].text == "Мио помнит всех & всё")
        #expect(cues[0].runs.first { $0.italic }?.text == "помнит")
        #expect(cues[0].runs.first { $0.bold }?.text == "всё")
        #expect(cues[1].startMs == 3_600_000 && cues[1].top && cues[1].text == "Песня\nв две строки")
    }
    @Test func activeCuesOverlap() {
        let c = [Cue(startMs: 0, endMs: 5000, runs: []), Cue(startMs: 1000, endMs: 2000, runs: []), Cue(startMs: 6000, endMs: 7000, runs: [])]
        #expect(VTT.active(c, at: 1500).count == 2)
        #expect(VTT.active(c, at: 2000).count == 1)
        #expect(VTT.active(c, at: 5500).isEmpty)
        #expect(VTT.active([], at: 0).isEmpty)
    }
    @Test func partsOverlapWithoutRepeats() {
        func cue(_ from: Int, _ text: String) -> Cue { Cue(startMs: from, endMs: from + 1000, runs: [.init(text: text)]) }
        let a = [cue(0, "раз"), cue(9000, "два")], b = [cue(9000, "два"), cue(9000, "вывеска"), cue(12_000, "три")]
        #expect(VTT.merge(b, a).map(\.text) == ["раз", "два", "вывеска", "три"])
        #expect(VTT.merge(a, b).count == 4)
    }
    @Test func skipsEmptyAndBackwards() {
        #expect(VTT.parse("WEBVTT\n\n00:05.000 --> 00:04.000\nназад\n\n00:06.000 --> 00:07.000\n<i></i>\n").isEmpty)
    }
}

@Suite struct PlaybackTests {
    let dur = 1_450_000
    @Test func offersSkipThenNext() {
        let s = SkipSettings()
        #expect(Playback.offer(at: 60_000, markers: saito, skip: s, durationMs: dur, hasNext: true) == .skip(saito[1]))
        #expect(Playback.offer(at: 55_000, markers: saito, skip: s, durationMs: dur, hasNext: true) == .none)
        #expect(Playback.offer(at: 1_311_000, markers: saito, skip: s, durationMs: dur, hasNext: true) == .next(fromMs: 1_310_000))
        #expect(Playback.offer(at: 1_420_000, markers: saito, skip: s, durationMs: dur, hasNext: false) == .none)
    }
    @Test func autoSkipNeedsConfidence() {
        var s = SkipSettings(); s.opening = .auto
        #expect(Playback.offer(at: 60_000, markers: saito, skip: s, durationMs: dur, hasNext: true) == .autoSkip(saito[1]))
        let weak = marker(.opening, 58, 148, 0.6), checked = marker(.opening, 58, 148, 0.6, verified: true)
        #expect(Playback.offer(at: 60_000, markers: [weak], skip: s, durationMs: dur, hasNext: true) == .skip(weak))
        #expect(Playback.offer(at: 60_000, markers: [checked], skip: s, durationMs: dur, hasNext: true) == .autoSkip(checked))
        s.opening = .never
        #expect(Playback.offer(at: 60_000, markers: saito, skip: s, durationMs: dur, hasNext: true) == .none)
    }
    @Test func sceneAfterCreditsIsNotLost() {
        let ending = marker(.ending, 1200, 1290)
        #expect(Playback.tailStart([ending], durationMs: dur) == nil)
        #expect(Playback.offer(at: 1_210_000, markers: [ending], skip: .init(), durationMs: dur, hasNext: true) == .skip(ending))
        #expect(Playback.tailStart([], durationMs: dur) == 1_435_000)
    }
    @Test func storyboardTiles() {
        let s = Storyboard(url: "/s/{n}.jpg", width: 320, height: 180, columns: 10, rows: 10, intervalMs: 10_000, count: 145)
        let a = Playback.tile(s, at: 125_000)!, b = Playback.tile(s, at: 1_234_000)!, c = Playback.tile(s, at: 99_999_999)!
        #expect((a.sheet, a.column, a.row) == (0, 2, 1))
        #expect((b.sheet, b.column, b.row) == (1, 3, 2))
        #expect((c.sheet, c.column, c.row) == (1, 4, 4))
        #expect(Playback.tile(.init(url: "", width: 0, height: 0, columns: 0, rows: 0, intervalMs: 0, count: 0), at: 5) == nil)
    }
    @Test func audioByNameThenOrder() {
        let t = ["a", "b"].map { AudioTrack(id: $0, langName: "Русский", dubType: .multi, codec: "aac", channels: 2, external: false, default: false) }
        #expect(Playback.audioIndex("b", tracks: t, options: ["b", "a"]) == 0)
        #expect(Playback.audioIndex("b", tracks: t, options: ["Rus", "Jap"]) == 1)
        #expect(Playback.audioIndex("b", tracks: t, options: ["Rus"]) == nil)
    }
    @Test func masterRewrite() {
        let m = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"id1\",URI=\"audio/id1.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"a\"\nvideo.m3u8\n"
        let out = MasterPlaylist.rewrite(m, base: URL(string: "http://h:1/api/play/k/master.m3u8")!, names: ["id1": "Jaskier \"5.1\""])
        #expect(out.contains("NAME=\"Jaskier '5.1'\",URI=\"http://h:1/api/play/k/audio/id1.m3u8\""))
        #expect(out.contains("\nhttp://h:1/api/play/k/video.m3u8\n"))
    }
}

@Suite struct FormatTests {
    @Test func longTitlesGetSmaller() {
        #expect([28, 29, 60, 61, 140].map { Format.headingScale(String(repeating: "я", count: $0)) } == [1, 0.78, 0.78, 0.58, 0.58])
    }

    @Test func words() {
        #expect(Format.seasons(2) == "2\u{A0}сезона" && Format.episodes(11) == "11\u{A0}серий" && Format.episodes(21) == "21\u{A0}серия")
        #expect(Format.clock(94_000) == "1:34" && Format.clock(3_723_000) == "1:02:03")
        #expect(Format.runtime(7_080_000) == "1\u{A0}ч 58\u{A0}мин" && Format.runtime(1000) == "1\u{A0}мин")
        #expect(Format.speed(1.25) == "1,25×" && Format.speed(1) == "1×")
        #expect(Format.size(1_400_000_000) == "1,4\u{A0}ГБ")
    }
    @Test func playButton() {
        var t = PlayTarget(titleId: "s", season: 2, episode: 7, positionMs: 92_000, durationMs: 1_450_000, state: .resume)
        #expect(Format.play(t) == "Продолжить 2×07")
        t.season = nil; t.state = .rewatch
        #expect(Format.play(t) == "Смотреть снова")
    }
    /// Прежний сервер о прошлом просмотре молчит: напоминать нечего
    @Test func recall() throws {
        let json = { (extra: String) in Data(#"{"titleId":"s","season":2,"episode":7,"positionMs":690000,"durationMs":1450000,"state":"resume"\#(extra)}"#.utf8) }
        #expect(try APIClient.decoder.decode(PlayTarget.self, from: json("")).recall == nil)
        var t = try APIClient.decoder.decode(PlayTarget.self, from: json(#","recall":"2026-12-01T10:00:00.5Z""#))
        #expect(Format.stopped(t) == "Вы остановились на\u{A0}12-й минуте: 2 сезон, 7 серия")
        t.state = .next
        #expect(Format.stopped(t) == "Дальше — 2 сезон, 7 серия")
        let at = try #require(t.recall)
        #expect(!Format.longAgo(at, now: at + 13 * 86_400) && Format.longAgo(at, now: at + 15 * 86_400))
    }
}

@Suite struct ContractTests {
    @Test func lenientDecoding() throws {
        let json = #"{"id":"1","kind":"podcast","title":"Т","addedAt":"2026-12-22T10:00:00.123456Z","новое":1}"#
        let t = try APIClient.decoder.decode(TitleCard.self, from: Data(json.utf8))
        #expect(t.kind == .movie && t.genres.isEmpty && !t.inList && !t.anime)
    }
    @Test func badItemsAreDropped() throws {
        let json = #"{"id":"s","kind":"titles","title":"Полка","items":[{"id":"1","kind":"movie","title":"А"},{"сломано":true}]}"#
        let s = try APIClient.decoder.decode(Shelf.self, from: Data(json.utf8))
        guard case .titles(let items) = s.items else { Issue.record("не та полка"); return }
        #expect(items.map(\.id) == ["1"])
    }
    @Test func subtitleChoiceIsExplicit() throws {
        func json(_ c: SubtitleChoice) throws -> [String: Any] {
            try JSONSerialization.jsonObject(with: JSONEncoder().encode(PlaybackRequest(titleId: "t", subtitle: c))) as! [String: Any]
        }
        #expect(try json(.byPreference)["subtitleTrackId"] == nil)
        #expect(try json(.off)["subtitleTrackId"] is NSNull)
        #expect(try json(.track("x"))["subtitleTrackId"] as? String == "x")
    }
    private func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T { try APIClient.decoder.decode(T.self, from: Data(json.utf8)) }

    @Test func titleWithoutVideo() throws {
        let t = try decode(TitleDetail.self, #"{"id":"1","kind":"series","title":"Тихий архипелаг","available":false,"target":null,"versions":[],"seasons":[{"id":"s","number":1,"episodeCount":8}]}"#)
        #expect(!t.available && t.rest.target == nil && t.rest.versions.isEmpty && t.rest.seasons.count == 1)
    }
    @Test func titleFromOldServer() throws {
        #expect(try !decode(TitleDetail.self, #"{"id":"1","kind":"movie","title":"Т"}"#).available)
        let t = try decode(TitleDetail.self, #"{"id":"1","kind":"movie","title":"Т","target":{"titleId":"1","positionMs":0,"durationMs":9,"state":"start"},"versions":[{"id":"v","label":"1080p","height":1080,"codec":"hevc","sizeBytes":1,"durationMs":9}]}"#)
        #expect(t.available && t.rest.versions.first?.streaming == false)
    }
    @Test func myDubs() throws {
        func text(_ json: String) throws -> String? { try decode(DubReach.self, #"{"studioId":"1","studio":"Маяк",\#(json)}"#).text?.replacing(Format.nb, with: " ") }
        #expect(try text(#""here":{"season":1,"episode":8},"release":null,"all":false"#) == "озвучено до 8-й серии")
        #expect(try text(#""here":{"season":1,"episode":8},"release":{"season":2,"episode":3},"all":true"#) == "озвучено до 8-й серии, в раздачах — до 3-й серии 2-го сезона")
        #expect(try text(#""here":{"season":1,"episode":12},"release":null,"all":true"#) == "озвучено всё, что вышло")
        #expect(try text(#""here":null,"release":{"season":null,"episode":null},"all":false"#) == "озвучка есть в раздачах")
        let t = try decode(TitleDetail.self, #"{"id":"1","kind":"series","anime":true,"title":"Т","dub":{"studio":"Маяк","here":true},"dubs":[{"studioId":"1","studio":"Маяк","here":{"season":1,"episode":2},"release":null,"all":false}]}"#)
        #expect(t.card.dub == DubMark(studio: "Маяк", here: true) && t.dubs.count == 1)
        let old = try decode(TitleDetail.self, #"{"id":"1","kind":"series","anime":true,"title":"Т"}"#)
        #expect(old.dubs.isEmpty && old.card.dub == nil)
    }

    @Test func animeDetails() throws {
        let t = try decode(TitleDetail.self, #"{"id":"1","kind":"series","anime":true,"title":"Станция Сайто","myStatus":"paused","myScore":8,"animeInfo":{"format":"TV","source":"MANGA","status":"RELEASING","announced":false,"studios":["Kawa"],"episodes":null,"next":{"airsAt":"2026-12-24T14:30:00Z","season":null,"episode":14},"characters":[{"name":"Сайто","imageUrl":null,"main":true,"actor":{"personId":null,"name":"Харуто Иноуэ","photoUrl":null}},{"сломано":1}],"fillers":2}}"#)
        #expect(t.card.myStatus == .paused && t.card.myScore == 8 && t.anime?.next?.episode == 14 && t.anime?.characters.map(\.name) == ["Сайто"])
        // Прежний сервер ничего из этого не знает
        let old = try decode(TitleDetail.self, #"{"id":"1","kind":"series","anime":true,"title":"Т"}"#)
        #expect(old.anime == nil && old.card.myStatus == nil)
        let e = try decode(Episode.self, #"{"id":"e","season":1,"number":3,"filler":true}"#)
        #expect(e.filler == true && e.recap == nil)
        let s = try decode(AnimeSchedule.self, #"{"ready":true,"items":[{"airsAt":"2026-12-24T14:30:00Z","episode":3,"format":"TV","mine":true,"here":false,"item":{"provider":"anilist","id":1,"kind":"series","anime":true,"title":"Т"}}]}"#)
        #expect(s.items.first?.mine == true && s.items.first?.here == false)
    }
    @Test func soundtrack() throws {
        let read = { (s: String) in try APIClient.decoder.decode(Soundtrack.Answer.self, from: Data(s.utf8)).soundtrack }
        #expect(try read(#"{"soundtrack":null}"#) == nil && read("{}") == nil)
        let s = try #require(try read(#"{"soundtrack":{"id":"a1","playlist":false,"title":"Станция Сайто","artist":"Рэн Акияма","year":2023,"trackCount":24,"appUrl":"dalywave://play?type=album&id=a1&server=https%3A%2F%2Fwave.example","webUrl":"https://wave.example/album/a1","новое":1}}"#))
        #expect(s.app?.absoluteString == "dalywave://play?type=album&id=a1&server=https%3A%2F%2Fwave.example" && s.web?.absoluteString == "https://wave.example/album/a1")
        #expect(s.name == "Станция Сайто — Рэн Акияма")
        // Чужая схема и обрывок адреса — не ссылка
        let odd = try #require(try read(#"{"soundtrack":{"id":"p1","title":"Плейлист","artist":null,"appUrl":"tel://112","webUrl":"/album/1"}}"#))
        #expect(odd.app == nil && odd.web == nil && odd.name == "Плейлист")
    }
    @Test func discoverAndReleases() throws {
        let d = try decode(DiscoverResult.self, #"{"items":[{"provider":"p","id":7,"kind":"movie","anime":false,"title":"Тихий маяк","originalTitle":null,"year":2021,"overview":null,"posterUrl":null,"titleId":null},{"provider":"p","id":7,"kind":"series","anime":true,"title":"Маяк","titleId":"t"}]}"#).items
        #expect(d.count == 2 && d[0].key != d[1].key && d[1].titleId == "t")

        let r = try decode(ReleaseList.self, #"""
        {"items":[{"id":"a","title":"Quiet Archipelago S02","indexer":"Архив","sizeBytes":14200000000,"seeders":84,"leechers":2,"publishedAt":"2026-12-01T00:00:00Z","height":1080,"codec":"hevc","langs":["ru"],"studios":["Тихая студия"],"source":"magnet:?x","seasons":[2],"episodes":{"from":1,"to":8},"recommended":true},
                  {"id":"b","title":"Quiet Archipelago","indexer":"Витрина","sizeBytes":0,"seeders":null,"langs":["ru","en"],"studios":[],"source":"https://example.org/b.torrent","seasons":[3,1,2],"episodes":null}],
         "failed":[{"indexer":"Полка","error":"Не отвечает"}],"indexers":3}
        """#)
        #expect(r.indexers == 3 && r.failed.first?.indexer == "Полка" && r.items.map(\.recommended) == [true, false])
        let i = try decode(Inside.self, #"{"state":"checked","container":"MKV","codec":"hevc","bitrate":5400000,"files":12,"audio":[{"lang":"ru","voice":"dub","studio":"Тихая студия","channels":6,"outer":false},{"lang":null,"name":"Двое у окна","channels":2,"outer":true}],"subs":[{"lang":"ru","forced":true},{"lang":"ru","forced":false}]}"#)
        #expect(Format.insideFile(i) == "MKV · HEVC · 5,4\u{A0}Мбит/с · 12\u{A0}видео")
        #expect(i.audio.map(Format.insideSound) == ["Русский: Дубляж, Тихая студия · 5.1", "Язык не указан: Двое у окна · 2.0 · отдельный файл"] && Format.insideSubs(i) == "Субтитры: русский")
        #expect(try LiveEvent<TitleRelease>("source", Data("{}".utf8)) == nil)
        #expect(Format.releaseQuality(r.items[0]) == "1080p" && Format.releaseQuality(r.items[1]).isEmpty)
        #expect(Format.releaseScope(r.items[0]) == "2 сезон, серии 1–8" && Format.releaseScope(r.items[1]) == "сезоны 1–3")
        #expect(Format.releaseVoices(r.items[0]) == "Тихая студия" && Format.releaseVoices(r.items[1]) == "русский, английский")
        #expect(Format.releaseMeta(r.items[0]) == "14,2\u{A0}ГБ · 84\u{A0}раздающих · Архив" && Format.releaseMeta(r.items[1]) == "Витрина")
        var x = r.items[1]
        x.sd = true; x.rip = "DVDRip"; x.voice = "dub"; x.original = true; x.subs = ["ru"]; x.studios = ["Северные голоса"]
        #expect(Format.releaseQuality(x) == "SD · DVDRip" && Format.releaseVoices(x) == "Дубляж, Северные голоса · оригинал · субтитры: русский")
    }
    @Test func explorePage() throws {
        let e = try decode(Explore.self, #"""
        {"enabled":true,"spotlight":[{"provider":"tmdb","id":1,"kind":"series","anime":false,"title":"Соляная дорога","originalTitle":"Salt Road","year":2022,"overview":"Караван","posterUrl":"https://x/p.jpg","backdropUrl":"https://x/b.jpg","rating":7.7,"genres":["История"],"titleId":"t","available":true,"reason":null}],
         "shelves":[{"id":"trending","title":"Сейчас смотрят","reason":null,"items":[{"provider":"anilist","id":2,"kind":"movie","anime":true,"title":"Зимний сад"},{"сломано":1}],"more":true}],
         "brands":[{"id":"a","name":"Meridian","logoUrl":null}],"новое":1}
        """#)
        #expect(e.enabled && e.shelves[0].more && e.shelves[0].items.map(\.title) == ["Зимний сад"] && !e.shelves[0].items[0].available && e.brands[0].logoUrl == nil)
        let c = TitleCard(e.spotlight[0])
        #expect(c.id == "t" && c.backdrop == "https://x/b.jpg" && c.genres == ["История"] && c.rating == 7.7 && !c.hasDub)
        #expect(try decode(ExplorePage.self, #"{"title":"Meridian","items":[],"page":2,"pages":4}"#).pages == 4)
    }
    @Test func downloadStates() throws {
        let d = try decode([Download].self, #"[{"id":"1","state":"watch","keep":false,"titleId":"t"},{"id":"2","state":"error","error":"Нет участников"},{"id":"3","state":"новое"}]"#)
        #expect(d.map(\.state) == [.watch, .error, .unknown] && d[0].keep == false && d[1].keep == nil)
    }
    @Test func rolesForDownloads() {
        func me(_ r: Role...) -> Me { Me(id: "1", name: "Мира", roles: r, settings: .init(audioLangs: [], audioStudios: [], subtitleMode: .auto, skip: .init(), autoplayNext: true, quality: .original)) }
        #expect(!me(.viewer).canDownload && me(.viewer, .downloader).canDownload && me(.admin).canDownload)
        #expect(me(.viewer, .finder).canFind && !me(.viewer, .finder).canDownload && !me(.viewer, .finder).canAsk)
        #expect(me(.viewer).canAsk && !me(.viewer).canFind && me(.downloader).canFind)
        #expect(!me(.downloader).canApprove && me(.approver).canApprove && me(.admin).canApprove)
        var silent = me(.viewer)
        silent.limits = .init(requestsPerWeek: 0)
        #expect(!silent.canAsk)
    }
    @Test func spoilers() {
        func e(_ at: Int?, _ watched: Bool) -> Episode {
            Episode(id: "e", season: 1, number: 7, title: "Поезд без окон", overview: "О туннеле", available: true, hasDub: true, hasSubs: false, positionMs: at, watched: watched)
        }
        #expect(e(nil, false).unseen && e(0, false).unseen && !e(5_000, false).unseen && !e(0, true).unseen)
        #expect(Format.heading(e(0, false)) == "7. Поезд без окон" && Format.heading(e(0, false).bare) == "Серия 7" && e(0, false).bare.overview == nil)
        #expect(Format.episode(e(0, false).bare) == "1 сезон, 7 серия")
        func t(_ id: String?, _ at: Int, _ s: PlayState) -> PlayTarget { PlayTarget(titleId: "t", episodeId: id, positionMs: at, durationMs: 9, state: s) }
        #expect(t("e", 0, .next).unseen && t("e", 0, .start).unseen && !t("e", 5, .resume).unseen && !t("e", 0, .rewatch).unseen && !t(nil, 0, .start).unseen)
    }
    @Test func glance() throws {
        let card = #"{"id":"t","kind":"movie","anime":false,"title":"Зимний сад","genres":[],"hasDub":true,"hasSubs":false,"inList":false,"watched":false}"#
        let g = try decode(Glance.self, #"{"card":\#(card),"target":null,"trailer":{"url":"/api/trailers/f","durationMs":null}}"#)
        #expect(g.target == nil && g.trailer?.url == "/api/trailers/f" && g.card.title == "Зимний сад")
        #expect(try decode(Glance.self, #"{"card":\#(card)}"#).trailer == nil)
    }
    @Test func dates() {
        #expect(APIClient.parseDate("2026-12-22T10:00:00.123456Z") == APIClient.parseDate("2026-12-22T10:00:00Z"))
        #expect(APIClient.parseDate("2026-12-22T10:00:00+00:00") != nil)
        #expect(APIClient.parseDate("вчера") == nil)
    }
    @Test func addresses() {
        #expect(ServerAddress.candidates(" cinema.example.com/ ").map(\.absoluteString) == ["https://cinema.example.com", "http://cinema.example.com"])
        #expect(ServerAddress.candidates("192.168.1.5:8500").first?.absoluteString == "http://192.168.1.5:8500")
        #expect(ServerAddress.candidates("HTTP://localhost:8500/login").map(\.absoluteString) == ["http://localhost:8500"])
        #expect(ServerAddress.candidates("ftp://x").isEmpty && ServerAddress.candidates("  ").isEmpty)
    }
    @Test func images() {
        let api = APIClient(base: URL(string: "http://h:1")!)
        #expect(api.image("/api/images/x", width: 480)?.absoluteString == "http://h:1/api/images/x?w=480&q=2")
        #expect(api.image("https://image.tmdb.org/t/p/w1280/x.jpg", width: 480)?.absoluteString == "https://image.tmdb.org/t/p/w500/x.jpg")
        #expect(api.image("https://image.tmdb.org/t/p/w1280/x.jpg", width: 3840)?.absoluteString == "https://image.tmdb.org/t/p/original/x.jpg")
        #expect(api.image("https://cdn/x.jpg", width: 480)?.absoluteString == "https://cdn/x.jpg")
        #expect(api.image(nil, width: 1) == nil)
    }
}

@Suite struct ShelvesTests {
    private func wide(_ id: String, _ title: String = "") -> ExploreShelf {
        ExploreShelf(id: id, title: title.isEmpty ? id : title, items: [DiscoverItem(provider: "p", id: 1, kind: .movie, anime: false, title: "Т", available: false)], more: true)
    }
    private func home(_ shelves: String...) throws -> Home {
        let list = shelves.map { s in
            s == "continue" ? #"{"id":"continue","kind":"continue","title":"Продолжить","items":[{"title":{"id":"1","kind":"movie","title":"А"},"target":{"titleId":"1","positionMs":1,"durationMs":2,"state":"resume"}}]}"#
                : #"{"id":"\#(s)","kind":"titles","title":"\#(s)","items":[{"id":"1","kind":"movie","title":"А"}]}"#
        }
        return try APIClient.decoder.decode(Home.self, from: Data(#"{"spotlight":[],"shelves":[\#(list.joined(separator: ","))]}"#.utf8))
    }
    private func explore(_ s: [ExploreShelf]) -> Explore { Explore(enabled: true, spotlight: [], shelves: s, brands: [Brand(id: "b", name: "Б")]) }

    @Test func orderIsLikeOnTheSite() throws {
        let rows = HomeRow.mix(explore([wide("trending"), wide("for-you"), wide("because", "Похоже"), wide("movies-now"), wide("upcoming")]),
                               try home("continue", "added", "for-you", "Похоже", "list"))
        #expect(rows.map(\.id) == ["mine/continue", "explore/trending", "brands", "explore/for-you", "mine/list", "explore/because", "mine/added", "explore/movies-now", "explore/upcoming"])
    }
    @Test func oneHalfIsEnough() throws {
        #expect(HomeRow.mix(nil, try home("continue", "added", "list")).map(\.id) == ["mine/continue", "mine/added", "mine/list"])
        #expect(HomeRow.mix(explore([wide("trending"), wide("upcoming")]), nil).map(\.id) == ["explore/trending", "brands", "explore/upcoming"])
        #expect(HomeRow.mix(nil, nil).isEmpty)
        // Сезон — на виду, раньше библиотечных
        #expect(HomeRow.mix(explore([wide("trending"), wide("for-you"), wide("season"), wide("gems")]), try home("added")).map(\.id) == ["explore/trending", "brands", "explore/for-you", "explore/season", "mine/added", "explore/gems"])
        var films = explore([wide("trending"), wide("movies-out")])
        films.sagas = [Saga(id: "s", name: "Северный ветер", total: 5, watched: 2)]
        #expect(HomeRow.mix(films, nil).map(\.id) == ["explore/trending", "brands", "sagas", "explore/movies-out"])
    }
    @Test func whenToWait() throws {
        let now = try #require(Calendar.current.date(from: DateComponents(year: 2026, month: 12, day: 23)))
        let soon = Premiere(showing: true, cinema: "2026-12-03", home: "2027-01-14", waiting: false)
        #expect(soon.when(now: now) == "Выйдет 14 января" && soon.line(now: now) == "Пока только в\(Format.nb)кино · Выйдет 14 января")
        #expect(Premiere(showing: true, cinema: "2026-12-03", waiting: false).when(now: now) == "В\(Format.nb)кино с\(Format.nb)3 декабря")
        #expect(Premiere(showing: false, cinema: "2028-02-01", waiting: false).when(now: now).contains("2028"))
    }
    @Test func sagaKnowsTheNextPart() throws {
        let part = { (id: Int, watched: Bool) in #"{"item":{"provider":"tmdb","id":\#(id),"kind":"movie","anime":false,"title":"Часть \#(id)","genres":[],"available":true},"date":null,"out":true,"watched":\#(watched),"progress":0}"# }
        let s = try APIClient.decoder.decode(Saga.self, from: Data(#"{"id":"s","name":"С","total":3,"watched":1,"next":\#(part(2, false)),"parts":[\#(part(1, true)),\#(part(2, false)),\#(part(3, false))]}"#.utf8))
        #expect(s.nextIndex == 1 && s.begun && s.seen == "Посмотрено 1 из\(Format.nb)3")
    }
    @Test func ownShelvesGoAfterTheUsual() throws {
        func own(_ id: String, _ items: String) throws -> OwnRow {
            try APIClient.decoder.decode(OwnRow.self, from: Data(#"{"shelf":{"id":"\#(id)","title":"Т","section":"movies","source":"server","query":"dubbed=true","home":true},"items":[\#(items)],"more":false}"#.utf8))
        }
        let rows = HomeRow.mix(explore([wide("trending"), wide("for-you"), wide("movies-now")]), try home("continue", "added"), [try own("1", #"{"id":"1","kind":"movie","title":"А"}"#), try own("2", "")])
        // Пустая полка места не занимает
        #expect(rows.map(\.id) == ["mine/continue", "explore/trending", "brands", "explore/for-you", "own/1", "mine/added", "explore/movies-now"])
    }
}

@Suite struct CatalogFilterTests {
    /// Полка с сайта после правки в приложении не теряет того, чего здесь не выбрать.
    @Test func textIsLikeOnTheSite() {
        var f = CatalogFilter(.server, "genres=%D0%91%D0%BE%D0%B5%D0%B2%D0%B8%D0%BA%20%D0%B8+%D0%BF%D1%80%D0%B8%D0%BA%D0%BB%D1%8E%D1%87%D0%B5%D0%BD%D0%B8%D1%8F,%D0%94%D1%80%D0%B0%D0%BC%D0%B0&minutesFrom=90&minutesTo=&hdr=true&unplayed=true&yearTo=2009&sort=title&order=desc")
        #expect(f.genres == ["Боевик и приключения", "Драма"] && f.length == "90-" && f.unseen && f.years == .init(from: nil, to: 2009) && f.other == ["hdr": "true"])
        #expect(CatalogFilter(.server, f.text) == f)
        f.toggle(without: "Драма")
        #expect(f.params["genres"] == "Боевик и приключения" && f.params["withoutGenres"] == "Драма" && f.params["hdr"] == "true")
        #expect(f.cleared.params == ["sort": "title", "order": "desc"] && f.cleared.isEmpty && !f.isEmpty)
    }
    @Test func twoCataloguesSpeakDifferently() {
        var f = CatalogFilter(.all)
        (f.countries, f.unseen, f.length, f.minRating) = (["JP"], true, "30-50", "7")
        #expect(f.params == ["country": "JP", "unseen": "true", "minutesFrom": "30", "minutesTo": "50", "minRating": "7"])
        #expect(CatalogFilter(.server, "countries=JP,KR&unplayed=true").countries == ["JP", "KR"])
    }
    /// Сервер постарше понимает только один жанр и один год.
    @Test func oldServer() {
        var f = CatalogFilter(.all)
        (f.genres, f.years) = (["18"], .init(from: 2024, to: 2024))
        #expect(f.query(old: true)["genre"] == "18" && f.query(old: true)["year"] == "2024" && f.query()["genre"] == nil)
        #expect(CatalogFilter.spans(now: 2026, single: true).allSatisfy { $0.from == $0.to })
    }
    @Test func chipsAndName() {
        var fields = CatalogFields()
        fields.genres = [.init(value: "1", name: "Драма"), .init(value: "2", name: "Комедия")]
        var f = CatalogFilter(.all, "genres=1,2&withoutGenres=3&yearFrom=1990&yearTo=1999&country=SU&studio=meridian")
        #expect(f.chips(fields).map(\.name) == ["Драма", "Комедия", "Кроме: 3", "90-е", "СССР", "Студия"])
        #expect(f.title(fields) == "Драма, комедия, 90-е")
        for _ in 0..<6 { f = f.chips(fields)[0].without }
        #expect(f.isEmpty)
        #expect(CatalogFilter.spans(now: 2026).map(Format.years) == ["2026", "2025", "2024", "2020-е", "2010-е", "2000-е", "90-е", "80-е", "До\(Format.nb)1979"])
    }
    @Test func onlyWhatTheProviderCan() {
        let e = ExploreFields(genres: [], countries: [], status: false)
        #expect(!CatalogFields(e, .movies, kinds: false).status && CatalogFields(e, .movies, kinds: false).kinds.isEmpty && CatalogFields(e, .anime, kinds: false).lengths.map(\.value) == ["-30", "30-50", "50-"])
        #expect(CatalogFilter.personal("because") && CatalogFilter.anyKind("trending", .all) && !CatalogFilter.anyKind("movies-now", .all) && !CatalogFilter.anyKind("all", .anime))
    }
    @Test func about() {
        #expect(Found(n: 12_345, exact: false).name == "Около\(Format.nb)12\(Format.nb)300" && Found(n: 3, exact: true).show == "Показать 3\(Format.nb)тайтла" && Found(n: 0, exact: true).name == nil)
    }
}

/// Сервер решает, что показывать: новые поля необязательные, а выключенный модуль не оставляет следов.
@Suite struct ServerAbilityTests {
    private func me(_ roles: String, _ extra: String = "") throws -> Me {
        try APIClient.decoder.decode(Me.self, from: Data(#"""
        {"id":"u","name":"Мира","roles":[\#(roles)],"ownAgent":true\#(extra),"settings":{"audioLangs":["ru"],"audioStudios":[],"subtitleMode":"auto",
        "skip":{"recap":"ask","opening":"ask","ending":"ask","credits":"ask"},"autoplayNext":true,"quality":"original"}}
        """#.utf8))
    }

    @Test func oldServerKeepsEverything() throws {
        let admin = try me(#""viewer","admin""#), viewer = try me(#""viewer""#)
        #expect(admin.canDownload && admin.canFind && admin.canApprove && admin.canShareAgent && admin.canOwnAgent && !admin.canAsk)
        #expect(viewer.canAsk && viewer.usesRequests && !viewer.canFind && viewer.canOwnAgent)
        #expect(viewer.features == nil && viewer.canDelete == nil && viewer.safety == nil)
    }
    @Test func modulesOffHideFromEveryRole() throws {
        let off = #","features":{"downloads":false,"requests":false},"canDelete":true,"safety":true"#
        for roles in [#""viewer""#, #""viewer","finder""#, #""viewer","downloader","approver""#, #""viewer","admin""#] {
            let m = try me(roles, off)
            #expect(!m.canDownload && !m.canFind && !m.canAsk && !m.canApprove && !m.usesRequests && !m.canOwnAgent && !m.canShareAgent)
            #expect(m.canDelete == true && m.safety == true)
        }
    }
    @Test func modulesAreSeparate() throws {
        let asks = try me(#""viewer""#, #","features":{"downloads":false,"requests":true}"#), finds = try me(#""viewer","admin""#, #","features":{"downloads":true,"requests":false}"#)
        #expect(asks.canAsk && !asks.canFind && !asks.canOwnAgent)
        #expect(finds.canFind && finds.canDownload && !finds.canApprove && !finds.usesRequests)
    }
    /// Каталоги и аниме появились позже загрузок: сервер между ними о них молчит
    @Test func catalogsAndAnime() throws {
        let off = try me(#""viewer","admin""#, #","features":{"downloads":false,"requests":false,"catalogs":false,"anime":false}"#)
        let between = try me(#""viewer""#, #","features":{"downloads":false,"requests":false}"#), old = try me(#""viewer""#)
        #expect(!off.has(\.catalogs) && !off.has(\.anime))
        #expect(between.has(\.catalogs) && between.has(\.anime) && old.has(\.catalogs) && old.has(\.anime))
        let fields = ExploreFields(genres: [], countries: [], status: true)
        #expect(CatalogFields(fields, .all, kinds: true, anime: false).kinds.map(\.value) == ["movie", "series"])
        #expect(CatalogFields(fields, .all, kinds: true).kinds.count == 3)
    }
    @Test func signInWays() throws {
        let old = try APIClient.decoder.decode(AuthMethods.self, from: Data(#"{"serverName":"К","version":"1","password":true}"#.utf8))
        let new = try APIClient.decoder.decode(AuthMethods.self, from: Data(#"{"serverName":"К","version":"2","password":false,"demo":true,"local":true}"#.utf8))
        #expect(old.demo == nil && old.local == nil && new.demo == true && new.local == true)
    }

    private let title = Data(#"""
    {"id":"t","kind":"series","anime":true,"title":"Т","genres":[],"hasDub":true,"hasSubs":false,"inList":false,"watched":false,"available":true,"seasons":[],"dub":{"studio":"Тихая гавань","here":false},
     "follow":{"mode":"all","seasons":[],"action":"download","missing":3},
     "request":{"id":"q","title":{"id":"t","kind":"series","anime":true,"title":"Т","genres":[]},"user":{"id":"u","name":"Мира"},"seasons":[],"state":"pending","createdAt":"2026-12-20T10:00:00Z"},
     "dubs":[{"studioId":"a","studio":"А","here":{"season":1,"episode":3},"release":{"season":1,"episode":8},"all":true},{"studioId":"b","studio":"Б","release":{"season":1,"episode":8},"all":true}]}
    """#.utf8)
    @Test func leftoversOfModuleAreSkipped() throws {
        let all = try APIClient.decoder(for: nil).decode(TitleDetail.self, from: title), own = try APIClient.decoder(for: Features(downloads: false, requests: false)).decode(TitleDetail.self, from: title)
        #expect(all.follow != nil && all.request != nil && all.dubs.count == 2 && all.card.dub?.here == false)
        #expect(own.follow == nil && own.request == nil && own.card.dub == nil)
        #expect(own.dubs.compactMap(\.text) == ["озвучено до 3-й серии"])
        let here = String(decoding: title, as: UTF8.self).replacingOccurrences(of: #""here":false"#, with: #""here":true"#)
        #expect(try APIClient.decoder(for: Features(downloads: false, requests: false)).decode(TitleDetail.self, from: Data(here.utf8)).card.dub?.studio == "Тихая гавань")
    }

    private struct Refuses: Transport {
        func send(_: URLRequest) async throws -> (Data, Int) { (Data(#"{"error":{"code":"bad_login","message":"Имя или пароль не подошли"}}"#.utf8), 401) }
        func socket(_: URLRequest) -> any Socket { fatalError() }
    }
    /// Неверный пароль — слова сервера, а 401 на остальном — отозванный вход
    @Test func wrongPasswordIsNotRevokedSession() async {
        let api = APIClient(base: URL(string: "http://127.0.0.1")!, transport: Refuses())
        await #expect { try await api.call("POST", "/api/auth/local") } throws: { $0.localizedDescription == "Имя или пароль не подошли" }
        await #expect(throws: APIError.unauthorized) { try await api.call("GET", "/api/me") }
    }
    /// Молчит заданное число раз, потом отвечает
    private actor Sleepy: Transport {
        private(set) var asked: [TimeInterval] = []
        let silent: Int
        init(silent: Int) { self.silent = silent }
        func send(_ r: URLRequest) async throws -> (Data, Int) {
            asked.append(r.timeoutInterval)
            if asked.count <= silent { throw APIError.offline("Сервер не отвечает") }
            return (Data(#"["да"]"#.utf8), 200)
        }
        nonisolated func socket(_: URLRequest) -> any Socket { fatalError() }
    }
    /// Одно зависшее соединение при запуске — ещё не «сервер не отвечает»
    @Test func firstQuestionIsAskedTwice() async throws {
        let (once, never) = (Sleepy(silent: 1), Sleepy(silent: 9))
        let url = try #require(URL(string: "http://127.0.0.1"))
        #expect(try await APIClient(base: url, transport: once).first("/api/me") == ["да"])
        #expect(await once.asked.first == 6)
        #expect([400, 409, 500, 502, 503, 504].map { APIError.server(status: $0, code: "", message: "").isAway } == [false, false, false, true, true, true])
        await #expect(throws: APIError.offline("Сервер не отвечает")) { let _: [String] = try await APIClient(base: url, transport: never).first("/api/me") }
        #expect(await never.asked.count == 2)
    }
    @Test func complaintBody() throws {
        let c = Complaint(userId: "t", name: "Тимур", roomId: "r", text: "Слова")
        let j = try #require(try JSONSerialization.jsonObject(with: JSONEncoder().encode(c.body(.abuse))) as? [String: String])
        #expect(j == ["userId": "t", "roomId": "r", "text": "Слова", "reason": "abuse"])
        #expect(try JSONDecoder().decode([Blocked].self, from: Data(#"[{"id":"t","name":"Тимур"}]"#.utf8)).first?.avatarUrl == nil)
    }
}

/// Итоги года: сервер новее приложения и сервер старше его.
@Suite struct RecapTests {
    private func decode<T: Decodable>(_ type: T.Type, _ s: String) throws -> T { try APIClient.decoder.decode(type, from: Data(s.utf8)) }

    @Test func unknownLookIsAFact() throws {
        let r = try decode(Recap.self, #"""
        {"year":2026,"title":"Ваш 2026","новое":1,"season":null,"cards":[
          {"id":"weather","look":"погода","top":"Погода","value":"19 дождей","text":null,"art":null,"items":[],"bars":[],"facts":[{"name":"Под дождь","value":"Высота"}],"guess":null},
          {"id":"bare"},
          {"id":"five","look":"list","top":"","value":"Пятёрка","items":[{"titleId":"t","title":"Высота","poster":null,"note":null},{"сломано":1}],"guess":{"question":"?","options":["а","б"],"answer":7}},
          {"id":"genre","look":"bars","value":"Драма","bars":[{"name":"Драма","share":1,"note":"60 %"},{"name":"Нуар","share":0.4,"note":"24 %"}],"guess":{"question":"?","options":["а","б","в"],"answer":2}},
          {"id":"finale","look":"finale","value":"Ваш 2026"}]}
        """#)
        #expect(r.cards.map(\.look) == [.fact, .fact, .list, .bars, .finale] && r.season == nil && r.finale?.id == "finale")
        #expect(r.cards[0].value == "19 дождей" && r.cards[0].facts.map(\.value) == ["Высота"] && r.cards[0].art == nil)
        // Пустая строка — то же, что нет поля; вопрос без верного ответа не задаём
        #expect(r.cards[1].value == nil && r.cards[2].top == nil && r.cards[2].items.map(\.title) == ["Высота"] && r.cards[2].guess == nil)
        #expect(r.cards[3].bars[1].share == 0.4 && r.cards[3].guess?.answer == 2)
    }
    @Test func homeWithoutInvite() throws {
        #expect(try decode(Home.self, #"{"spotlight":[],"shelves":[]}"#).recap == nil)
        #expect(try decode(Home.self, #"{"spotlight":[],"shelves":[],"recap":null}"#).recap == nil)
        #expect(try decode(Home.self, #"{"spotlight":[],"shelves":[],"recap":{"year":"скоро"}}"#).recap == nil)
        let r = try decode(Home.self, #"{"spotlight":[],"shelves":[],"recap":{"year":2026,"title":"Ваш 2026","text":"Итоги года готовы","art":null}}"#).recap
        #expect(r?.year == 2026 && r?.art == nil)
    }
    @Test func shelfWithTabs() throws {
        func shelf(_ extra: String) throws -> ExploreShelf { try decode(ExploreShelf.self, #"{"id":"season","title":"Новогоднее кино","reason":"До Нового года 8 дней","items":[],"more":true\#(extra)}"#) }
        #expect(try shelf("").switches == nil && shelf(#","tabs":null,"choices":null"#).switches == nil)
        #expect(try shelf(#","tabs":[{"id":"season","title":"Всё"}]"#).switches == nil)
        let s = try shelf(#","tabs":[{"id":"season","title":"Всё"},{"id":"season-35","title":"Комедии"}]"#)
        #expect(s.switches?.map(\.id) == ["season", "season-35"] && s.choices == nil && s.reason == "До Нового года 8 дней")
        #expect(try shelf(#","choices":[{"id":"movies-short","title":"А"},{"id":"movies-long","title":"Б"}]"#).switches?.count == 2)
    }
    @Test func storyAsksFirst() {
        var ask = RecapCard()
        ask.guess = .init(question: "?", options: ["а", "б"], answer: 1)
        #expect(RecapStory([]) == nil)
        var s = RecapStory([RecapCard(), ask, RecapCard()])!
        s.back()
        #expect(s.at == 0 && s.guess == nil)
        s.next()
        #expect(s.at == 1 && s.guess != nil && s.choice == nil)
        s.pick(0); s.pick(1)
        // Первый ответ и остаётся; дальше — сама карточка, и только потом следующая
        #expect(s.choice == 0)
        s.next()
        #expect(s.at == 1 && s.guess == nil)
        s.next()
        #expect(s.last && !s.next() && s.at == 2)
        s.back()
        #expect(s.at == 1 && s.guess == nil)
    }
    @Test func numbersRunUp() {
        #expect(RecapCount.counts("214\u{A0}ч") && RecapCount.counts("9\u{A0}ч\u{A0}12\u{A0}мин") && !RecapCount.counts("Станция 7") && !RecapCount.counts("1984") && !RecapCount.counts("12 лет рабства") && RecapCount.counts("148", bare: true))
        #expect(RecapCount.at("9 ч 12 мин", 0.5) == "4 ч 6 мин" && RecapCount.at("214 ч", 1) == "214 ч" && RecapCount.at("214 ч", 0) == "0 ч")
    }
}

@Suite struct TopShelfTests {
    private func home(_ items: Int, spotlight: [Int] = []) throws -> Home {
        let card = { (i: Int) in "{\"id\":\"t\(i)\",\"kind\":\"movie\",\"anime\":false,\"title\":\"Т\(i)\",\"genres\":[],\"backdrop\":\"/api/images/\(i)\",\"hasDub\":false,\"hasSubs\":false,\"inList\":false,\"watched\":false}" }
        let target = { (i: Int) in "{\"titleId\":\"t\(i)\",\"episodeId\":\"e\(i)\",\"season\":2,\"episode\":5,\"positionMs\":60000,\"durationMs\":1140000,\"state\":\"resume\"}" }
        let begun = (0..<items).map { "{\"title\":\(card($0)),\"target\":\(target($0))}" }.joined(separator: ","), spot = spotlight.map { "{\"card\":\(card($0)),\"target\":\(target($0))}" }.joined(separator: ",")
        return try APIClient.decoder.decode(Home.self, from: Data("{\"spotlight\":[\(spot)],\"shelves\":[{\"id\":\"continue\",\"kind\":\"continue\",\"title\":\"Дальше\",\"items\":[\(begun)]}]}".utf8))
    }

    @Test func beginsWithTheBegun() throws {
        let c = TopShelf.cards(try home(5, spotlight: [1, 4, 9]), nil)
        // Начатое на витрине второй раз не показываем, даже если до полки оно не дошло
        #expect(c.map(\.id) == ["t0", "t1", "t2", "t9"])
        #expect(c[0].context == "Дальше" && c[0].text == "Т0\n2 сезон, 5 серия · осталось 18\u{A0}мин" && c[0].play == .play("t0", episode: "e0") && c[0].open == .title("t0"))
    }
    @Test func wideCards() throws {
        let d = { (id: Int, title: String?, available: Bool, frame: String?) in
            DiscoverItem(provider: "p", id: id, kind: .movie, anime: false, title: "Ф", backdropUrl: frame, titleId: title, available: available)
        }
        let c = TopShelf.cards(nil, Explore(enabled: true, spotlight: [d(1, "a", true, "x"), d(2, "b", false, "x"), d(3, nil, false, "x"), d(4, "c", true, nil)], shelves: [], brands: []))
        #expect(c.map(\.play) == [.play("a", episode: nil), nil, nil] && c.map(\.open) == [.title("a"), .title("b"), .find("p/movie/3")])
        #expect(TopShelf.cards(nil, nil).isEmpty)
    }
    /// Название накладывает сервер, и только на свой кадр; иначе оно идёт первой строкой описания
    @Test func nameOnTheFrame() throws {
        let api = APIClient(base: try #require(URL(string: "https://cinema.example")), token: "t")
        let card = { (frame: String, logo: String?) in
            let d = DiscoverItem(provider: "p", id: 1, kind: .movie, anime: false, title: "Ф", overview: "О", backdropUrl: frame, logo: logo, titleId: "a", available: true)
            return TopShelf.cards(nil, Explore(enabled: true, spotlight: [d], shelves: [], brands: []))[0]
        }
        let own = card("/api/images/1", "/api/images/2"), away = card("https://image.example/1.jpg", "/api/images/2"), bare = card("/api/images/1", nil)
        #expect(own.text == "О" && own.picture(api, width: 1920)?.query()?.contains("logo=2") == true)
        #expect([away, bare].allSatisfy { $0.text == "Ф\nО" && $0.picture(api, width: 1920)?.query()?.contains("logo") != true })
    }
    @Test func links() throws {
        for l: AppLink in [.title("a-1"), .play("a", episode: nil), .play("a", episode: "e_2"), .play("a", episode: "e", at: 754_000), .play("a", episode: nil, at: 0), .find("tmdb/movie/3")] { #expect(AppLink(l.url) == l) }
        for bad in ["dalycinema://title/a/b", "dalycinema://title/..%2Fme", "dalycinema://play/a?episode=..%2Fx", "dalycinema://find/a", "https://title/a", "dalycinema://watch/a?room=b"] {
            #expect(AppLink(try #require(URL(string: bad))) == nil, "\(bad)")
        }
        for t in ["-5", "1.5", "x", "", "99999999999999999999"] { #expect(AppLink(try #require(URL(string: "dalycinema://play/a?t=\(t)"))) == .play("a", episode: nil), "\(t)") }
    }
    @Test func linkServer() throws {
        let base = URL(string: "https://cinema.example")
        func elsewhere(_ q: String) throws -> Bool { AppLink.elsewhere(try #require(URL(string: "dalycinema://title/a\(q)")), base: base) }
        for same in ["", "?server=https%3A%2F%2Fcinema.example", "?server=https://CINEMA.example/", "?server=http%3A%2F%2Fcinema.example:80"] { #expect(try !elsewhere(same), "\(same)") }
        for other in ["?server=https%3A%2F%2Fother.example", "?server=https%3A%2F%2Fcinema.example%3A8500", "?server=", "?server=cinema.example"] { #expect(try elsewhere(other), "\(other)") }
    }
}
