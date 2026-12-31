package rest.daly.cinema.core

import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.temporal.ChronoUnit
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

// Те же случаи, что в apps/apple/Tests/CoreTests.swift. Фразы — русские: язык по умолчанию.

internal inline fun <reified T> read(json: String): T = Wire.json.decodeFromString(json)
private const val nb = Format.nb
private fun noon(year: Int, month: Int, day: Int): Instant = LocalDateTime.of(year, month, day, 12, 0).atZone(ZoneId.systemDefault()).toInstant()

class FormatTest {
    @Test fun whyRecommended() {
        fun item(extra: String) = read<DiscoverItem>("""{"provider":"tmdb","id":7,"kind":"movie","anime":false,"title":"Т","available":false,"genres":[]$extra}""")
        assertNull(item("").why)
        assertEquals("Ваш жанр: драма", item(""","match":null,"reason":"Ваш жанр: драма"""").why)
        assertEquals("Подходит на 87$nb% · Ваш жанр: драма", item(""","match":87,"reason":"Ваш жанр: драма"""").why)
    }
    @Test fun myShows() {
        fun text(extra: String): String {
            val s = read<MyShow>("""{"title":{"id":"t","kind":"series","anime":false,"title":"Т","genres":[],"liked":0,"addedAt":"2026-12-20T10:00:00Z"},$extra}""")
            val now = LocalDateTime.of(2026, 12, 23, 23, 50).atZone(ZoneId.systemDefault()).toInstant()
            return Format.show(s, now).let { "${it.sub} | ${it.note}" }.replace(nb, " ")
        }
        val target = """"target":{"titleId":"t","episodeId":"e","season":1,"episode":4,"positionMs":0,"durationMs":100,"state":"next"}"""
        assertEquals("1 сезон · 4 серия | Осталось 3 серии\nНовая серия завтра", text(""""left":3,"ready":3,$target,"next":{"season":1,"episode":7,"date":"2026-12-24"}"""))
        assertEquals("1 сезон · 4 серия | Осталась 21 серия, на сервере — 2", text(""""left":21,"ready":2,$target"""))
        assertEquals("2 сезон · 1 серия · на сервере нет | Осталась 1 серия", text(""""left":1,"ready":0,"target":null,"absent":{"season":2,"episode":1,"title":null,"date":"2026-12-20"}"""))
        assertEquals("Новая серия 2 сентября 2027 | 3 сезон · 1 серия", text(""""left":0,"ready":0,"next":{"season":3,"episode":1,"date":"2027-09-02"}"""))
        assertEquals("Вышедшее просмотрено | Дата новой серии неизвестна", text(""""left":0,"ready":0"""))
    }
    @Test fun longTitlesGetSmaller() = assertEquals(listOf(1.0, 0.78, 0.78, 0.58, 0.58), listOf(28, 29, 60, 61, 140).map { Format.headingScale("я".repeat(it)) })
    @Test fun words() {
        assertEquals(listOf("2${nb}сезона", "11${nb}серий", "21${nb}серия"), listOf(Format.seasons(2), Format.episodes(11), Format.episodes(21)))
        assertEquals(listOf("1:34", "1:02:03"), listOf(94_000, 3_723_000).map(Format::clock))
        assertEquals(listOf("1${nb}ч 58${nb}мин", "1${nb}мин"), listOf(7_080_000, 1000).map(Format::runtime))
        assertEquals(listOf("1,25×", "1×", "1,1×", "10×"), listOf(1.25f, 1f, 1.1f, 10f).map(Format::speed))
        assertEquals("1,4${nb}ГБ", Format.size(1_400_000_000))
        assertEquals("14,2${nb}ГБ", Format.size(14_200_000_000))
        assertEquals(listOf("0", "+150${nb}мс", "−1,2${nb}с"), listOf(0, 150, -1200).map(Format::offset))
        assertEquals("1–3, 5", Format.ranges(listOf(5, 3, 1, 2, 2)))
    }
    @Test fun playButton() {
        val t = PlayTarget("s", season = 2, episode = 7, positionMs = 92_000, durationMs = 1_450_000, state = PlayState.resume)
        assertEquals("Продолжить 2×07", Format.play(t))
        assertEquals("Смотреть снова", Format.play(t.copy(season = null, state = PlayState.rewatch)))
    }
    /** Прежний сервер о прошлом просмотре молчит: напоминать нечего */
    @Test fun recall() {
        fun target(extra: String) = read<PlayTarget>("""{"titleId":"s","season":2,"episode":7,"positionMs":690000,"durationMs":1450000,"state":"resume"$extra}""")
        assertNull(target("").recall)
        val t = target(""","recall":"2026-12-01T10:00:00.5Z"""")
        assertEquals("Вы остановились на${nb}12-й минуте: 2 сезон, 7 серия", Format.stopped(t))
        assertEquals("Дальше — 2 сезон, 7 серия", Format.stopped(t.copy(state = PlayState.next)))
        val at = t.recall!!
        assertTrue(!Format.longAgo(at, at.plus(13, ChronoUnit.DAYS)) && Format.longAgo(at, at.plus(15, ChronoUnit.DAYS)))
    }
    @Test fun datesInWords() {
        val now = noon(2026, 12, 23)
        assertEquals("только что", Format.ago(now.minusSeconds(20), now))
        assertEquals("22 октября 2026 г.", Format.ago(noon(2026, 10, 22), now).replace(Regex("\\p{Z}"), " "))
        assertEquals("3 декабря", Format.date(LocalDate.of(2026, 12, 3), year = false))
        val source = object : Lang.Source { override val all = listOf("ru"); override fun read(code: String) = "{}" }
        try {
            fun day(code: String): String { Lang.use(code, source); return Format.date(LocalDate.of(2026, 12, 3), year = false) }
            assertEquals(listOf("December 3", "3 грудня", "3. Dezember", "12月3日", "3 de diciembre"), listOf("en", "uk", "de", "ja", "es").map(::day))
            for (l in java.util.Locale.getAvailableLocales()) assertTrue("$l", day(l.toLanguageTag()).let { it.isNotEmpty() && "2026" !in it })
        } finally { Lang.use("ru", source) }
    }
    @Test fun tracks() {
        val a = AudioTrack("a", "ru", "Русский", studio = "Северные голоса", dubType = DubType.multi, codec = "eac3", channels = 6, offsetMs = -40)
        assertEquals("Северные голоса", Format.audioName(a))
        assertEquals("Русский · Многоголосая · E-AC-3 5.1 · сдвиг −40${nb}мс", Format.audioMeta(a))
        assertEquals("Японский · для слабослышащих", Format.subtitleName(SubtitleTrack("s", "ja", "Японский", format = SubtitleFormat.srt, sdh = true)))
    }
}

class ContractTest {
    @Test fun lenientDecoding() {
        val t = read<TitleCard>("""{"id":"1","kind":"podcast","title":"Т","addedAt":"2026-12-22T10:00:00.123456Z","genres":null,"новое":1,"myStatus":"новое"}""")
        assertTrue(t.kind == Kind.movie && t.genres.isEmpty() && !t.inList && !t.anime && t.myStatus == WatchStatus.unknown)
        assertEquals(listOf(Quality.p1080, Quality.original), read<PlaybackQualities>("""{"q":["1080","2160"]}""").q)
        assertEquals("\"1080\"", Wire.json.encodeToString(Quality.p1080))
    }
    @kotlinx.serialization.Serializable private class PlaybackQualities(val q: Lossy<Quality> = emptyList())

    @Test fun badItemsAreDropped() {
        val s = read<Shelf>("""{"id":"s","kind":"titles","title":"Полка","items":[{"id":"1","kind":"movie","title":"А"},{"сломано":true},null,7]}""")
        assertEquals(listOf("1"), (s.items as Shelf.Items.Titles).items.map { it.id })
        assertEquals(listOf("1"), read<Page<TitleCard>>("""{"items":[{"id":"1","kind":"movie","title":"А"},{"сломано":true}],"nextCursor":null}""").items.map { it.id })
        assertTrue(read<Page<TitleCard>>("{}").items.isEmpty())
    }
    @Test fun subtitleChoiceIsExplicit() {
        fun json(c: SubtitleChoice) = PlaybackRequest("t", subtitle = c, quality = Quality.p720, caps = ClientCaps("android", hdr = true)).json
        assertFalse("subtitleTrackId" in json(SubtitleChoice.ByPreference))
        assertEquals(JsonNull, json(SubtitleChoice.Off)["subtitleTrackId"])
        assertTrue(json(SubtitleChoice.Off).toString().contains("\"subtitleTrackId\":null"))
        val track = json(SubtitleChoice.Track("x"))
        assertEquals(JsonPrimitive("x"), track["subtitleTrackId"])
        assertEquals(setOf("titleId", "quality", "caps", "subtitleTrackId"), track.keys)
        assertTrue(track["quality"] == JsonPrimitive("720") && "maxHeight" !in track.getValue("caps").jsonObject)
    }
    @Test fun soundtrack() {
        fun of(json: String) = read<Soundtrack.Answer>(json).soundtrack
        assertNull(of("""{"soundtrack":null}""")); assertNull(of("{}"))
        val s = of("""{"soundtrack":{"id":"a1","playlist":false,"title":"Станция Сайто","artist":"Рэн Акияма","year":2023,"trackCount":24,"appUrl":"dalywave://play?type=album&id=a1&server=https%3A%2F%2Fwave.example","webUrl":"https://wave.example/album/a1","новое":1}}""")!!
        assertEquals("dalywave://play?type=album&id=a1&server=https%3A%2F%2Fwave.example", s.app)
        assertEquals("https://wave.example/album/a1", s.web)
        assertEquals("Станция Сайто — Рэн Акияма", s.name)
        // Чужая схема и обрывок адреса — не ссылка
        val odd = of("""{"soundtrack":{"id":"p1","title":"Плейлист","artist":null,"appUrl":"tel://112","webUrl":"/album/1"}}""")!!
        assertTrue(odd.app == null && odd.web == null && odd.name == "Плейлист")
    }
    @Test fun titleWithoutVideo() {
        val t = read<TitleDetail>("""{"id":"1","kind":"series","title":"Тихий архипелаг","available":false,"target":null,"versions":[],"seasons":[{"id":"s","number":1,"episodeCount":8}]}""")
        assertTrue(!t.available && t.rest.target == null && t.rest.versions.isEmpty() && t.rest.seasons.size == 1)
    }
    @Test fun titleFromOldServer() {
        assertFalse(read<TitleDetail>("""{"id":"1","kind":"movie","title":"Т"}""").available)
        val t = read<TitleDetail>("""{"id":"1","kind":"movie","title":"Т","target":{"titleId":"1","positionMs":0,"durationMs":9,"state":"start"},"versions":[{"id":"v","label":"1080p","height":1080,"codec":"hevc","sizeBytes":14200000000,"durationMs":9}]}""")
        assertTrue(t.available && t.rest.versions.first().let { !it.streaming && it.sizeBytes == 14_200_000_000 })
    }
    @Test fun myDubs() {
        fun text(json: String) = read<DubReach>("""{"studioId":"1","studio":"Маяк",$json}""").text?.replace(nb, " ")
        assertEquals("озвучено до 8-й серии", text(""""here":{"season":1,"episode":8},"release":null,"all":false"""))
        assertEquals("озвучено до 8-й серии, в раздачах — до 3-й серии 2-го сезона", text(""""here":{"season":1,"episode":8},"release":{"season":2,"episode":3},"all":true"""))
        assertEquals("озвучено всё, что вышло", text(""""here":{"season":1,"episode":12},"release":null,"all":true"""))
        assertEquals("озвучка есть в раздачах", text(""""here":null,"release":{"season":null,"episode":null},"all":false"""))
        val t = read<TitleDetail>("""{"id":"1","kind":"series","anime":true,"title":"Т","dub":{"studio":"Маяк","here":true},"dubs":[{"studioId":"1","studio":"Маяк","here":{"season":1,"episode":2},"release":null,"all":false}]}""")
        assertTrue(t.card.dub == DubMark("Маяк", true) && t.dubs.size == 1)
        val old = read<TitleDetail>("""{"id":"1","kind":"series","anime":true,"title":"Т"}""")
        assertTrue(old.dubs.isEmpty() && old.card.dub == null)
    }
    @Test fun animeDetails() {
        val t = read<TitleDetail>("""{"id":"1","kind":"series","anime":true,"title":"Станция Сайто","myStatus":"paused","myScore":8,"animeInfo":{"format":"TV","source":"MANGA","status":"RELEASING","announced":false,"studios":["Kawa"],"episodes":null,"next":{"airsAt":"2026-12-24T14:30:00Z","season":null,"episode":14},"characters":[{"name":"Сайто","imageUrl":null,"main":true,"actor":{"personId":null,"name":"Харуто Иноуэ","photoUrl":null}},{"сломано":1}],"fillers":2}}""")
        assertTrue(t.card.myStatus == WatchStatus.paused && t.card.myScore == 8 && t.anime?.next?.episode == 14)
        assertEquals(listOf("Сайто"), t.anime?.characters?.map { it.name })
        // Прежний сервер ничего из этого не знает
        val old = read<TitleDetail>("""{"id":"1","kind":"series","anime":true,"title":"Т","animeInfo":{"next":7}}""")
        assertTrue(old.anime == null && old.card.myStatus == null)
        val e = read<Episode>("""{"id":"e","season":1,"number":3,"filler":true}""")
        assertTrue(e.filler == true && e.recap == null)
        val s = read<AnimeSchedule>("""{"ready":true,"items":[{"airsAt":"2026-12-24T14:30:00Z","episode":3,"format":"TV","mine":true,"here":false,"item":{"provider":"anilist","id":1,"kind":"series","anime":true,"title":"Т"}}]}""")
        assertTrue(s.items.single().let { it.mine && !it.here })
    }
    @Test fun discoverAndReleases() {
        val d = read<DiscoverResult>("""{"items":[{"provider":"p","id":7,"kind":"movie","anime":false,"title":"Тихий маяк","originalTitle":null,"year":2021,"overview":null,"posterUrl":null,"titleId":null},{"provider":"p","id":7,"kind":"series","anime":true,"title":"Маяк","titleId":"t"}]}""").items
        assertTrue(d.size == 2 && d[1].titleId == "t")
        assertNotEquals(d[0].key, d[1].key)

        val json = """
        {"items":[{"id":"a","title":"Quiet Archipelago S02","indexer":"Архив","sizeBytes":14200000000,"seeders":84,"leechers":2,"publishedAt":"2026-12-01T00:00:00Z","height":1080,"codec":"hevc","langs":["ru"],"studios":["Тихая студия"],"source":"magnet:?x","seasons":[2],"episodes":{"from":1,"to":8},"recommended":true},
                  {"id":"b","title":"Quiet Archipelago","indexer":"Витрина","sizeBytes":0,"seeders":null,"langs":["ru","en"],"studios":[],"source":"https://example.org/b.torrent","seasons":[3,1,2],"episodes":null}],
         "failed":[{"indexer":"Полка","error":"Не отвечает"}],"indexers":3}"""
        val r = read<ReleaseList>(json)
        assertTrue(r.indexers == 3 && r.failed.first().indexer == "Полка" && r.items.map { it.recommended } == listOf(true, false))
        val i = read<Inside>("""{"state":"checked","container":"MKV","codec":"hevc","bitrate":5400000,"files":12,"audio":[{"lang":"ru","voice":"dub","studio":"Тихая студия","channels":6,"outer":false},{"lang":null,"name":"Двое у окна","channels":2,"outer":true}],"subs":[{"lang":"ru","forced":true},{"lang":"ru","forced":false}]}""")
        assertEquals("MKV · HEVC · 5,4${nb}Мбит/с · 12${nb}видео", Format.insideFile(i))
        assertEquals(listOf("Русский: Дубляж, Тихая студия · 5.1", "Язык не указан: Двое у окна · 2.0 · отдельный файл"), i.audio.map(Format::insideSound))
        assertEquals("Субтитры: русский", Format.insideSubs(i))

        assertNull(LiveEvent.of("source", "{}", TitleRelease.serializer()))
        assertEquals(r.items, (LiveEvent.of("items", json, TitleRelease.serializer()) as LiveEvent.Items).items)
        assertEquals(LiveEvent.Look(2, 9), LiveEvent.of("look", """{"done":2,"total":9}""", TitleRelease.serializer()))
        assertThrows(ApiError.BadResponse::class.java) { LiveEvent.of("items", "{}", TitleRelease.serializer()) }

        val (a, b) = r.items
        assertEquals(listOf("1080p", ""), listOf(a, b).map(Format::releaseQuality))
        assertEquals(listOf("2 сезон, серии 1–8", "сезоны 1–3"), listOf(a, b).map(Format::releaseScope))
        assertEquals(listOf("Тихая студия", "русский, английский"), listOf(a, b).map(Format::releaseVoices))
        assertEquals(listOf("14,2${nb}ГБ · 84${nb}раздающих · Архив", "Витрина"), listOf(a, b).map(Format::releaseMeta))
        val x = b.copy(sd = true, rip = "DVDRip", voice = "dub", original = true, subs = listOf("ru"), studios = listOf("Северные голоса"))
        assertEquals("SD · DVDRip", Format.releaseQuality(x))
        assertEquals("Дубляж, Северные голоса · оригинал · субтитры: русский", Format.releaseVoices(x))
    }
    @Test fun explorePage() {
        val e = read<Explore>("""
        {"enabled":true,"spotlight":[{"provider":"tmdb","id":1,"kind":"series","anime":false,"title":"Соляная дорога","originalTitle":"Salt Road","year":2022,"overview":"Караван","posterUrl":"https://x/p.jpg","backdropUrl":"https://x/b.jpg","rating":7.7,"genres":["История"],"titleId":"t","available":true,"reason":null}],
         "shelves":[{"id":"trending","title":"Сейчас смотрят","reason":null,"items":[{"provider":"anilist","id":2,"kind":"movie","anime":true,"title":"Зимний сад"},{"сломано":1}],"more":true}],
         "brands":[{"id":"a","name":"Meridian","logoUrl":null}],"новое":1}""")
        assertTrue(e.enabled && e.shelves[0].more && e.shelves[0].items.map { it.title } == listOf("Зимний сад") && !e.shelves[0].items[0].available && e.brands[0].logoUrl == null)
        val c = TitleCard(e.spotlight[0])
        assertTrue(c.id == "t" && c.backdrop == "https://x/b.jpg" && c.genres == listOf("История") && c.rating == 7.7 && !c.hasDub)
        assertEquals(4, read<ExplorePage>("""{"title":"Meridian","items":[],"page":2,"pages":4}""").pages)
    }
    @Test fun downloadStates() {
        val d = read<List<Download>>("""[{"id":"1","state":"watch","keep":false,"titleId":"t"},{"id":"2","state":"error","error":"Нет участников"},{"id":"3","state":"новое"}]""")
        assertEquals(listOf(DownloadState.watch, DownloadState.error, DownloadState.unknown), d.map { it.state })
        assertTrue(d[0].keep == false && d[1].keep == null)
    }
    @Test fun rolesForDownloads() {
        fun me(vararg r: Role) = Me("1", name = "Мира", roles = r.toList(), settings = UserSettings())
        assertTrue(!me(Role.viewer).canDownload && me(Role.viewer, Role.downloader).canDownload && me(Role.admin).canDownload)
        assertTrue(me(Role.viewer, Role.finder).let { it.canFind && !it.canDownload && !it.canAsk })
        assertTrue(me(Role.viewer).canAsk && !me(Role.viewer).canFind && me(Role.downloader).canFind)
        assertTrue(!me(Role.downloader).canApprove && me(Role.approver).canApprove && me(Role.admin).canApprove)
        assertFalse(me(Role.viewer).copy(limits = Me.Limits(0)).canAsk)
    }
    @Test fun spoilers() {
        fun e(at: Int?, watched: Boolean) = Episode("e", 1, 7, "Поезд без окон", "О туннеле", available = true, hasDub = true, positionMs = at, watched = watched)
        assertTrue(e(null, false).unseen && e(0, false).unseen && !e(5_000, false).unseen && !e(0, true).unseen)
        assertEquals("7. Поезд без окон", Format.heading(e(0, false)))
        assertEquals("Серия 7", Format.heading(e(0, false).bare))
        assertNull(e(0, false).bare.overview)
        assertEquals("1 сезон, 7 серия", Format.episode(e(0, false).bare))
        fun t(id: String?, at: Int, s: PlayState) = PlayTarget("t", id, positionMs = at, durationMs = 9, state = s)
        assertTrue(t("e", 0, PlayState.next).unseen && t("e", 0, PlayState.start).unseen && !t("e", 5, PlayState.resume).unseen && !t("e", 0, PlayState.rewatch).unseen && !t(null, 0, PlayState.start).unseen)
        val aired = Episode("e", 1, 7, airDate = "2026-12-24")
        assertTrue(aired.aired(Instant.parse("2026-12-24T00:00:00Z")) && !aired.aired(Instant.parse("2026-12-23T23:59:00Z")) && aired.copy(airDate = null).aired())
    }
    @Test fun glance() {
        val card = """{"id":"t","kind":"movie","anime":false,"title":"Зимний сад","genres":[],"hasDub":true,"hasSubs":false,"inList":false,"watched":false}"""
        val g = read<Glance>("""{"card":$card,"target":null,"trailer":{"url":"/api/trailers/f","durationMs":null}}""")
        assertTrue(g.target == null && g.trailer?.url == "/api/trailers/f" && g.card.title == "Зимний сад")
        assertNull(read<Glance>("""{"card":$card}""").trailer)
    }
    @Test fun collections() {
        val c = read<CollectionDetail>("""{"id":"c","title":"Зимнее","shared":true,"count":2,"items":[{"id":"1","kind":"movie","title":"А"},{"сломано":1}]}""")
        assertTrue(c.card.shared && !c.card.mine && c.items.map { it.id } == listOf("1"))
    }
    @Test fun quietHours() {
        val n = NotifySettings(listOf("episode")).set(listOf("friend", "invite"), on = false)
        assertTrue(!n.wants(listOf("friend")) && n.wants(listOf("friend", "advice")) && n.set(listOf("friend", "episode"), on = true).off == listOf("invite"))
        assertEquals("07:05", NotifySettings.clock(NotifySettings.minutes("7:05")))
    }
}

class ShelvesTest {
    private fun wide(id: String, title: String = id) = ExploreShelf(id, title, items = listOf(DiscoverItem("p", 1, Kind.movie, title = "Т")), more = true)
    private fun home(vararg shelves: String): Home = read("""{"spotlight":[],"shelves":[${shelves.joinToString(",") { s ->
        if (s == "continue") """{"id":"continue","kind":"continue","title":"Продолжить","items":[{"title":{"id":"1","kind":"movie","title":"А"},"target":{"titleId":"1","positionMs":1,"durationMs":2,"state":"resume"}}]}"""
        else """{"id":"$s","kind":"titles","title":"$s","items":[{"id":"1","kind":"movie","title":"А"}]}"""
    }}]}""")
    private fun explore(vararg s: ExploreShelf) = Explore(true, shelves = s.toList(), brands = listOf(Brand("b", "Б")))
    private fun ids(e: Explore?, h: Home?, own: List<OwnRow>? = null) = HomeRow.mix(e, h, own).map { it.id }

    @Test fun orderIsLikeOnTheSite() = assertEquals(
        listOf("mine/continue", "explore/trending", "brands", "explore/for-you", "mine/list", "explore/because", "mine/added", "explore/movies-now", "explore/upcoming"),
        ids(explore(wide("trending"), wide("for-you"), wide("because", "Похоже"), wide("movies-now"), wide("upcoming")), home("continue", "added", "for-you", "Похоже", "list")),
    )
    @Test fun oneHalfIsEnough() {
        assertEquals(listOf("mine/continue", "mine/added", "mine/list"), ids(null, home("continue", "added", "list")))
        assertEquals(listOf("explore/trending", "brands", "explore/upcoming"), ids(explore(wide("trending"), wide("upcoming")), null))
        assertTrue(ids(null, null).isEmpty())
        // Сезон — на виду, раньше библиотечных
        assertEquals(listOf("explore/trending", "brands", "explore/for-you", "explore/season", "mine/added", "explore/gems"), ids(explore(wide("trending"), wide("for-you"), wide("season"), wide("gems")), home("added")))
        val films = explore(wide("trending"), wide("movies-out")).copy(sagas = listOf(Saga("s", "Северный ветер", total = 5, watched = 2)))
        assertEquals(listOf("explore/trending", "brands", "sagas", "explore/movies-out"), ids(films, null))
    }
    @Test fun slides() {
        val item = DiscoverItem("p", 1, Kind.movie, title = "Т")
        assertEquals(listOf("p/movie/1"), Slide.all(Explore(spotlight = listOf(item)), home()).map { it.id })
        val mine = Spotlight(TitleCard(id = "t", kind = Kind.movie, title = "А"), PlayTarget("t", positionMs = 0, durationMs = 1, state = PlayState.start))
        assertEquals(listOf("А"), Slide.all(Explore(), Home(listOf(mine))).map { it.card.title })
    }
    @Test fun whenToWait() {
        val now = noon(2026, 12, 23)
        val soon = Premiere(true, "2026-12-03", "2027-01-14")
        assertEquals("Выйдет 14 января", soon.date(now))
        assertEquals("Пока только в${nb}кино · Выйдет 14 января", soon.line(now))
        assertEquals("В${nb}кино с${nb}3 декабря", Premiere(true, "2026-12-03").date(now))
        assertTrue("2028" in Premiere(false, "2028-02-01").date(now))
    }
    @Test fun sagaKnowsTheNextPart() {
        fun part(id: Int, watched: Boolean) = """{"item":{"provider":"tmdb","id":$id,"kind":"movie","anime":false,"title":"Часть $id","genres":[],"available":true},"date":null,"out":true,"watched":$watched,"progress":0}"""
        val s = read<Saga>("""{"id":"s","name":"С","total":3,"watched":1,"next":${part(2, false)},"parts":[${part(1, true)},${part(2, false)},${part(3, false)}]}""")
        assertTrue(s.nextIndex == 1 && s.begun && s.seen == "Посмотрено 1 из${nb}3")
        assertNull(s.copy(next = null).nextIndex)
    }
    @Test fun ownShelvesGoAfterTheUsual() {
        fun own(id: String, items: String) = read<OwnRow>("""{"shelf":{"id":"$id","title":"Т","section":"movies","source":"server","query":"dubbed=true","home":true},"items":[$items],"more":false}""")
        val rows = ids(explore(wide("trending"), wide("for-you"), wide("movies-now")), home("continue", "added"), listOf(own("1", """{"id":"1","kind":"movie","title":"А"}"""), own("2", "")))
        // Пустая полка места не занимает
        assertEquals(listOf("mine/continue", "explore/trending", "brands", "explore/for-you", "own/1", "mine/added", "explore/movies-now"), rows)
        assertTrue(own("1", "").shelf.filter.dubbed)
    }
}

class CatalogFilterTest {
    private val all = CatalogFilter.Source.all
    private val server = CatalogFilter.Source.server

    /** Полка с сайта после правки в приложении не теряет того, чего здесь не выбрать */
    @Test fun textIsLikeOnTheSite() {
        val f = CatalogFilter(server, "genres=%D0%91%D0%BE%D0%B5%D0%B2%D0%B8%D0%BA%20%D0%B8+%D0%BF%D1%80%D0%B8%D0%BA%D0%BB%D1%8E%D1%87%D0%B5%D0%BD%D0%B8%D1%8F,%D0%94%D1%80%D0%B0%D0%BC%D0%B0&minutesFrom=90&minutesTo=&hdr=true&unplayed=true&yearTo=2009&sort=title&order=desc")
        assertEquals(listOf("Боевик и приключения", "Драма"), f.genres)
        assertTrue(f.length == "90-" && f.unseen && f.years == CatalogFilter.Years(null, 2009) && f.other == mapOf("hdr" to "true"))
        assertEquals(f, CatalogFilter(server, f.text))
        val g = f.toggleWithout("Драма")
        assertTrue(g.params["genres"] == "Боевик и приключения" && g.params["withoutGenres"] == "Драма" && g.params["hdr"] == "true")
        assertEquals(mapOf("sort" to "title", "order" to "desc"), g.cleared.params)
        assertTrue(g.cleared.isEmpty && !g.isEmpty)
        assertEquals(CatalogFilter(server), CatalogFilter(server, "genres=%D0%9"))
        assertEquals("a=%D0%B1%2C%20x", CatalogFilter.text(mapOf("a" to "б, x")))
    }
    @Test fun twoCataloguesSpeakDifferently() {
        val f = CatalogFilter(all, countries = listOf("JP"), unseen = true, length = "30-50", minRating = "7")
        assertEquals(mapOf("country" to "JP", "unseen" to "true", "minutesFrom" to "30", "minutesTo" to "50", "minRating" to "7"), f.params)
        assertEquals(listOf("JP", "KR"), CatalogFilter(server, "countries=JP,KR&unplayed=true").countries)
    }
    /** Сервер постарше понимает только один жанр и один год */
    @Test fun oldServer() {
        val f = CatalogFilter(all, genres = listOf("18"), years = CatalogFilter.Years(2024, 2024))
        assertTrue(f.query(old = true)["genre"] == "18" && f.query(old = true)["year"] == "2024" && f.query()["genre"] == null)
        assertTrue(CatalogFilter.spans(2026, single = true).all { it.from == it.to })
    }
    @Test fun chipsAndName() {
        val fields = CatalogFields(genres = listOf(CatalogFields.Choice("1", "Драма"), CatalogFields.Choice("2", "Комедия")))
        var f = CatalogFilter(all, "genres=1,2&withoutGenres=3&yearFrom=1990&yearTo=1999&country=SU&studio=meridian")
        assertEquals(listOf("Драма", "Комедия", "Кроме: 3", "90-е", "СССР", "Студия"), f.chips(fields).map { it.name })
        assertEquals("Драма, комедия, 90-е", f.title(fields))
        repeat(6) { f = f.chips(fields)[0].without }
        assertTrue(f.isEmpty)
        assertEquals(listOf("2026", "2025", "2024", "2020-е", "2010-е", "2000-е", "90-е", "80-е", "До${nb}1979"), CatalogFilter.spans(2026).map(Format::years))
    }
    @Test fun onlyWhatTheProviderCan() {
        val e = ExploreFields(countries = listOf("JP", "FR", "SU"))
        assertTrue(CatalogFields(e, Scope.movies, kinds = false).let { !it.status && it.kinds.isEmpty() && it.countries.map { c -> c.name } == listOf("СССР", "Франция", "Япония") })
        assertEquals(listOf("-30", "30-50", "50-"), CatalogFields(e, Scope.anime, kinds = false).lengths.map { it.value })
        assertTrue(CatalogFilter.personal("because") && CatalogFilter.anyKind("trending", Scope.all) && !CatalogFilter.anyKind("movies-now", Scope.all) && !CatalogFilter.anyKind("all", Scope.anime))
        val own = CatalogFields(Facets(listOf(Facets.Value("Меч, магия", "Меч, магия")), audioLangs = listOf(Facets.Value("ja", "?"))), Scope.series)
        assertTrue(own.genres[0].value == "Меч%2C магия" && own.langs[0].name == "Японский" && own.status && own.dubbed)
    }
    @Test fun about() {
        assertEquals("Около${nb}12${nb}300", Found(12_345, exact = false).name)
        assertEquals("Показать 3${nb}тайтла", Found(3, exact = true).show)
        assertNull(Found(0, exact = true).name)
    }
}

/** Сервер решает, что показывать: новые поля необязательные, а выключенный модуль не оставляет следов */
class ServerAbilityTest {
    private fun me(roles: String, extra: String = ""): Me = read("""
        {"id":"u","name":"Мира","roles":[$roles],"ownAgent":true$extra,"settings":{"audioLangs":["ru"],"audioStudios":[],"subtitleMode":"auto",
        "skip":{"recap":"ask","opening":"ask","ending":"ask","credits":"ask"},"autoplayNext":true,"quality":"original"}}""")

    @Test fun oldServerKeepsEverything() {
        val admin = me(""""viewer","admin""""); val viewer = me(""""viewer"""")
        assertTrue(admin.canDownload && admin.canFind && admin.canApprove && admin.canShareAgent && admin.canOwnAgent && !admin.canAsk)
        assertTrue(viewer.canAsk && viewer.usesRequests && !viewer.canFind && viewer.canOwnAgent)
        assertTrue(viewer.features == null && viewer.canDelete == null && viewer.safety == null)
    }
    @Test fun modulesOffHideFromEveryRole() {
        for (roles in listOf(""""viewer"""", """"viewer","finder"""", """"viewer","downloader","approver"""", """"viewer","admin"""")) {
            val m = me(roles, ""","features":{"downloads":false,"requests":false},"canDelete":true,"safety":true""")
            assertTrue(!m.canDownload && !m.canFind && !m.canAsk && !m.canApprove && !m.usesRequests && !m.canOwnAgent && !m.canShareAgent)
            assertTrue(m.canDelete == true && m.safety == true)
        }
    }
    @Test fun modulesAreSeparate() {
        val asks = me(""""viewer"""", ""","features":{"downloads":false,"requests":true}"""); val finds = me(""""viewer","admin"""", ""","features":{"downloads":true,"requests":false}""")
        assertTrue(asks.canAsk && !asks.canFind && !asks.canOwnAgent)
        assertTrue(finds.canFind && finds.canDownload && !finds.canApprove && !finds.usesRequests)
    }
    /** Каталоги и аниме появились позже загрузок: сервер между ними о них молчит */
    @Test fun catalogsAndAnime() {
        val off = me(""""viewer","admin"""", ""","features":{"downloads":false,"requests":false,"catalogs":false,"anime":false}""")
        val between = me(""""viewer"""", ""","features":{"downloads":false,"requests":false}"""); val old = me(""""viewer"""")
        assertTrue(!off.has(Features::catalogs) && !off.has(Features::anime))
        assertTrue(listOf(between, old).all { it.has(Features::catalogs) && it.has(Features::anime) })
        assertEquals(listOf("movie", "series"), CatalogFields(ExploreFields(), Scope.all, kinds = true, anime = false).kinds.map { it.value })
        assertEquals(3, CatalogFields(ExploreFields(), Scope.all, kinds = true).kinds.size)
    }
    @Test fun signInWays() {
        val old = read<AuthMethods>("""{"serverName":"К","version":"1","password":true}"""); val new = read<AuthMethods>("""{"serverName":"К","version":"2","password":false,"demo":true,"local":true}""")
        assertTrue(old.demo == null && old.local == null && new.demo == true && new.local == true)
    }

    private val title = """
    {"id":"t","kind":"series","anime":true,"title":"Т","genres":[],"hasDub":true,"hasSubs":false,"inList":false,"watched":false,"available":true,"seasons":[],"dub":{"studio":"Тихая гавань","here":false},
     "follow":{"mode":"all","seasons":[],"action":"download","missing":3},
     "request":{"id":"q","title":{"id":"t","kind":"series","anime":true,"title":"Т","genres":[]},"user":{"id":"u","name":"Мира"},"seasons":[],"state":"pending","createdAt":"2026-12-20T10:00:00Z"},
     "dubs":[{"studioId":"a","studio":"А","here":{"season":1,"episode":3},"release":{"season":1,"episode":8},"all":true},{"studioId":"b","studio":"Б","release":{"season":1,"episode":8},"all":true}]}"""
    @Test fun leftoversOfModuleAreSkipped() {
        val all = read<TitleDetail>(title).without(null); val own = all.without(Features(downloads = false, requests = false))
        assertTrue(all.follow != null && all.request != null && all.dubs.size == 2 && all.card.dub?.here == false)
        assertTrue(own.follow == null && own.request == null && own.card.dub == null)
        assertEquals(listOf("озвучено до 3-й серии"), own.dubs.map { it.text })
        assertNotNull(read<TitleDetail>(title.replace("\"here\":false", "\"here\":true")).without(Features(downloads = false, requests = false)).card.dub)
        assertEquals(all, all.without(Features()))
    }
    @Test fun complaintBody() {
        val c = Complaint("t", "Тимур", roomId = "r", text = "Слова")
        assertEquals(body("userId" to "t", "roomId" to "r", "text" to "Слова", "reason" to "abuse"), c.body(Complaint.Reason.abuse))
        assertEquals(setOf("userId", "reason"), Complaint("t", "Тимур").body(Complaint.Reason.spam).keys)
        assertNull(read<List<Blocked>>("""[{"id":"t","name":"Тимур"}]""").first().avatarUrl)
    }
}

/** Итоги года: сервер новее приложения и сервер старше его */
class RecapTest {
    @Test fun unknownLookIsAFact() {
        val r = read<Recap>("""
        {"year":2026,"title":"Ваш 2026","новое":1,"season":null,"cards":[
          {"id":"weather","look":"погода","top":"Погода","value":"19 дождей","text":null,"art":null,"items":[],"bars":[],"facts":[{"name":"Под дождь","value":"Высота"}],"guess":null},
          {"id":"bare"},
          {"id":"five","look":"list","top":"","value":"Пятёрка","items":[{"titleId":"t","title":"Высота","poster":null,"note":null},{"сломано":1}],"guess":{"question":"?","options":["а","б"],"answer":7}},
          {"id":"genre","look":"bars","value":"Драма","bars":[{"name":"Драма","share":1,"note":"60 %"},{"name":"Нуар","share":0.4,"note":"24 %"}],"guess":{"question":"?","options":["а","б","в"],"answer":2}},
          {"id":"finale","look":"finale","value":"Ваш 2026"}]}""")
        assertEquals(listOf(RecapCard.Look.fact, RecapCard.Look.fact, RecapCard.Look.list, RecapCard.Look.bars, RecapCard.Look.finale), r.cards.map { it.look })
        assertTrue(r.season == null && r.finale?.id == "finale")
        assertTrue(r.cards[0].value == "19 дождей" && r.cards[0].facts.map { it.value } == listOf("Высота") && r.cards[0].art == null)
        // Пустая строка — то же, что нет поля; вопрос без верного ответа не задаём
        assertTrue(r.cards[1].value == null && r.cards[2].top == null && r.cards[2].items.map { it.title } == listOf("Высота") && r.cards[2].guess == null)
        assertTrue(r.cards[3].bars[1].share == 0.4 && r.cards[3].guess?.answer == 2)
    }
    @Test fun homeWithoutInvite() {
        assertNull(read<Home>("""{"spotlight":[],"shelves":[]}""").recap)
        assertNull(read<Home>("""{"spotlight":[],"shelves":[],"recap":null}""").recap)
        assertNull(read<Home>("""{"spotlight":[],"shelves":[],"recap":{"year":"скоро"}}""").recap)
        assertEquals(2026, read<Home>("""{"spotlight":[],"shelves":[],"recap":{"year":2026,"title":"Ваш 2026","text":"Итоги года готовы","art":null}}""").recap?.year)
    }
    @Test fun shelfWithTabs() {
        fun shelf(extra: String) = read<ExploreShelf>("""{"id":"season","title":"Новогоднее кино","reason":"До Нового года 8 дней","items":[],"more":true$extra}""")
        assertTrue(shelf("").switches == null && shelf(""","tabs":null,"choices":null""").switches == null)
        assertNull(shelf(""","tabs":[{"id":"season","title":"Всё"}]""").switches)
        val s = shelf(""","tabs":[{"id":"season","title":"Всё"},{"id":"season-35","title":"Комедии"}]""")
        assertTrue(s.switches?.map { it.id } == listOf("season", "season-35") && s.choices == null && s.reason == "До Нового года 8 дней")
        assertEquals(2, shelf(""","choices":[{"id":"movies-short","title":"А"},{"id":"movies-long","title":"Б"}]""").switches?.size)
    }
    @Test fun storyAsksFirst() {
        val ask = RecapCard(guess = RecapCard.Guess("?", listOf("а", "б"), 1))
        assertNull(RecapStory.of(emptyList()))
        var s = RecapStory.of(listOf(RecapCard(), ask, RecapCard()))!!.back()
        assertTrue(s.at == 0 && s.guess == null)
        s = s.next()!!
        assertTrue(s.at == 1 && s.guess != null && s.choice == null)
        // Первый ответ и остаётся; дальше — сама карточка, и только потом следующая
        s = s.pick(0).pick(1)
        assertEquals(0, s.choice)
        s = s.next()!!
        assertTrue(s.at == 1 && s.guess == null)
        s = s.next()!!
        assertTrue(s.last && s.next() == null && s.at == 2)
        s = s.back()
        assertTrue(s.at == 1 && s.guess == null)
    }
    @Test fun numbersRunUp() {
        assertTrue(RecapCount.counts("214${nb}ч") && RecapCount.counts("9${nb}ч${nb}12${nb}мин") && RecapCount.counts("148", bare = true))
        assertTrue(listOf("Станция 7", "1984", "12 лет рабства").none { RecapCount.counts(it) })
        assertEquals(listOf("4 ч 6 мин", "214 ч", "0 ч"), listOf(RecapCount.at("9 ч 12 мин", 0.5), RecapCount.at("214 ч", 1.0), RecapCount.at("214 ч", 0.0)))
    }
}

class PeopleTest {
    private fun friend(id: String, state: String, score: Int? = null) = read<TitleFriend>("""{"id":"$id","name":"$id","state":"$state","last":{"season":1,"number":4},"liked":0,"score":$score}""")
    @Test fun friendsInOneLine() {
        val a = friend("Мира", "watching", 9); val b = friend("Лев", "watched", 6); val c = friend("Тимур", "planned"); val d = friend("Ада", "новое")
        assertEquals("Мира: остановка на${nb}S1E4", TitleFriend.line(listOf(a, c)))
        assertEquals("Среди зрителей Мира, Лев и${nb}ещё 1", TitleFriend.line(listOf(a, b, c, d)))
        assertEquals("В${nb}списке на${nb}потом: Тимур", TitleFriend.line(listOf(c)))
        assertEquals(Score.Average(7.5, null), Score.friends(listOf(a, b, c)))
        assertEquals(Score.Average(9.0, "Мира"), Score.friends(listOf(a, c)))
        assertNull(Score.friends(listOf(c)))
    }
    @Test fun whoWatchesGoesFirst() {
        val l = read<FriendList>("""{"shared":"on","friends":[{"id":"1","name":"А","here":true},{"id":"2","name":"Б","here":true,"online":true},{"id":"3","name":"В","here":true,"watching":{"title":{"id":"t","kind":"movie","title":"Высота"},"roomId":"r"}}],"away":[{"сломано":1}]}""")
        assertEquals(listOf("3", "2", "1"), l.sorted.map { it.id })
        assertEquals("Смотрит в${nb}комнате: Высота", l.sorted[0].status)
        assertTrue(l.away.isEmpty() && l.sorted[2].status == null)
    }
    @Test fun chatWithoutRepeats() {
        fun line(id: String, by: String, at: String) = RoomLine(id, by, by, text = id, at = Instant.parse(at))
        val a = line("1", "а", "2026-12-23T00:00:00Z"); val b = line("2", "а", "2026-12-23T00:01:00Z"); val c = line("3", "а", "2026-12-23T00:10:00Z")
        val all = RoomLine.adding(listOf(a, c, b), listOf(a))
        assertEquals(listOf("1", "2", "3"), all.map { it.id })
        assertEquals(listOf(true, false, true), all.indices.map { RoomLine.starts(all, it) })
    }
    @Test fun importOfLists() {
        val i = read<ListImport>("""{"source":"dalycinema","name":"","state":"ready","done":0,"total":4,"known":4,"missing":[],"statuses":{"none":1,"watching":3,"paused":0},"result":null,"error":null}""")
        assertTrue(i.same && !i.going && i.from == "DalyCinema" && i.share == 0.0)
        assertEquals(listOf(ListImport.Found("Смотрю", 3), ListImport.Found("Только оценка", 1)), i.found)
        assertEquals("AniList, mira", i.copy(source = "anilist", name = "mira").from)
        assertEquals(3, ListExport(1, 2, 3, 4)[ListKind.letterboxd])
    }
}
