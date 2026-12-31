using System.Text.Json;

namespace DalyCinema.Core.Tests;

public class ContractTests {
    [Fact] public void LenientDecoding() {
        var t = Read<TitleCard>("""{"id":"1","kind":"podcast","title":"Т","addedAt":"2026-12-22T10:00:00.123456Z","genres":null,"новое":1,"myStatus":"новое"}""");
        Assert.True(t is { Kind: Kind.Movie, Genres.Count: 0, InList: false, Anime: false, MyStatus: WatchStatus.Unknown });
        Assert.Equal([Quality.P1080, Quality.Original], Read<Lossy<Quality>>("""["1080","2160"]"""));
        Assert.Equal("\"1080\"", Wire.Node(new Lossy<Quality>([Quality.P1080]))[0]!.ToJsonString());
    }
    /// <summary>`null` — то же, что нет поля; обязательное без значения портит только свой объект</summary>
    [Fact] public void NullsAndGaps() {
        static string Clean(string s) => System.Text.Encoding.UTF8.GetString(Wire.WithoutNulls(System.Text.Encoding.UTF8.GetBytes(s))).Replace(" ", "");
        Assert.Equal("""{"b":[null,{"d":"x\":null,"}],}""", Clean("""{"a": null , "b":[null,{"c":null,"d":"x\":null,"}],"e":null}"""));
        Assert.Equal(new UserSettings(), Read<UserSettings>("""{"audioLangs":null,"skip":null,"subtitleMode":null,"autoplayNext":null,"quality":null}"""));
        Assert.Throws<JsonException>(() => Read<TitleCard>("""{"id":"1","kind":"movie","title":null}"""));
        Assert.Throws<JsonException>(() => Read<Season>("""{"id":"1","number":1}"""));
        foreach (var broken in new[] { "", "null", "[]", "<html>", "{", """{"id":1}""" }) Assert.Throws<ApiError.BadResponse>(() => Api.Decode<TitleCard>(System.Text.Encoding.UTF8.GetBytes(broken)));
    }
    [Fact] public void BadItemsAreDropped() {
        var s = Read<Shelf>("""{"id":"s","kind":"titles","title":"Полка","items":[{"id":"1","kind":"movie","title":"А"},{"сломано":true},null,7]}""");
        Assert.Equal(["1"], Assert.IsType<ShelfItems.Titles>(s.Items).Items.Select(t => t.Id));
        Assert.Equal(["1"], Read<Page<TitleCard>>("""{"items":[{"id":"1","kind":"movie","title":"А"},{"сломано":true}],"nextCursor":null}""").Items.Select(t => t.Id));
        Assert.Empty(Read<Page<TitleCard>>("{}").Items);
    }
    [Fact] public void SubtitleChoiceIsExplicit() {
        static System.Text.Json.Nodes.JsonObject Json(SubtitleChoice c) => new PlaybackRequest("t", Subtitle: c, Quality: Quality.P720, Caps: new("windows", Hdr: true)).Json;
        Assert.False(Json(SubtitleChoice.ByPreference).ContainsKey("subtitleTrackId"));
        Assert.Contains("\"subtitleTrackId\":null", Json(SubtitleChoice.Off).ToJsonString());
        var track = Json(new SubtitleChoice.Track("x"));
        Assert.Equal("x", (string?)track["subtitleTrackId"]);
        Assert.Equal(["titleId", "quality", "caps", "subtitleTrackId"], track.Select(p => p.Key));
        Assert.True((string?)track["quality"] == "720" && !track["caps"]!.AsObject().ContainsKey("maxHeight") && (bool)track["caps"]!["hdr"]!);
    }
    [Fact] public void Soundtracks() {
        static Soundtrack? Of(string json) => Read<Soundtrack.Answer>(json).Soundtrack;
        Assert.Null(Of("""{"soundtrack":null}""")); Assert.Null(Of("{}"));
        var s = Of("""{"soundtrack":{"id":"a1","playlist":false,"title":"Станция Сайто","artist":"Рэн Акияма","year":2023,"trackCount":24,"appUrl":"dalywave://play?type=album&id=a1&server=https%3A%2F%2Fwave.example","webUrl":"https://wave.example/album/a1","новое":1}}""")!;
        Assert.Equal("dalywave://play?type=album&id=a1&server=https%3A%2F%2Fwave.example", s.App?.OriginalString);
        Assert.Equal("https://wave.example/album/a1", s.Web?.AbsoluteUri);
        Assert.Equal("Станция Сайто — Рэн Акияма", s.Name);
        // Чужая схема и обрывок адреса — не ссылка
        Assert.True(Of("""{"soundtrack":{"id":"p1","title":"Плейлист","artist":null,"appUrl":"tel://112","webUrl":"/album/1"}}""") is { App: null, Web: null, Name: "Плейлист" });
    }
    [Fact] public void TitleWithoutVideo() {
        var t = Read<TitleDetail>("""{"id":"1","kind":"series","title":"Тихий архипелаг","available":false,"target":null,"versions":[],"seasons":[{"id":"s","number":1,"episodeCount":8}]}""");
        Assert.True(t is { Available: false, Rest: { Target: null, Versions.Count: 0, Seasons.Count: 1 } });
    }
    [Fact] public void TitleFromOldServer() {
        Assert.False(Read<TitleDetail>("""{"id":"1","kind":"movie","title":"Т"}""").Available);
        var t = Read<TitleDetail>("""{"id":"1","kind":"movie","title":"Т","target":{"titleId":"1","positionMs":0,"durationMs":9,"state":"start"},"versions":[{"id":"v","label":"1080p","height":1080,"codec":"hevc","sizeBytes":14200000000,"durationMs":9}]}""");
        Assert.True(t.Available && t.Rest.Versions[0] is { Streaming: false, SizeBytes: 14_200_000_000 });
    }
    [Fact] public void MyDubs() {
        static string? Text(string json) => Read<DubReach>($$"""{"studioId":"1","studio":"Маяк",{{json}}}""").Text?.Replace(Nb, " ");
        Assert.Equal("озвучено до 8-й серии", Text(""" "here":{"season":1,"episode":8},"release":null,"all":false"""));
        Assert.Equal("озвучено до 8-й серии, в раздачах — до 3-й серии 2-го сезона", Text(""" "here":{"season":1,"episode":8},"release":{"season":2,"episode":3},"all":true"""));
        Assert.Equal("озвучено всё, что вышло", Text(""" "here":{"season":1,"episode":12},"release":null,"all":true"""));
        Assert.Equal("озвучка есть в раздачах", Text(""" "here":null,"release":{"season":null,"episode":null},"all":false"""));
        var t = Read<TitleDetail>("""{"id":"1","kind":"series","anime":true,"title":"Т","dub":{"studio":"Маяк","here":true},"dubs":[{"studioId":"1","studio":"Маяк","here":{"season":1,"episode":2},"release":null,"all":false}]}""");
        Assert.True(t.Card.Dub == new DubMark("Маяк", true) && t.Dubs.Count == 1);
        var old = Read<TitleDetail>("""{"id":"1","kind":"series","anime":true,"title":"Т"}""");
        Assert.True(old.Dubs.Count == 0 && old.Card.Dub == null);
    }
    [Fact] public void AnimeDetails() {
        var t = Read<TitleDetail>("""{"id":"1","kind":"series","anime":true,"title":"Станция Сайто","myStatus":"paused","myScore":8,"animeInfo":{"format":"TV","source":"MANGA","status":"RELEASING","announced":false,"studios":["Kawa"],"episodes":null,"next":{"airsAt":"2026-12-24T14:30:00Z","season":null,"episode":14},"characters":[{"name":"Сайто","imageUrl":null,"main":true,"actor":{"personId":null,"name":"Харуто Иноуэ","photoUrl":null}},{"сломано":1}],"fillers":2}}""");
        Assert.True(t is { Card: { MyStatus: WatchStatus.Paused, MyScore: 8 }, Anime.Next.Episode: 14 });
        Assert.Equal(["Сайто"], t.Anime!.Characters.Select(c => c.Name));
        // Прежний сервер ничего из этого не знает
        var old = Read<TitleDetail>("""{"id":"1","kind":"series","anime":true,"title":"Т","animeInfo":{"next":7}}""");
        Assert.True(old is { Anime: null, Card.MyStatus: null });
        Assert.True(Read<Episode>("""{"id":"e","season":1,"number":3,"filler":true}""") is { Filler: true, Recap: null });
        var s = Read<AnimeSchedule>("""{"ready":true,"items":[{"airsAt":"2026-12-24T14:30:00Z","episode":3,"format":"TV","mine":true,"here":false,"item":{"provider":"anilist","id":1,"kind":"series","anime":true,"title":"Т"}}]}""");
        Assert.True(Assert.Single(s.Items) is { Mine: true, Here: false });
    }
    [Fact] public void DiscoverAndReleases() {
        var d = Read<DiscoverResult>("""{"items":[{"provider":"p","id":7,"kind":"movie","anime":false,"title":"Тихий маяк","originalTitle":null,"year":2021,"overview":null,"posterUrl":null,"titleId":null},{"provider":"p","id":7,"kind":"series","anime":true,"title":"Маяк","titleId":"t"}]}""").Items;
        Assert.True(d.Count == 2 && d[1].TitleId == "t" && d[0].Key != d[1].Key);

        const string json = """
        {"items":[{"id":"a","title":"Quiet Archipelago S02","indexer":"Архив","sizeBytes":14200000000,"seeders":84,"leechers":2,"publishedAt":"2026-12-01T00:00:00Z","height":1080,"codec":"hevc","langs":["ru"],"studios":["Тихая студия"],"source":"magnet:?x","seasons":[2],"episodes":{"from":1,"to":8},"recommended":true},
                  {"id":"b","title":"Quiet Archipelago","indexer":"Витрина","sizeBytes":0,"seeders":null,"langs":["ru","en"],"studios":[],"source":"https://example.org/b.torrent","seasons":[3,1,2],"episodes":null}],
         "failed":[{"indexer":"Полка","error":"Не отвечает"}],"indexers":3}
        """;
        var r = Read<ReleaseList>(json);
        Assert.True(r.Indexers == 3 && r.Failed[0].Indexer == "Полка" && r.Items[0].Recommended && !r.Items[1].Recommended);
        var i = Read<Inside>("""{"state":"checked","container":"MKV","codec":"hevc","bitrate":5400000,"files":12,"audio":[{"lang":"ru","voice":"dub","studio":"Тихая студия","channels":6,"outer":false},{"lang":null,"name":"Двое у окна","channels":2,"outer":true}],"subs":[{"lang":"ru","forced":true},{"lang":"ru","forced":false}]}""");
        Assert.Equal($"MKV · HEVC · 5,4{Nb}Мбит/с · 12{Nb}видео", Format.InsideFile(i));
        Assert.Equal(["Русский: Дубляж, Тихая студия · 5.1", "Язык не указан: Двое у окна · 2.0 · отдельный файл"], i.Audio.Select(Format.InsideSound));
        Assert.Equal("Субтитры: русский", Format.InsideSubs(i));

        Assert.Null(LiveEvent.Of<TitleRelease>("source", "{}"));
        Assert.Equal(new LiveItems<TitleRelease>(r.Items), LiveEvent.Of<TitleRelease>("items", json));
        Assert.Equal(new LiveLook(2, 9), LiveEvent.Of<TitleRelease>("look", """{"done":2,"total":9}"""));
        Assert.Throws<ApiError.BadResponse>(() => LiveEvent.Of<TitleRelease>("items", "{}"));

        var (a, b) = (r.Items[0], r.Items[1]);
        Assert.Equal(["1080p", ""], r.Items.Select(Format.ReleaseQuality));
        Assert.Equal(["2 сезон, серии 1–8", "сезоны 1–3"], r.Items.Select(Format.ReleaseScope));
        Assert.Equal(["Тихая студия", "русский, английский"], r.Items.Select(Format.ReleaseVoices));
        Assert.Equal([$"14,2{Nb}ГБ · 84{Nb}раздающих · Архив", "Витрина"], r.Items.Select(Format.ReleaseMeta));
        var x = b with { Sd = true, Rip = "DVDRip", Voice = "dub", Original = true, Subs = ["ru"], Studios = ["Северные голоса"] };
        Assert.Equal("SD · DVDRip", Format.ReleaseQuality(x));
        Assert.Equal("Дубляж, Северные голоса · оригинал · субтитры: русский", Format.ReleaseVoices(x));

        // Поиск: повтор уточняет строку на её месте, порядок меняет только сервер
        Lossy<TitleRelease> rows = [a, b with { Recommended = false }];
        rows = Hunt.Merged(rows, [b with { Seeders = 5, Recommended = true }, x with { Id = "c" }, x with { Id = "c" }], add: true);
        Assert.Equal(["a", "b", "c"], rows.Select(q => q.Id));
        Assert.True(rows[1] is { Seeders: 5, Recommended: false } && Hunt.Merged(rows, [x with { Id = "d" }], add: false).Count == 3);
        rows = Hunt.Ranked([rows[0], rows[1], rows[2], a with { Id = "bad", Rejected = "нет видео" }], new("c", ["c", "b"]));
        Assert.Equal(["c", "b", "a"], rows.Select(q => q.Id));
        Assert.True(rows[0].Recommended && !rows[2].Recommended);
        Assert.Equal(["k:dub", "original", "s:Северные голоса"], Hunt.Voices(x));
        Assert.True(Hunt.Fits(a, "1080p", "s:Тихая студия") && !Hunt.Fits(a, "4K", null) && Hunt.Quality(b) == "?");
        Lossy<HuntSource> sources = Hunt.Heard(Read<HuntStart>("""{"sources":[{"id":"1","name":"А"},{"id":"2","name":"Б"},{"id":"3","name":"В"}]}""").Sources, new("2", "account"));
        sources = Hunt.Hushed(Hunt.Heard(sources, new("3", "done")));
        Assert.Equal([$"Не{Nb}ответили: А", "Нужен ваш аккаунт: Б"], [Hunt.Failures(sources), Hunt.Waiting(sources)]);
    }
    [Fact] public void ExplorePages() {
        var e = Read<Explore>("""
        {"enabled":true,"spotlight":[{"provider":"tmdb","id":1,"kind":"series","anime":false,"title":"Соляная дорога","originalTitle":"Salt Road","year":2022,"overview":"Караван","posterUrl":"https://x/p.jpg","backdropUrl":"https://x/b.jpg","rating":7.7,"genres":["История"],"titleId":"t","available":true,"reason":null}],
         "shelves":[{"id":"trending","title":"Сейчас смотрят","reason":null,"items":[{"provider":"anilist","id":2,"kind":"movie","anime":true,"title":"Зимний сад"},{"сломано":1}],"more":true}],
         "brands":[{"id":"a","name":"Meridian","logoUrl":null}],"новое":1}
        """);
        Assert.True(e.Enabled && e.Shelves[0] is { More: true, Items: [{ Title: "Зимний сад", Available: false }] } && e.Brands[0].LogoUrl == null);
        Assert.True(TitleCard.From(e.Spotlight[0]) is { Id: "t", Backdrop: "https://x/b.jpg", Genres: ["История"], Rating: 7.7, HasDub: false });
        Assert.Equal(4, Read<ExplorePage>("""{"title":"Meridian","items":[],"page":2,"pages":4}""").Pages);
    }
    [Fact] public void DownloadStates() {
        var d = Read<Lossy<Download>>("""[{"id":"1","state":"watch","keep":false,"titleId":"t"},{"id":"2","state":"error","error":"Нет участников"},{"id":"3","state":"новое"}]""");
        Assert.Equal([DownloadState.Watch, DownloadState.Error, DownloadState.Unknown], d.Select(x => x.State));
        Assert.True(d[0].Keep == false && d[1].Keep == null);
    }
    [Fact] public void RolesForDownloads() {
        static Me Me(params Role[] r) => new("1", "Мира", new(), Roles: r);
        Assert.True(!Me(Role.Viewer).CanDownload && Me(Role.Viewer, Role.Downloader).CanDownload && Me(Role.Admin).CanDownload);
        Assert.True(Me(Role.Viewer, Role.Finder) is { CanFind: true, CanDownload: false, CanAsk: false });
        Assert.True(Me(Role.Viewer).CanAsk && !Me(Role.Viewer).CanFind && Me(Role.Downloader).CanFind);
        Assert.True(!Me(Role.Downloader).CanApprove && Me(Role.Approver).CanApprove && Me(Role.Admin).CanApprove);
        Assert.False((Me(Role.Viewer) with { Limits = new(0) }).CanAsk);
    }
    [Fact] public void Spoilers() {
        static Episode E(int? at, bool watched) => new("e", 1, 7, "Поезд без окон", "О туннеле", Available: true, HasDub: true, PositionMs: at, Watched: watched);
        Assert.True(E(null, false).Unseen && E(0, false).Unseen && !E(5_000, false).Unseen && !E(0, true).Unseen);
        Assert.Equal("7. Поезд без окон", Format.Heading(E(0, false)));
        Assert.Equal("Серия 7", Format.Heading(E(0, false).Bare));
        Assert.Null(E(0, false).Bare.Overview);
        Assert.Equal("1 сезон, 7 серия", Format.Episode(E(0, false).Bare));
        static bool Unseen(string? id, int at, PlayState s) => new PlayTarget("t", at, 9, s, id).Unseen;
        Assert.True(Unseen("e", 0, PlayState.Next) && Unseen("e", 0, PlayState.Start) && !Unseen("e", 5, PlayState.Resume) && !Unseen("e", 0, PlayState.Rewatch) && !Unseen(null, 0, PlayState.Start));
        var aired = new Episode("e", 1, 7, AirDate: "2026-12-24");
        Assert.True(aired.Aired(At("2026-12-24T00:00:00Z")) && !aired.Aired(At("2026-12-23T23:59:00Z")) && (aired with { AirDate = null }).Aired());
    }
    [Fact] public void Glances() {
        const string card = """{"id":"t","kind":"movie","anime":false,"title":"Зимний сад","genres":[],"hasDub":true,"hasSubs":false,"inList":false,"watched":false}""";
        Assert.True(Read<Glance>($$$"""{"card":{{{card}}},"target":null,"trailer":{"url":"/api/trailers/f","durationMs":null}}""") is { Target: null, Trailer.Url: "/api/trailers/f", Card.Title: "Зимний сад" });
        Assert.Null(Read<Glance>($$"""{"card":{{card}}}""").Trailer);
    }
    [Fact] public void Collections() {
        var c = Read<CollectionDetail>("""{"id":"c","title":"Зимнее","shared":true,"count":2,"items":[{"id":"1","kind":"movie","title":"А"},{"сломано":1}]}""");
        Assert.True(c.Card is { Shared: true, Mine: false } && c.Items is [{ Id: "1" }]);
    }
    [Fact] public void NoticeKinds() {
        var n = new NotifySettings(["episode"]).Set(["friend", "invite"], on: false);
        Assert.True(!n.Wants("friend") && n.Wants("friend", "advice") && n.Set(["friend", "episode"], on: true).Off == new Lossy<string>?(["invite"]));
        Assert.Equal("07:05", NotifySettings.Clock(NotifySettings.Minutes("7:05")));
    }

    /// <summary>Что показывает страница по умолчанию и что запоминается о выборе: решения TitleModel из приложения для Android</summary>
    [Fact] public void ChoicesOnTitlePage() {
        AudioTrack Track(string id, bool main = false) => new(id, "Русский", DubType.Dub, "aac", 2, Lang: "ru", StudioId: "s" + id, Default: main);
        Version V(string id, params AudioTrack[] audio) => new(id, id, 1080, "h264", 1, 9, Audio: audio, Subtitles: [new("s" + id, "Русский", SubtitleFormat.Ass, Lang: "ru", Forced: true)], Release: "Раздача");
        var t = new TitleDetail(new("t", Kind.Series, "Т"), new(Versions: [V("1", Track("a"), Track("b", main: true)), V("2", Track("c"), Track("d"))], Selection: new("2", "d", "s2"), Seasons: [new("x", 1, 3), new("y", 2, 3)], Target: new("t", 0, 9, PlayState.Next, Season: 2)), Available: true);
        Assert.Equal(["2", "d", "s2"], [t.Version()!.Id, t.Audio()!.Id, t.Subtitle()!.Id]);
        Assert.True(t.Version("1")!.Id == "1" && t.Audio("1")!.Id == "b" && t.Subtitle("1") == null);
        Assert.Equal([2, 1, 2], [t.OpenSeason(null), t.OpenSeason(1), t.OpenSeason(7)]);
        Assert.False(t.AudioKept);
        Assert.True(t.LacksEpisodes([]) && t.LacksEpisodes([new("e", 1, 1, AirDate: "2020-01-01")]) && !t.LacksEpisodes([new("e", 1, 1, AirDate: "2099-01-01")]) && !t.LacksEpisodes(null));
        Assert.Equal("""{"audioLang":"ru","audioStudioId":"sd","dubType":"dub","audioName":null,"audioIndex":1}""", t.Audio()!.Prefs(t.Version()!.Audio).ToJsonString());
        Assert.Equal("""{"subtitleMode":"forced","subtitleLang":"ru"} {"subtitleMode":"off","subtitleLang":null}""", $"{SubtitleTrack.Prefs(t.Subtitle()).ToJsonString()} {SubtitleTrack.Prefs(null).ToJsonString()}");
        Assert.Equal("""{"versionHeight":1080,"release":"Раздача"}""", t.Version()!.Prefs.ToJsonString(Wire.Json));
        var viewer = new Me("u", "М", new(), Roles: [Role.Viewer]);
        TitleRequest Asked(RequestState s) => new("q", t.Card, new("u", "М"), s, Date.UtcNow);
        Assert.True(t.CanAsk(viewer) && !t.CanAsk(null) && !(t with { Request = Asked(RequestState.Pending) }).CanAsk(viewer) && (t with { Request = Asked(RequestState.Available) }).CanAsk(viewer));
    }
    [Fact] public void RequestBodies() {
        Assert.Equal("""{"titleId":"t"}""", TitleRequest.Body("t", [], "").ToJsonString());
        Assert.Equal("""{"titleId":"t","seasons":[1,2],"note":"с озвучкой"}""", TitleRequest.Body("t", [1, 2], "с озвучкой").ToJsonString(Wire.Json));
        Assert.Equal("""{"mode":"all","action":"download"}""", Follow.Body(FollowMode.All, 2, FollowAction.Download, null).ToJsonString());
        Assert.Equal("""{"mode":"season","action":"watch","season":2,"profileId":"p"}""", Follow.Body(FollowMode.Season, 2, FollowAction.Watch, "p").ToJsonString());
    }
}

public class ShelvesTests {
    private static ExploreShelf Wide(string id, string? title = null) => new(id, title ?? id, Items: [new("p", 1, Kind.Movie, "Т")], More: true);
    private static Home Library(params string[] shelves) => Read<Home>($$"""{"spotlight":[],"shelves":[{{string.Join(',', shelves.Select(s => s == "continue"
        ? """{"id":"continue","kind":"continue","title":"Продолжить","items":[{"title":{"id":"1","kind":"movie","title":"А"},"target":{"titleId":"1","positionMs":1,"durationMs":2,"state":"resume"}}]}"""
        : $$"""{"id":"{{s}}","kind":"titles","title":"{{s}}","items":[{"id":"1","kind":"movie","title":"А"}]}"""))}}]}""");
    private static Explore World(params ExploreShelf[] s) => new(true, Shelves: s, Brands: [new("b", "Б")]);
    private static IEnumerable<string> Ids(Explore? e, Home? h, params OwnRow[] own) => HomeRow.Mix(e, h, own).Select(r => r.Id);

    [Fact] public void OrderIsLikeOnTheSite() => Assert.Equal(
        ["mine/continue", "explore/trending", "brands", "explore/for-you", "mine/list", "explore/because", "mine/added", "explore/movies-now", "explore/upcoming"],
        Ids(World(Wide("trending"), Wide("for-you"), Wide("because", "Похоже"), Wide("movies-now"), Wide("upcoming")), Library("continue", "added", "for-you", "Похоже", "list")));
    [Fact] public void OneHalfIsEnough() {
        Assert.Equal(["mine/continue", "mine/added", "mine/list"], Ids(null, Library("continue", "added", "list")));
        Assert.Equal(["explore/trending", "brands", "explore/upcoming"], Ids(World(Wide("trending"), Wide("upcoming")), null));
        Assert.Empty(Ids(null, null));
        // Сезон — на виду, раньше библиотечных
        Assert.Equal(["explore/trending", "brands", "explore/for-you", "explore/season", "mine/added", "explore/gems"], Ids(World(Wide("trending"), Wide("for-you"), Wide("season"), Wide("gems")), Library("added")));
        Assert.Equal(["explore/trending", "brands", "sagas", "explore/movies-out"], Ids(World(Wide("trending"), Wide("movies-out")) with { Sagas = [new("s", "Северный ветер", Total: 5, Watched: 2)] }, null));
    }
    [Fact] public void Slides() {
        Assert.Equal(["p/movie/1"], Slide.All(new(Spotlight: [new("p", 1, Kind.Movie, "Т")]), Library()).Select(s => s.Id));
        Assert.Equal(["А"], Slide.All(new(), new([new(new("t", Kind.Movie, "А"), new("t", 0, 1, PlayState.Start))])).Select(s => s.Card.Title));
    }
    [Fact] public void WhenToWait() {
        var now = Noon(2026, 12, 23);
        var soon = new Premiere("2026-12-03", Showing: true, Home: "2027-01-14");
        Assert.Equal("Выйдет 14 января", soon.When(now));
        Assert.Equal($"Пока только в{Nb}кино · Выйдет 14 января", soon.Line(now));
        Assert.Equal($"В{Nb}кино с{Nb}3 декабря", new Premiere("2026-12-03", Showing: true).When(now));
        Assert.Contains("2028", new Premiere("2028-02-01").When(now));
    }
    [Fact] public void SagaKnowsTheNextPart() {
        static string Part(int id, bool watched) => $$"""{"item":{"provider":"tmdb","id":{{id}},"kind":"movie","anime":false,"title":"Часть {{id}}","genres":[],"available":true},"date":null,"out":true,"watched":{{(watched ? "true" : "false")}},"progress":0}""";
        var s = Read<Saga>($$"""{"id":"s","name":"С","total":3,"watched":1,"next":{{Part(2, false)}},"parts":[{{Part(1, true)}},{{Part(2, false)}},{{Part(3, false)}}]}""");
        Assert.True(s.NextIndex == 1 && s.Begun && s.Seen == $"Посмотрено 1 из{Nb}3");
        Assert.Null((s with { Next = null }).NextIndex);
    }
    [Fact] public void OwnShelvesGoAfterTheUsual() {
        static OwnRow Own(string id, string items) => Read<OwnRow>($$"""{"shelf":{"id":"{{id}}","title":"Т","section":"movies","source":"server","query":"dubbed=true","home":true},"items":[{{items}}],"more":false}""");
        // Пустая полка места не занимает
        Assert.Equal(["mine/continue", "explore/trending", "brands", "explore/for-you", "own/1", "mine/added", "explore/movies-now"],
            Ids(World(Wide("trending"), Wide("for-you"), Wide("movies-now")), Library("continue", "added"), Own("1", """{"id":"1","kind":"movie","title":"А"}"""), Own("2", "")));
        Assert.True(Own("1", "").Shelf.Filter().Dubbed);
    }
}

public class CatalogFilterTests {
    private const CatalogSource all = CatalogSource.All, server = CatalogSource.Server;

    /// <summary>Полка с сайта после правки в приложении не теряет того, чего здесь не выбрать</summary>
    [Fact] public void TextIsLikeOnTheSite() {
        var f = CatalogFilter.Parse(server, "genres=%D0%91%D0%BE%D0%B5%D0%B2%D0%B8%D0%BA%20%D0%B8+%D0%BF%D1%80%D0%B8%D0%BA%D0%BB%D1%8E%D1%87%D0%B5%D0%BD%D0%B8%D1%8F,%D0%94%D1%80%D0%B0%D0%BC%D0%B0&minutesFrom=90&minutesTo=&hdr=true&unplayed=true&yearTo=2009&sort=title&order=desc");
        Assert.Equal(["Боевик и приключения", "Драма"], f.Genres);
        Assert.True(f.Length == "90-" && f.Unseen && f.Years == new YearSpan(null, 2009) && f.Other is { Count: 1 } && f.Other["hdr"] == "true");
        Assert.Equal(f, CatalogFilter.Parse(server, f.Text));
        var g = f.ToggleWithout("Драма");
        Assert.True(g.Params["genres"] == "Боевик и приключения" && g.Params["withoutGenres"] == "Драма" && g.Params["hdr"] == "true");
        Assert.Equal("order=desc&sort=title", g.Cleared.Text);
        Assert.True(g.Cleared.IsEmpty && !g.IsEmpty);
        Assert.Equal(new CatalogFilter(server), CatalogFilter.Parse(server, "genres=%D0%9"));
        Assert.Equal("a=%D0%B1%2C%20x", CatalogFilter.TextOf(new Dictionary<string, string> { ["a"] = "б, x" }));
    }
    [Fact] public void TwoCataloguesSpeakDifferently() {
        var f = new CatalogFilter(all, Countries: ["JP"], Unseen: true, Length: "30-50", MinRating: "7");
        Assert.Equal("country=JP&minRating=7&minutesFrom=30&minutesTo=50&unseen=true", f.Text);
        Assert.Equal(["JP", "KR"], CatalogFilter.Parse(server, "countries=JP,KR&unplayed=true").Countries);
    }
    /// <summary>Сервер постарше понимает только один жанр и один год</summary>
    [Fact] public void OldServer() {
        var f = new CatalogFilter(all, Genres: ["18"], Years: new(2024, 2024));
        Assert.True(f.Query(old: true).Contains(("genre", "18")) && f.Query(old: true).Contains(("year", "2024")) && f.Query().All(q => q.Item1 != "genre"));
        Assert.All(CatalogFilter.Spans(2026, single: true), y => Assert.Equal(y.From, y.To));
    }
    [Fact] public void ChipsAndName() {
        var fields = new CatalogFields(Genres: [new("1", "Драма"), new("2", "Комедия")]);
        var f = CatalogFilter.Parse(all, "genres=1,2&withoutGenres=3&yearFrom=1990&yearTo=1999&country=SU&studio=meridian");
        Assert.Equal(["Драма", "Комедия", "Кроме: 3", "90-е", "СССР", "Студия"], f.Chips(fields).Select(c => c.Name));
        Assert.Equal("Драма, комедия, 90-е", f.Title(fields));
        for (var i = 0; i < 6; i++) f = f.Chips(fields)[0].Without;
        Assert.True(f.IsEmpty);
        Assert.Equal(["2026", "2025", "2024", "2020-е", "2010-е", "2000-е", "90-е", "80-е", $"До{Nb}1979"], CatalogFilter.Spans(2026).Select(Format.Years));
    }
    [Fact] public void OnlyWhatTheProviderCan() {
        var e = new ExploreFields(Countries: ["JP", "FR", "SU"]);
        var films = new CatalogFields(e, Scope.Movies, kinds: false);
        Assert.True(!films.Status && films.Kinds.Count == 0);
        Assert.Equal(["СССР", "Франция", "Япония"], films.Countries.Select(c => c.Name));
        Assert.Equal(["-30", "30-50", "50-"], new CatalogFields(e, Scope.Anime, kinds: false).Lengths.Select(c => c.Value));
        Assert.True(CatalogFilter.Personal("because") && CatalogFilter.AnyKind("trending", Scope.All) && !CatalogFilter.AnyKind("movies-now", Scope.All) && !CatalogFilter.AnyKind("all", Scope.Anime));
        var own = new CatalogFields(new Facets([new("Меч, магия", "Меч, магия")], AudioLangs: [new("ja", "?")]), Scope.Series);
        Assert.True(own.Genres[0].Value == "Меч%2C магия" && own.Langs[0].Name == "Японский" && own.Status && own.Dubbed);
    }
    [Fact] public void About() {
        Assert.Equal($"Около{Nb}12{Nb}300", new Found(12_345, Exact: false).Name);
        Assert.Equal($"Показать 3{Nb}тайтла", new Found(3, Exact: true).Show);
        Assert.Null(new Found(0, Exact: true).Name);
    }
}

/// <summary>Сервер решает, что показывать: новые поля необязательные, а выключенный модуль не оставляет следов</summary>
public class ServerAbilityTests {
    private static Me Me(string roles, string extra = "") => Read<Me>($$"""
        {"id":"u","name":"Мира","roles":[{{string.Join(',', roles.Split(' ').Select(r => $"\"{r}\""))}}],"ownAgent":true{{extra}},"settings":{"audioLangs":["ru"],"audioStudios":[],"subtitleMode":"auto",
        "skip":{"recap":"ask","opening":"ask","ending":"ask","credits":"ask"},"autoplayNext":true,"quality":"original"} }
        """);

    [Fact] public void OldServerKeepsEverything() {
        Assert.True(Me("viewer admin") is { CanDownload: true, CanFind: true, CanApprove: true, CanShareAgent: true, CanOwnAgent: true, CanAsk: false });
        Assert.True(Me("viewer") is { CanAsk: true, UsesRequests: true, CanFind: false, CanOwnAgent: true, Features: null, CanDelete: null, Safety: null });
    }
    [Fact] public void ModulesOffHideFromEveryRole() {
        foreach (var roles in new[] { "viewer", "viewer finder", "viewer downloader approver", "viewer admin" })
            Assert.True(Me(roles, ""","features":{"downloads":false,"requests":false},"canDelete":true,"safety":true""")
                is { CanDownload: false, CanFind: false, CanAsk: false, CanApprove: false, UsesRequests: false, CanOwnAgent: false, CanShareAgent: false, CanDelete: true, Safety: true }, roles);
    }
    [Fact] public void ModulesAreSeparate() {
        Assert.True(Me("viewer", ""","features":{"downloads":false,"requests":true}""") is { CanAsk: true, CanFind: false, CanOwnAgent: false });
        Assert.True(Me("viewer admin", ""","features":{"downloads":true,"requests":false}""") is { CanFind: true, CanDownload: true, CanApprove: false, UsesRequests: false });
    }
    /// <summary>Каталоги и аниме появились позже загрузок: сервер между ними о них молчит</summary>
    [Fact] public void CatalogsAndAnime() {
        var off = Me("viewer admin", ""","features":{"downloads":false,"requests":false,"catalogs":false,"anime":false}""");
        Assert.True(!off.Has(f => f.Catalogs) && !off.Has(f => f.Anime));
        Assert.All(new[] { Me("viewer", ""","features":{"downloads":false,"requests":false}"""), Me("viewer") }, m => Assert.True(m.Has(f => f.Catalogs) && m.Has(f => f.Anime)));
        Assert.Equal(["movie", "series"], new CatalogFields(new ExploreFields(), Scope.All, kinds: true, anime: false).Kinds.Select(k => k.Value));
        Assert.Equal(3, new CatalogFields(new ExploreFields(), Scope.All, kinds: true).Kinds.Count);
    }
    [Fact] public void SignInWays() {
        Assert.True(Read<AuthMethods>("""{"serverName":"К","version":"1","password":true}""") is { Demo: null, Local: null });
        Assert.True(Read<AuthMethods>("""{"serverName":"К","version":"2","password":false,"demo":true,"local":true}""") is { Demo: true, Local: true });
    }

    private const string title = """
    {"id":"t","kind":"series","anime":true,"title":"Т","genres":[],"hasDub":true,"hasSubs":false,"inList":false,"watched":false,"available":true,"seasons":[],"dub":{"studio":"Тихая гавань","here":false},
     "follow":{"mode":"all","seasons":[],"action":"download","missing":3},
     "request":{"id":"q","title":{"id":"t","kind":"series","anime":true,"title":"Т","genres":[]},"user":{"id":"u","name":"Мира"},"seasons":[],"state":"pending","createdAt":"2026-12-20T10:00:00Z"},
     "dubs":[{"studioId":"a","studio":"А","here":{"season":1,"episode":3},"release":{"season":1,"episode":8},"all":true},{"studioId":"b","studio":"Б","release":{"season":1,"episode":8},"all":true}]}
    """;
    [Fact] public void LeftoversOfModuleAreSkipped() {
        var off = new Features(Downloads: false, Requests: false);
        var all = Read<TitleDetail>(title).Without(null);
        var own = all.Without(off);
        Assert.True(all is { Follow: not null, Request: not null, Dubs.Count: 2, Card.Dub.Here: false });
        Assert.True(own is { Follow: null, Request: null, Card.Dub: null });
        Assert.Equal(["озвучено до 3-й серии"], own.Dubs.Select(d => d.Text));
        Assert.NotNull(Read<TitleDetail>(title.Replace("\"here\":false", "\"here\":true")).Without(off).Card.Dub);
        Assert.Equal(all, all.Without(new Features()));
    }
    [Fact] public void ComplaintBody() {
        Assert.Equal("""{"userId":"t","reason":"abuse","roomId":"r","text":"Слова"}""", new Complaint("t", "Тимур", RoomId: "r", Text: "Слова").Body(ComplaintReason.Abuse).ToJsonString(Wire.Json));
        Assert.Equal("""{"userId":"t","reason":"spam"}""", new Complaint("t", "Тимур").Body(ComplaintReason.Spam).ToJsonString());
        Assert.Null(Read<Lossy<Blocked>>("""[{"id":"t","name":"Тимур"}]""")[0].AvatarUrl);
    }
}

/// <summary>Итоги года: сервер новее приложения и сервер старше его</summary>
public class RecapTests {
    [Fact] public void UnknownLookIsAFact() {
        var r = Read<Recap>("""
        {"year":2026,"title":"Ваш 2026","новое":1,"season":null,"cards":[
          {"id":"weather","look":"погода","top":"Погода","value":"19 дождей","text":null,"art":null,"items":[],"bars":[],"facts":[{"name":"Под дождь","value":"Высота"}],"guess":null},
          {"id":"bare"},
          {"id":"five","look":"list","top":"","value":"Пятёрка","items":[{"titleId":"t","title":"Высота","poster":null,"note":null},{"сломано":1}],"guess":{"question":"?","options":["а","б"],"answer":7}},
          {"id":"genre","look":"bars","value":"Драма","bars":[{"name":"Драма","share":1,"note":"60 %"},{"name":"Нуар","share":0.4,"note":"24 %"}],"guess":{"question":"?","options":["а","б","в"],"answer":2}},
          {"id":"finale","look":"finale","value":"Ваш 2026"}]}
        """);
        Assert.Equal([RecapLook.Fact, RecapLook.Fact, RecapLook.List, RecapLook.Bars, RecapLook.Finale], r.Cards.Select(c => c.Look));
        Assert.True(r.Season == null && r.Finale?.Id == "finale");
        Assert.True(r.Cards[0] is { Value: "19 дождей", Facts: [{ Value: "Высота" }], Art: null });
        // Пустая строка — то же, что нет поля; вопрос без верного ответа не задаём
        Assert.True(r.Cards[1].Value == null && r.Cards[2] is { Top: null, Items: [{ Title: "Высота" }], Guess: null });
        Assert.True(r.Cards[3].Bars[1].Share == 0.4 && r.Cards[3].Guess?.Answer == 2);
    }
    [Fact] public void HomeWithoutInvite() {
        foreach (var extra in new[] { "", ""","recap":null""", ""","recap":{"year":"скоро"}""" }) Assert.Null(Read<Home>($$"""{"spotlight":[],"shelves":[]{{extra}}}""").Recap);
        Assert.Equal(2026, Read<Home>("""{"spotlight":[],"shelves":[],"recap":{"year":2026,"title":"Ваш 2026","text":"Итоги года готовы","art":null}}""").Recap?.Year);
    }
    [Fact] public void ShelfWithTabs() {
        static ExploreShelf Of(string extra) => Read<ExploreShelf>($$"""{"id":"season","title":"Новогоднее кино","reason":"До Нового года 8 дней","items":[],"more":true{{extra}}}""");
        Assert.True(Of("").Switches == null && Of(""","tabs":null,"choices":null""").Switches == null);
        Assert.Null(Of(""","tabs":[{"id":"season","title":"Всё"}]""").Switches);
        var s = Of(""","tabs":[{"id":"season","title":"Всё"},{"id":"season-35","title":"Комедии"}]""");
        Assert.True(s.Switches!.Value.Select(x => x.Id).SequenceEqual(["season", "season-35"]) && s.Choices == null && s.Reason == "До Нового года 8 дней");
        Assert.Equal(2, Of(""","choices":[{"id":"movies-short","title":"А"},{"id":"movies-long","title":"Б"}]""").Switches?.Count);
    }
    [Fact] public void StoryAsksFirst() {
        Assert.Null(RecapStory.Of([]));
        var s = RecapStory.Of([new(), new(Guess: new("?", 1, ["а", "б"])), new()])!.Back();
        Assert.True(s.At == 0 && s.Guess == null);
        s = s.Next()!;
        Assert.True(s.At == 1 && s.Guess != null && s.Choice == null);
        // Первый ответ и остаётся; дальше — сама карточка, и только потом следующая
        s = s.Pick(0).Pick(1);
        Assert.Equal(0, s.Choice);
        s = s.Next()!;
        Assert.True(s.At == 1 && s.Guess == null);
        s = s.Next()!;
        Assert.True(s.Last && s.Next() == null && s.At == 2);
        s = s.Back();
        Assert.True(s.At == 1 && s.Guess == null);
    }
    [Fact] public void NumbersRunUp() {
        Assert.True(RecapCount.Counts($"214{Nb}ч") && RecapCount.Counts($"9{Nb}ч{Nb}12{Nb}мин") && RecapCount.Counts("148", bare: true));
        Assert.All(new[] { "Станция 7", "1984", "12 лет рабства" }, s => Assert.False(RecapCount.Counts(s)));
        Assert.Equal(["4 ч 6 мин", "214 ч", "0 ч"], [RecapCount.At("9 ч 12 мин", 0.5), RecapCount.At("214 ч", 1), RecapCount.At("214 ч", 0)]);
    }
}

public class PeopleTests {
    private static TitleFriend Of(string id, string state, int? score = null) => Read<TitleFriend>($$"""{"id":"{{id}}","name":"{{id}}","state":"{{state}}","last":{"season":1,"number":4},"liked":0,"score":{{score?.ToString() ?? "null"}}}""");
    [Fact] public void FriendsInOneLine() {
        var (a, b, c, d) = (Of("Мира", "watching", 9), Of("Лев", "watched", 6), Of("Тимур", "planned"), Of("Ада", "новое"));
        Assert.Equal($"Мира: остановка на{Nb}S1E4", TitleFriend.Line([a, c]));
        Assert.Equal($"Среди зрителей Мира, Лев и{Nb}ещё 1", TitleFriend.Line([a, b, c, d]));
        Assert.Equal($"В{Nb}списке на{Nb}потом: Тимур", TitleFriend.Line([c]));
        Assert.Equal(new Score.Average(7.5, null), Score.Friends([a, b, c]));
        Assert.Equal(new Score.Average(9, "Мира"), Score.Friends([a, c]));
        Assert.Null(Score.Friends([c]));
    }
    [Fact] public void WhoWatchesGoesFirst() {
        var l = Read<FriendList>("""{"shared":"on","friends":[{"id":"1","name":"А","here":true},{"id":"2","name":"Б","here":true,"online":true},{"id":"3","name":"В","here":true,"watching":{"title":{"id":"t","kind":"movie","title":"Высота"},"roomId":"r"}}],"away":[{"сломано":1}]}""");
        Assert.Equal(["3", "2", "1"], l.Sorted.Select(f => f.Id));
        Assert.Equal($"Смотрит в{Nb}комнате: Высота", l.Sorted[0].Status);
        Assert.True(l.Away.Count == 0 && l.Sorted[2].Status == null);
    }
    [Fact] public void ChatWithoutRepeats() {
        static RoomLine Line(string id, string at) => new(id, "а", "а", id, At(at));
        var (a, b, c) = (Line("1", "2026-12-23T00:00:00Z"), Line("2", "2026-12-23T00:01:00Z"), Line("3", "2026-12-23T00:10:00Z"));
        var all = RoomLine.Adding([a, c, b], [a]);
        Assert.Equal(["1", "2", "3"], all.Select(l => l.Id));
        Assert.Equal([true, false, true], Enumerable.Range(0, 3).Select(n => RoomLine.Starts(all, n)));
    }
    [Fact] public void ImportOfLists() {
        var i = Read<ListImport>("""{"source":"dalycinema","name":"","state":"ready","done":0,"total":4,"known":4,"missing":[],"statuses":{"none":1,"watching":3,"paused":0},"result":null,"error":null}""");
        Assert.True(i is { Same: true, Going: false, From: "DalyCinema", Share: 0 });
        Assert.Equal([new ListImport.Part("Смотрю", 3), new ListImport.Part("Только оценка", 1)], i.Found);
        Assert.Equal("AniList, mira", (i with { Source = "anilist", Name = "mira" }).From);
        Assert.Equal(3, new ListExport(1, 2, 3, 4)[ListKind.Letterboxd]);
    }
}
