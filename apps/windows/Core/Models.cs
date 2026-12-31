using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace DalyCinema.Core;

// Модели повторяют apps/web/app/api/types.ts и apps/apple/Shared/Core/Models.swift. Терпимый разбор — в Lenient.cs.
// Поле без значения по умолчанию обязательно: без него объект считается сломанным. Обязательные стоят первыми — так велит C#.

// Перечисления: имя значения — то же, что у сервера, с большой буквы. Запасные значения — в Wire.Enums

public enum Kind { Movie, Series }
public enum Role { Viewer, Finder, Downloader, Approver, Admin, Unknown }
public enum MarkerType { Recap, Opening, Ending, Preview, Credits, Unknown }
public enum SkipMode { Ask, Auto, Never }
public enum DubType { Original, Dub, Multi, Two, Single, Author, Unknown }
public enum SubtitleMode { Off, Forced, Auto, Always }
public enum Quality { Original, P1080, P720, P480 }
public enum SubtitleFormat { Ass, Srt, Vtt, Bitmap }
public enum HDR { Hdr10, Hlg, Dv, Unknown }
public enum PlayState { Start, Resume, Next, Rewatch }
public enum WatchStatus { Watching, Planned, Completed, Paused, Dropped, Unknown }
public enum StreamMode { Direct, Hls }
public enum DownloadState { Metadata, Queued, Downloading, Paused, Importing, Done, Error, Watch, Unknown }

// Вход

public sealed record AuthMethods(
    string ServerName,
    string Version,
    // Язык названий и описаний на сервере
    string? Language = null,
    AuthMethods.OIDC? Oidc = null,
    bool Password = false,
    // Общий вход «Попробовать демо»: каждому свой временный гость
    bool? Demo = null,
    // Вход по имени и паролю
    bool? Local = null) {
    public sealed record OIDC(string Name);
}
/// <summary>Ответ на вход по имени и паролю или гостем. Токен в журнал не попадает</summary>
public sealed record Entered(string Token) { public override string ToString() => nameof(Entered); }

/// <summary>Что включено на сервере. Старый сервер об этом молчит — значит, есть всё</summary>
public sealed record Features(
    // Поиск раздач, слежение, источники и компьютеры для них
    bool Downloads = true,
    // Заявки
    bool Requests = true,
    // Внешние каталоги. Выключены намеренно — ключ для них не просим
    bool? Catalogs = null,
    // Есть что показать в разделе «Аниме»
    bool? Anime = null);

public sealed record Me(
    string Id,
    string Name,
    UserSettings Settings,
    // Язык названий и описаний на сервере
    string? Language = null,
    string? Email = null,
    string? AvatarUrl = null,
    Lossy<Role> Roles = default,
    MeLimits? Limits = null,
    // Можно подключить свой компьютер; старый сервер о таком не знает
    bool? OwnAgent = null,
    // Можно ставить себе плагины из каталога; старый сервер о таком не знает
    bool? OwnPlugins = null,
    // Скачивать для просмотра без сети; старый сервер этого не умеет
    bool? Offline = null,
    Features? Features = null,
    // Можно удалить себя; старый сервер этого не умеет
    bool? CanDelete = null,
    // Сервер принимает жалобы и умеет блокировать
    bool? Safety = null,
    // Кто прочтёт «Сообщить о проблеме»: server — администратор, developers — ещё и разработчики. Нет — сообщать некуда
    string? Problems = null,
    // Ошибки приложения отправлять разработчикам: включил администратор
    bool? Errors = null) {
    /// <summary>Модули сервера: `me.Has(f => f.Downloads)`. Всё, что от них зависит, спрашивает права ниже, а не сами модули</summary>
    public bool Has(Func<Features, bool?> f) => (Features is { } x ? f(x) : null) ?? true;
    /// <summary>Оставлять раздачи на сервере, следить за тайтлами</summary>
    public bool CanDownload => Has(f => f.Downloads) && Roles.Any(r => r is Role.Downloader or Role.Admin);
    /// <summary>Самому выбирать раздачу и сразу смотреть</summary>
    public bool CanFind => CanDownload || Has(f => f.Downloads) && Roles.Contains(Role.Finder);
    /// <summary>Просит тот, кто сам не выбирает</summary>
    public bool CanAsk => Has(f => f.Requests) && !CanFind && Limits?.RequestsPerWeek != 0;
    /// <summary>Решать заявки других</summary>
    public bool CanApprove => Has(f => f.Requests) && Roles.Any(r => r is Role.Approver or Role.Admin);
    /// <summary>Подключить свой компьютер и общий компьютер сервера: они ходят за источниками</summary>
    public bool CanOwnAgent => Has(f => f.Downloads) && OwnAgent == true;
    public bool CanShareAgent => Has(f => f.Downloads) && Roles.Contains(Role.Admin);
    /// <summary>Есть ли человеку что делать на экране заявок</summary>
    public bool UsesRequests => CanAsk || CanApprove;
}
/// <summary>0 — просить нельзя</summary>
public sealed record MeLimits(int? RequestsPerWeek = null);

public sealed record SkipSettings(SkipMode Recap = SkipMode.Ask, SkipMode Opening = SkipMode.Ask, SkipMode Ending = SkipMode.Ask, SkipMode Credits = SkipMode.Ask);

public sealed record UserSettings(
    Lossy<string> AudioLangs = default,
    Lossy<string> AudioStudios = default,
    // Предлагали в любимые, а человек отказался
    Lossy<string>? DubsDeclined = null,
    string? SubtitleLang = null,
    SubtitleMode SubtitleMode = SubtitleMode.Auto,
    SkipSettings? Skip = null,
    bool AutoplayNext = false,
    // Друзья видят, что я смотрю; старый сервер об этом не знает
    bool? FriendsSee = null,
    // Пока включена, друзья не видят, что я смотрю сейчас. Нет поля — сервер о ней не знает
    bool? PrivateSession = null,
    // «Сообщить о проблеме» уходит и разработчикам; старый сервер об этом не знает
    bool? ShareProblems = null,
    // Прятать кадр, название и описание неначатых серий
    bool? NoSpoilers = null,
    // Плагины ходят только через свой компьютер, без запасного пути
    bool? OnlyOwnAgent = null,
    NotifySettings? Notify = null,
    Quality Quality = Quality.Original,
    // Чего из этого нет, того не знает старый сервер
    PlayerWishes? Player = null,
    UpscaleSettings? Upscale = null,
    TogetherSettings? Together = null) {
    public SkipSettings Skip { get; init; } = Skip ?? new();
}
/// <summary>`Speed` — последняя выбранная, действует при `RememberSpeed`</summary>
public sealed record PlayerWishes(bool RememberSpeed = false, double? Speed = null);
/// <summary>Желание, а не приказ: чего устройство не тянет, оно понижает у себя</summary>
public sealed record UpscaleSettings(Upscale Mode = Upscale.Off, bool Clean = false);
/// <summary>`ChatOver` — последние слова чата поверх видео</summary>
public sealed record TogetherSettings(bool Stickers = true, bool StickerSound = true, bool ChatOver = true);

/// <summary>Свои компьютеры человека и на связи ли общий</summary>
public sealed record OwnAgents(int Max, bool Allowed = false, Lossy<OwnAgents.Computer> Computers = default, SharedAgent? Shared = null) {
    public sealed record Computer(string Id, string Name, string? Os = null, bool Main = false, bool Online = false, Date? LastSeenAt = null);
}
public sealed record SharedAgent(bool Online = false);

public sealed record DeviceStart(string DeviceCode, string UserCode, string VerifyUrl, int IntervalMs, int ExpiresInMs) { public override string ToString() => nameof(DeviceStart); }
public sealed record DevicePoll(string Status, string? Token = null) { public override string ToString() => $"{nameof(DevicePoll)} {Status}"; }
public sealed record Device(string Id, string Name, string Platform, Date LastSeenAt, bool Current = false);

// Каталог

public sealed record Page<T>(Lossy<T> Items = default, string? NextCursor = null, int? Total = null);

public sealed record TitleCard(
    string Id,
    Kind Kind,
    string Title,
    bool Anime = false,
    string? OriginalTitle = null,
    int? Year = null,
    double? Rating = null,
    string? AgeRating = null,
    int? RuntimeMs = null,
    Lossy<string> Genres = default,
    string? Overview = null,
    string? Poster = null,
    string? Backdrop = null,
    // Название картинкой, на прозрачном фоне
    string? Logo = null,
    int? SeasonCount = null,
    int? EpisodeCount = null,
    bool HasDub = false,
    bool HasSubs = false,
    int? Height = null,
    bool InList = false,
    int? Liked = null,
    bool Watched = false,
    string? Reason = null,
    // Старый сервер статусов и оценок не знает
    WatchStatus? MyStatus = null,
    // 1…10
    int? MyScore = null,
    DubMark? Dub = null) {
    /// <summary>То, что о тайтле уже известно, пока сервер собирает настоящую страницу</summary>
    public static TitleCard From(DiscoverItem d) => new(d.TitleId ?? "", d.Kind, d.Title, d.Anime, d.OriginalTitle, d.Year, d.Rating,
        Genres: d.Genres, Overview: d.Overview, Poster: d.PosterUrl, Backdrop: d.BackdropUrl, Logo: d.Logo, Reason: d.Reason, Dub: d.Dub);
}

public sealed record PlayTarget(
    string TitleId,
    int PositionMs,
    int DurationMs,
    PlayState State,
    string? EpisodeId = null,
    int? Season = null,
    int? Episode = null,
    string? EpisodeTitle = null,
    // Когда смотрел в последний раз, если до этой серии есть что вспомнить. Старый сервер об этом молчит
    Date? Recall = null) {
    public double Progress => DurationMs > 0 ? Math.Clamp((double)PositionMs / DurationMs, 0, 1) : 0;
    public int LeftMs => Math.Max(0, DurationMs - PositionMs);
    /// <summary>Серия, которую ещё не начинали</summary>
    public bool Unseen => EpisodeId != null && PositionMs == 0 && State != PlayState.Rewatch;
}

public sealed record ContinueItem(TitleCard Title, PlayTarget Target, string? Still = null) { public string Id => Title.Id; }

/// <summary>Быстрый просмотр карточки</summary>
public sealed record Glance(TitleCard Card, PlayTarget? Target = null, Trailer? Trailer = null);
public sealed record Trailer(string Url, int? DurationMs = null);

public abstract record ShelfItems {
    public sealed record Resume(Lossy<ContinueItem> Items) : ShelfItems;
    public sealed record Titles(Lossy<TitleCard> Items) : ShelfItems;
}
[JsonConverter(typeof(Raw))]
public sealed record Shelf(string Id, string Title, ShelfItems Items, string? Reason = null, string? Query = null) {
    public bool IsContinue => Items is ShelfItems.Resume;
    public bool IsEmpty => Items is ShelfItems.Resume { Items.Count: 0 } or ShelfItems.Titles { Items.Count: 0 };
    public sealed class Raw : Reader<Shelf> {
        protected override Shelf From(JsonElement o) => new(o.Must<string>("id"), o.Must<string>("title"),
            o.Must<string>("kind") == "continue" ? new ShelfItems.Resume(o.Rows<ContinueItem>("items")) : new ShelfItems.Titles(o.Rows<TitleCard>("items")), o.Maybe<string>("reason"), o.Maybe<string>("query"));
    }
}

public sealed record Spotlight(TitleCard Card, PlayTarget Target) { public string Id => Card.Id; }

/// <summary>`Recap` — «Итоги года готовы»</summary>
[JsonConverter(typeof(Raw))]
public sealed record Home(Lossy<Spotlight> Spotlight = default, Lossy<Shelf> Shelves = default, RecapInvite? Recap = null) {
    public sealed class Raw : Reader<Home> {
        // Приглашение — украшение: из-за него главная не пропадает
        protected override Home From(JsonElement o) => new(o.Rows<Spotlight>("spotlight"), o.Rows<Shelf>("shelves"), o.Soft<RecapInvite>("recap"));
    }
}

public sealed record Genre(string Name, int Count) { public string Id => Name; }

public sealed record Person(string Id, string Name, string? Photo = null, string? Role = null, string? Job = null);
public sealed record PersonDetail(string Id, string Name, string? Photo = null, string? Bio = null, Lossy<TitleCard> Titles = default);

public sealed record Episode(
    string Id,
    int Season,
    int Number,
    string? Title = null,
    string? Overview = null,
    string? Still = null,
    int? DurationMs = null,
    bool Available = false,
    bool HasDub = false,
    bool HasSubs = false,
    int? PositionMs = null,
    bool Watched = false,
    // «2025-10-01»; у спецвыпусков бывает пустой
    string? AirDate = null,
    // Снята не по первоисточнику; пересказ прежних
    bool? Filler = null,
    bool? Recap = null) {
    /// <summary>Без даты считаем вышедшей, как и сайт</summary>
    public bool Aired(Date? now = null) => AirDate == null || string.CompareOrdinal(AirDate, (now ?? Date.UtcNow).UtcDateTime.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture)) <= 0;
    /// <summary>Просмотренное и начатое человек уже видел</summary>
    public bool Unseen => !Watched && (PositionMs ?? 0) == 0;
    /// <summary>Без того, что выдаёт сюжет</summary>
    public Episode Bare => this with { Title = null, Overview = null };
    public double Progress => Watched || PositionMs is not { } at || DurationMs is not > 0 ? 0 : Math.Min(1, (double)at / DurationMs.Value);
}
public sealed record Season(string Id, int Number, int EpisodeCount, string? Name = null, int? Year = null, int? WatchedCount = null);

public sealed record AudioTrack(
    string Id,
    string LangName,
    DubType DubType,
    string Codec,
    int Channels,
    string? Lang = null,
    string? StudioId = null,
    string? Studio = null,
    string? Title = null,
    bool External = false,
    int? OffsetMs = null,
    bool Default = false) {
    /// <summary>Что запомнить о выбранной дорожке для всего тайтла: `PUT /api/titles/{id}/prefs`</summary>
    public JsonObject Prefs(IReadOnlyList<AudioTrack> all) => Wire.Body(("audioLang", Lang), ("audioStudioId", StudioId), ("dubType", DubType), ("audioName", Title),
        ("audioIndex", all.Index().Where(x => x.Item.Id == Id).Select(x => (int?)x.Index).FirstOrDefault()));
}

public sealed record SubtitleTrack(
    string Id,
    string LangName,
    SubtitleFormat Format,
    string? Lang = null,
    string? Title = null,
    bool Forced = false,
    bool Sdh = false,
    bool External = false,
    bool Default = false,
    // Есть только в сессии воспроизведения
    string? VttUrl = null,
    // Файл ещё качается: субтитры отдаются кусками такой длины
    int? PartMs = null,
    // Загрузил человек, а не нашёл сервер
    bool Uploaded = false,
    // Нашёл сам сервер, пока смотрели
    bool? Found = null,
    // Сдвиг этого зрителя, плюс — позже. Файл приходит без сдвига, сдвигает плеер
    int? OffsetMs = null) {
    /// <summary>То же для субтитров; null — без них</summary>
    public static JsonObject Prefs(SubtitleTrack? s) => Wire.Body(("subtitleMode", s == null ? SubtitleMode.Off : s.Forced ? SubtitleMode.Forced : SubtitleMode.Always), ("subtitleLang", s?.Lang));
}
/// <summary>Ответ на поиск субтитров</summary>
public sealed record FoundSubtitles(Lossy<SubtitleTrack>? Subtitles = null);

public sealed record Version(
    string Id,
    string Label,
    int Height,
    string Codec,
    long SizeBytes,
    int DurationMs,
    int? Width = null,
    // Ступень качества: 1920×804 — это 1080
    int? Quality = null,
    HDR? Hdr = null,
    Lossy<AudioTrack> Audio = default,
    Lossy<SubtitleTrack> Subtitles = default,
    // Файл лежит в раздаче, а не в медиатеке
    bool Streaming = false,
    // Из какой раздачи: выбор версии переходит по ней на другие серии
    string? Release = null) {
    /// <summary>То же для версии</summary>
    public JsonObject Prefs => Wire.Body(("versionHeight", Height), ("release", Release));
}
/// <summary>Что запомнено для тайтла. Место дорожки есть только у выбранной человеком: она и основная для всех серий</summary>
public sealed record TitlePrefs(int? AudioIndex = null);
public sealed record Selection(string? VersionId = null, string? AudioTrackId = null, string? SubtitleTrackId = null);
public sealed record VersionsResponse(Lossy<Version> Versions = default, Selection? Selection = null) { public Selection Selection { get; init; } = Selection ?? new(); }

public sealed record FranchiseItem(string TitleId, string Title, int? Year = null, string? Relation = null, string? Backdrop = null, bool Current = false, bool Watched = false, bool Available = false) { public string Id => TitleId; }

/// <summary>Страница тайтла: у сервера это карточка и остальное одним объектом</summary>
[JsonConverter(typeof(Raw))]
public sealed record TitleDetail(
    TitleCard Card,
    TitleRest? Rest = null,
    // Есть хотя бы одно видео. Старый сервер поля не знает: судим по тому, есть ли что включить
    bool Available = false,
    // Своя заявка, а у загрузчика — и чужая, если она ждёт решения
    TitleRequest? Request = null,
    // Видит только загрузчик
    Follow? Follow = null,
    // Только у аниме, о котором уже спросили AniList
    AnimeInfo? Anime = null,
    Lossy<DubReach> Dubs = default,
    Premiere? Premiere = null,
    SagaRef? Saga = null) {
    public TitleRest Rest { get; init; } = Rest ?? new();
    public string Id => Card.Id;

    /// <summary>Выключенный модуль мог оставить следы в базе: звать сразу после разбора, `(await api.Get&lt;TitleDetail&gt;(…)).Without(api.Features)`</summary>
    public TitleDetail Without(Features? features) => features == null ? this : this with {
        Card = Card with { Dub = Card.Dub?.Shown(features) },
        Request = features.Requests ? Request : null,
        Follow = features.Downloads ? Follow : null,
        Dubs = features.Downloads ? Dubs : Dubs.Select(d => d.OnServer).OfType<DubReach>().ToLossy(),
    };

    // То, что страница показывает по умолчанию. `versionId` — версия, выбранная здесь

    public Version? Version(string? versionId = null) { var id = versionId ?? Rest.Selection?.VersionId; return Rest.Versions.FirstOrDefault(v => v.Id == id) ?? Rest.Versions.FirstOrDefault(); }
    public AudioTrack? Audio(string? versionId = null) { var all = Version(versionId)?.Audio ?? []; return all.FirstOrDefault(a => a.Id == Rest.Selection?.AudioTrackId) ?? all.FirstOrDefault(a => a.Default) ?? all.FirstOrDefault(); }
    public SubtitleTrack? Subtitle(string? versionId = null) => (Version(versionId)?.Subtitles ?? []).FirstOrDefault(s => s.Id == Rest.Selection?.SubtitleTrackId);
    /// <summary>Своя озвучка для всех серий; null — не сериал: помнить не для чего</summary>
    public bool? AudioKept => Card.Kind == Kind.Series ? Rest.Prefs?.AudioIndex != null : null;
    /// <summary>Просит зритель, и только то, о чём ещё не просил. Кому открыт выбор раздач, ищет сам</summary>
    public bool CanAsk(Me? me) => me?.CanAsk == true && Request?.State is not (RequestState.Pending or RequestState.Approved or RequestState.Declined);
    /// <summary>Вышло, но на сервере этого сезона ещё нет или он неполный</summary>
    public bool LacksEpisodes(IReadOnlyList<Episode>? season, Date? now = null) => Available && season != null && (season.Count == 0 || season.Any(e => !e.Available && e.Aired(now)));
    /// <summary>Какой сезон открыть: прежний, если он есть, иначе тот, где остановились</summary>
    public int? OpenSeason(int? was) => was != null && Rest.Seasons.Any(s => s.Number == was) ? was : Rest.Target?.Season ?? Rest.Seasons.FirstOrDefault()?.Number;

    public sealed class Raw : Reader<TitleDetail> {
        protected override TitleDetail From(JsonElement o) {
            var rest = o.To<TitleRest>();
            // Страница тайтла важнее отметок о ней
            return new(o.To<TitleCard>(), rest, o.Maybe<bool?>("available") ?? rest.Target != null, o.Soft<TitleRequest>("request"), o.Soft<Follow>("follow"), o.Soft<AnimeInfo>("animeInfo"),
                o.SoftRows<DubReach>("dubs"), o.Soft<Premiere>("premiere"), o.Soft<SagaRef>("saga"));
        }
    }
}
public sealed record TitleRest(
    string? NativeTitle = null,
    string? Tagline = null,
    int? EndYear = null,
    Lossy<string> Countries = default,
    Lossy<string> Studios = default,
    PlayTarget? Target = null,
    Lossy<Season> Seasons = default,
    Lossy<Version> Versions = default,
    Selection? Selection = null,
    Lossy<Person> Cast = default,
    Lossy<Person> Crew = default,
    Lossy<FranchiseItem> Franchise = default,
    TitlePrefs? Prefs = null,
    // Оценки служб: прежний сервер их не присылает
    Lossy<ScoreFrom> Ratings = default);

public sealed record FoundEpisode(string TitleId, string TitleName, Episode Episode) { public string Id => Episode.Id; }
public sealed record SearchResult(Lossy<TitleCard> Titles = default, Lossy<FoundEpisode> Episodes = default, Lossy<Person> People = default) { public bool IsEmpty => Titles.Count + Episodes.Count + People.Count == 0; }

// Вне библиотеки

public sealed record DiscoverItem(
    string Provider,
    // Номер у источника описаний: у фильма и сериала может совпасть, поэтому в списках — `Key`
    int Id,
    Kind Kind,
    string Title,
    bool Anime = false,
    string? OriginalTitle = null,
    int? Year = null,
    string? Overview = null,
    string? PosterUrl = null,
    string? BackdropUrl = null,
    string? Logo = null,
    double? Rating = null,
    Lossy<string> Genres = default,
    // Уже заведён на сервере
    string? TitleId = null,
    // На сервере есть что смотреть
    bool Available = false,
    // «Потому что вам понравилось: …»
    string? Reason = null,
    // Насколько подходит, 0…100: только когда сервер уверен
    int? Match = null,
    DubMark? Dub = null,
    // Фильм ещё не вышел в хорошем качестве
    Premiere? Premiere = null) {
    /// <summary>Почему посоветовали, одной строкой</summary>
    public string? Why => Format.Join(" · ", Match is { } m ? L("Подходит на %@\u00A0%%", m) : null, Reason);
    public string Key => $"{Provider}/{Kind.Raw()}/{Id}";
}
public sealed record DiscoverResult(Lossy<DiscoverItem> Items = default);
public sealed record DiscoveredTitle(string Id);

/// <summary>Раздел витрины</summary>
public enum Scope { All, Movies, Series, Anime }
public static class ScopeNames {
    public static string Title(this Scope s) => s switch { Scope.Movies => L("Фильмы"), Scope.Series => L("Сериалы"), Scope.Anime => L("Аниме"), _ => L("Каталог") };
}

public sealed record ExploreShelf(
    string Id,
    string Title,
    string? Reason = null,
    Lossy<DiscoverItem> Items = default,
    // У полки есть своя страница
    bool More = false,
    // Полка с переключателем: первая — она сама
    Lossy<ShelfChoice>? Choices = null,
    // То же по настроению: название и подпись остаются у полки свои
    Lossy<ShelfChoice>? Tabs = null) {
    /// <summary>Что показать переключателем; из одного выбирать нечего</summary>
    public Lossy<ShelfChoice>? Switches => Choices is { Count: > 1 } ? Choices : Tabs is { Count: > 1 } ? Tabs : null;
}
public sealed record Brand(string Id, string Name, string? LogoUrl = null);

public sealed record Explore(
    // false — нет ключа TMDB, полок меньше или нет совсем
    bool Enabled = false,
    Lossy<DiscoverItem> Spotlight = default,
    Lossy<ExploreShelf> Shelves = default,
    Lossy<Brand> Brands = default,
    // Только в разделе «Фильмы»
    Lossy<Saga>? Sagas = null);
/// <summary>Листать по `Pages`: страница бывает короткой и пустой. Total — сколько нашёл провайдер; его может не быть</summary>
public sealed record ExplorePage(string Title, int Page, int Pages, Lossy<DiscoverItem> Items = default, int? Total = null);
public sealed record ExploreGenre(string Id, string Name);
/// <summary>Чем провайдер умеет отбирать каталог раздела; пусто или false — нечем</summary>
public sealed record ExploreFields(Lossy<ExploreGenre> Genres = default, Lossy<string> Countries = default, bool Status = false);
/// <summary>Варианты фильтров своего каталога: только те, что приложение показывает</summary>
public sealed record Facets(Lossy<Facets.Value> Genres = default, Lossy<Facets.Value> Countries = default, Lossy<Facets.Value> AudioLangs = default) {
    public sealed record Value([property: JsonPropertyName("value")] string Code, string Name);
}

public sealed record TitleRelease(
    string Id,
    string Title,
    string Indexer,
    long SizeBytes,
    string Source,
    int? Seeders = null,
    int? Height = null,
    // Высота не названа, но это обычное, не HD, качество
    bool? Sd = null,
    // BDRip, WEB-DL, DVDRip…
    string? Rip = null,
    string? Hdr = null,
    string? Codec = null,
    string? Voice = null,
    bool? Original = null,
    Lossy<string> Langs = default,
    Lossy<string>? Subs = null,
    Lossy<string> Studios = default,
    Lossy<int> Seasons = default,
    TitleRelease.Span? Episodes = null,
    bool Recommended = false,
    // Что внутри на самом деле, если сервер уже заглянул
    Inside? Inside = null,
    // Почему сервер такую не взял бы
    string? Rejected = null) {
    public sealed record Span(int From, int To);
}
/// <summary>Что внутри раздачи: `checked` — прочитан сам файл, `silent` — раздающие не откликнулись, остальное — смотреть нечего</summary>
public sealed record Inside(
    string State,
    string? Container = null,
    string? Codec = null,
    int? Bitrate = null,
    Lossy<Inside.Sound> Audio = default,
    Lossy<Inside.Text> Subs = default,
    // Сколько видео в раздаче
    int? Files = null) {
    /// <summary>Name — подпись дорожки в файле, Outer — отдельным файлом рядом с видео</summary>
    public sealed record Sound(string? Lang = null, string? Name = null, string? Studio = null, string? Voice = null, int? Channels = null, string? Codec = null, bool? Outer = null);
    public sealed record Text(string? Lang = null, string? Name = null, bool? Forced = null);
}

/// <summary>Событие живого ответа: `LiveItems&lt;T&gt;`, `LiveLook` или `LiveEnd`; незнакомые — null</summary>
public abstract record LiveEvent {
    /// <summary>`await foreach (var (name, data) in api.Events(…)) switch (LiveEvent.Of&lt;TitleRelease&gt;(name, data)) { … }`</summary>
    public static LiveEvent? Of<T>(string name, string data) {
        try {
            return name switch {
                "items" => Items<T>(data),
                "look" => Wire.Read<LiveLook>(data),
                "end" => Wire.Read<LiveEnd>(data),
                _ => null,
            };
        } catch (JsonException) { throw new ApiError.BadResponse(); }
    }
    private static LiveItems<T> Items<T>(string data) { using var d = JsonDocument.Parse(data); return new(d.RootElement.Must<Lossy<T>>("items")); }
}
public sealed record LiveItems<T>(Lossy<T> Items) : LiveEvent;
public sealed record LiveLook(int Done, int Total) : LiveEvent;
public sealed record LiveEnd(string? Best = null, Lossy<string>? Order = null) : LiveEvent;

/// <summary>Indexers — сколько источников включено</summary>
public sealed record ReleaseList(Lossy<TitleRelease> Items = default, Lossy<ReleaseList.Failure> Failed = default, int? Indexers = null) {
    public sealed record Failure(string Indexer, string Error, string? Code = null) {
        /// <summary>Дело за человеком: подключить свой аккаунт или войти заново</summary>
        public bool Mine => Code is "plugin_account" or "plugin_login";
    }
}

public sealed record Download(
    string Id,
    DownloadState State,
    string? Error = null,
    // false — только просмотр
    bool? Keep = null,
    string? TitleId = null,
    // Можно ли убрать вместе с файлами
    bool Removable = false);

// Заявки и слежение

public enum RequestState { Pending, Approved, Declined, Available, Unknown }
public sealed record TitleRequest(
    string Id,
    TitleCard Title,
    TitleRequest.Author User,
    RequestState State,
    Date CreatedAt,
    // Пусто — все сезоны
    Lossy<int> Seasons = default,
    string? Note = null,
    string? Reason = null) {
    public sealed record Author(string Id, string Name, string? AvatarUrl = null);

    /// <summary>Тело `POST /api/requests`</summary>
    public static JsonObject Body(string titleId, IReadOnlyCollection<int> seasons, string note) => Wire.Filled(("titleId", titleId), ("seasons", seasons.Count > 0 ? seasons : null), ("note", note.Length > 0 ? note : null));
}

public enum FollowMode { All, Future, Missing, Season }
public enum FollowAction { Download, Watch }
public sealed record Follow(
    FollowMode Mode,
    FollowAction Action,
    // Сколько вышедшего ещё не найдено
    int Missing,
    int? Season = null,
    // Выбранный сезон и добавленные заявками
    Lossy<int> Seasons = default,
    string? ProfileId = null,
    Date? CheckedAt = null) {
    /// <summary>Тело `PUT /api/titles/{id}/follow`. Профиль выбирают на сайте: здесь его только не теряем</summary>
    public static JsonObject Body(FollowMode mode, int? season, FollowAction action, string? profile) => Wire.Filled(("mode", mode), ("action", action), ("season", mode == FollowMode.Season ? season : null), ("profileId", profile));
}
public sealed record FollowSearch(string Message, Lossy<string> Taken = default);

// Подборки

public sealed record CollectionCard(
    string Id,
    string Title,
    int Count,
    bool Shared = false,
    bool Mine = false,
    Lossy<string> Posters = default,
    // Есть ли в ней тайтл, о котором спросили
    bool? Has = null);
[JsonConverter(typeof(Raw))]
public sealed record CollectionDetail(CollectionCard Card, Lossy<TitleCard> Items = default) {
    public sealed class Raw : Reader<CollectionDetail> { protected override CollectionDetail From(JsonElement o) => new(o.To<CollectionCard>(), o.Rows<TitleCard>("items")); }
}

// Уведомления

public enum NoticeKind { Episode, Available, Request, Approved, Declined, Problem, Friend, Invite, Advice, Released, Unknown }
/// <summary>Href — страница сайта, к которой ведёт новость</summary>
public sealed record Notice(string Id, NoticeKind Kind, string Title, string Text, string Href, Date At, string? Image = null, bool Read = false) {
    /// <summary>Одна и та же новость, дополненная сервером («ещё две серии»), — новая: вместе с id помним и время</summary>
    public string Trace => $"{Id}|{At.ToUnixTimeMilliseconds()}";
}
public sealed record NoticeList(int Unread, Lossy<Notice> Items = default);

/// <summary>О чём и когда сообщать на устройства; в колокольчике остаётся всё. Виды — строками: сервер мог узнать новый раньше приложения</summary>
public sealed record NotifySettings(Lossy<string>? Off = null, QuietHours? Quiet = null) {
    public bool Wants(params IReadOnlyList<string> kinds) => kinds.Any(k => Off?.Contains(k) != true);
    public NotifySettings Set(IReadOnlyList<string> kinds, bool on) => this with { Off = (Off ?? []).Where(k => !kinds.Contains(k)).Concat(on ? [] : kinds).ToLossy() };
    public static int Minutes(string clock) => clock.Split(':').Select(s => int.TryParse(s, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out var n) ? n : (int?)null).OfType<int>().ToArray() is [var h, var m] ? h * 60 + m : 0;
    public static string Clock(int minutes) => $"{minutes / 60:00}:{minutes % 60:00}";
}
/// <summary>Не беспокоить: ЧЧ:ММ в поясе человека, Offset — его разница с Гринвичем в минутах</summary>
public sealed record QuietHours(string From, string To, string? Zone = null, int? Offset = null);
/// <summary>Устройство — это вход: вышли, и уведомления кончились. Error — почему последнее не дошло</summary>
public sealed record PushDevice(string Id, string Name, string Platform, Date LastSeenAt, bool Current = false, string? Error = null);
/// <summary>Apple — администратор вставил ключ Apple: без него приложению некуда писать</summary>
public sealed record PushState(bool Apple = false, Lossy<PushDevice> Devices = default);

// Воспроизведение

public sealed record ClientCaps(string Platform, Lossy<string> Video = default, Lossy<string> Audio = default, Lossy<string> Containers = default, bool Hdr = false, int? MaxHeight = null, int? MaxChannels = null, bool Ass = false);

/// <summary>Выбор субтитров в запросе: «по настройкам» и «без субтитров» — разные вещи</summary>
public abstract record SubtitleChoice {
    public static readonly SubtitleChoice ByPreference = new Preferred(), Off = new None();
    public sealed record Track(string Id) : SubtitleChoice;
    private sealed record Preferred : SubtitleChoice;
    private sealed record None : SubtitleChoice;
}

public sealed record PlaybackRequest(
    string TitleId,
    string? EpisodeId = null,
    string? VersionId = null,
    // Раздача, которую только что выбрали: играет её файл, даже если сервер его ещё не прочитал
    string? ReleaseId = null,
    string? AudioTrackId = null,
    SubtitleChoice? Subtitle = null,
    Quality? Quality = null,
    ClientCaps? Caps = null) {
    public SubtitleChoice Subtitle { get; init; } = Subtitle ?? SubtitleChoice.ByPreference;
    /// <summary>Тело запроса. `subtitleTrackId: null` значит «без субтитров», поэтому собрано руками</summary>
    public JsonObject Json {
        get {
            var o = Wire.Filled(("titleId", TitleId), ("episodeId", EpisodeId), ("versionId", VersionId), ("releaseId", ReleaseId), ("audioTrackId", AudioTrackId), ("quality", Quality), ("caps", Caps == null ? null : Wire.Node(Caps)));
            if (Subtitle != SubtitleChoice.ByPreference) o["subtitleTrackId"] = (Subtitle as SubtitleChoice.Track)?.Id;
            return o;
        }
    }
}

public sealed record Marker(string Id, MarkerType Type, int StartMs, int EndMs, double Confidence, bool Verified = false);
public sealed record Storyboard(string Url, int Width, int Height, int Columns, int Rows, int IntervalMs, int Count);

public sealed record PlaybackSession(
    string Id,
    TitleCard Title,
    StreamMode Mode,
    string Url,
    Quality Quality,
    int DurationMs,
    int PositionMs,
    Version Version,
    Selection Selection,
    Episode? Episode = null,
    Episode? Next = null,
    Episode? Prev = null,
    Decision? Decision = null,
    Lossy<Quality> Qualities = default,
    Lossy<Version> Versions = default,
    // Играет озвучка, которую человек сделал основной
    bool? AudioKept = null,
    Lossy<SubtitleTrack> Subtitles = default,
    string? BurnedSubtitleId = null,
    Lossy<Marker> Markers = default,
    SkipSettings? Skip = null,
    Storyboard? Storyboard = null,
    bool Streaming = false) {
    public SkipSettings Skip { get; init; } = Skip ?? new();
    /// <summary>Играет скачанное: сервер о просмотре узнаёт потом</summary>
    public bool IsLocal => Url.StartsWith("file:", StringComparison.Ordinal);
}
public sealed record Decision(string Video, string Audio, string? Reason = null);

// Аниме

/// <summary>Сведения с AniList: следующая серия, персонажи, первоисточник</summary>
public sealed record AnimeInfo(
    // TV, TV_SHORT, MOVIE, ONA, OVA, SPECIAL
    string? Format = null,
    // MANGA, LIGHT_NOVEL, ORIGINAL…
    string? Source = null,
    // RELEASING, FINISHED, HIATUS, NOT_YET_RELEASED, CANCELLED
    string? Status = null,
    bool Announced = false,
    Lossy<string> Studios = default,
    int? Episodes = null,
    NextAiring? Next = null,
    Lossy<AnimeInfo.Character> Characters = default,
    // Сколько серий — филлеры и пересказы
    int? Fillers = null) {
    public sealed record Voice(string Name, string? PersonId = null, string? PhotoUrl = null);
    public sealed record Character(string Name, string? ImageUrl = null, bool Main = false, Voice? Actor = null);
}
/// <summary>Season: null — такой серии у нас ещё не заведено</summary>
public sealed record NextAiring(Date AirsAt, int Episode, int? Season = null);

/// <summary>Серия из расписания всего аниме: Mine — в списке, смотрю или слежу; Here — уже есть на сервере</summary>
public sealed record Airing(Date AirsAt, int Episode, DiscoverItem Item, string? Format = null, bool Mine = false, bool Here = false);
public sealed record AnimeSchedule(bool Ready = false, Lossy<Airing> Items = default);
