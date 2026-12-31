using System.Collections;
using System.Globalization;
using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace DalyCinema.Core;

/// <summary>JSON приложения. Приложение обновляется реже сервера: незнакомое поле пропускаем, незнакомое значение перечисления — запасное</summary>
public static class Wire {
    public static JsonSerializerOptions Json { get; } = Make();

    private static JsonSerializerOptions Make() {
        var o = new JsonSerializerOptions {
            TypeInfoResolver = WireContext.Default, PropertyNamingPolicy = JsonNamingPolicy.CamelCase, DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull, IgnoreReadOnlyProperties = true,
            // Нет обязательного поля — ошибка, а не ноль и не null
            RespectRequiredConstructorParameters = true, NumberHandling = JsonNumberHandling.AllowReadingFromString, AllowTrailingCommas = true, Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
        };
        foreach (var c in Enums.Concat(Lists)) o.Converters.Add(c);
        o.MakeReadOnly();
        return o;
    }
    /// <summary>Перечисления и запасное значение каждого. Без запасного — те, что пишем сами</summary>
    private static JsonConverter[] Enums => [
        new LenientEnum<Kind>(Kind.Movie), new LenientEnum<Role>(Role.Unknown), new LenientEnum<MarkerType>(MarkerType.Unknown), new LenientEnum<SkipMode>(SkipMode.Ask), new LenientEnum<DubType>(DubType.Unknown),
        new LenientEnum<SubtitleMode>(SubtitleMode.Auto), new LenientEnum<Quality>(Quality.Original), new LenientEnum<SubtitleFormat>(SubtitleFormat.Vtt), new LenientEnum<HDR>(HDR.Unknown), new LenientEnum<PlayState>(PlayState.Start),
        new LenientEnum<WatchStatus>(WatchStatus.Unknown), new LenientEnum<StreamMode>(StreamMode.Hls), new LenientEnum<DownloadState>(DownloadState.Unknown), new LenientEnum<RequestState>(RequestState.Unknown),
        new LenientEnum<FollowMode>(FollowMode.All), new LenientEnum<FollowAction>(FollowAction.Download), new LenientEnum<NoticeKind>(NoticeKind.Unknown), new LenientEnum<SharedFriends>(SharedFriends.Off),
        new LenientEnum<FriendRelation>(FriendRelation.None), new LenientEnum<FriendState>(FriendState.Watched), new LenientEnum<RecapLook>(RecapLook.Fact), new LenientEnum<ImportState>(ImportState.Unknown),
        new LenientEnum<CopyState>(CopyState.Queued), new LenientEnum<RoomState>(RoomState.Paused), new LenientEnum<Upscale>(Upscale.Off),
        new LenientEnum<Scope>(), new LenientEnum<CatalogSource>(), new LenientEnum<GifKind>(), new LenientEnum<SavedState>(),
    ];
    /// <summary>Виды списков. Новый вид — новая строка здесь; забытое ловит проверка</summary>
    private static JsonConverter[] Lists => [
        new LossyConverter<string>(), new LossyConverter<int>(), new LossyConverter<Role>(), new LossyConverter<Quality>(), new LossyConverter<OwnAgents.Computer>(), new LossyConverter<Device>(), new LossyConverter<TitleCard>(),
        new LossyConverter<ContinueItem>(), new LossyConverter<Shelf>(), new LossyConverter<Spotlight>(), new LossyConverter<Genre>(), new LossyConverter<Person>(), new LossyConverter<Episode>(), new LossyConverter<Season>(),
        new LossyConverter<AudioTrack>(), new LossyConverter<SubtitleTrack>(), new LossyConverter<Version>(), new LossyConverter<FranchiseItem>(), new LossyConverter<FoundEpisode>(), new LossyConverter<DiscoverItem>(),
        new LossyConverter<ExploreShelf>(), new LossyConverter<Brand>(), new LossyConverter<ExploreGenre>(), new LossyConverter<Facets.Value>(), new LossyConverter<TitleRelease>(), new LossyConverter<Inside.Sound>(),
        new LossyConverter<Inside.Text>(), new LossyConverter<ReleaseList.Failure>(), new LossyConverter<Download>(), new LossyConverter<TitleRequest>(), new LossyConverter<CollectionCard>(), new LossyConverter<Notice>(),
        new LossyConverter<PushDevice>(), new LossyConverter<Marker>(), new LossyConverter<AnimeInfo.Character>(), new LossyConverter<Airing>(), new LossyConverter<ShelfChoice>(), new LossyConverter<Saga>(), new LossyConverter<SagaPart>(),
        new LossyConverter<ScoreFrom>(), new LossyConverter<DubReach>(), new LossyConverter<Studio>(), new LossyConverter<Friend>(), new LossyConverter<FriendBrief>(), new LossyConverter<FoundPerson>(), new LossyConverter<TitleFriend>(),
        new LossyConverter<RoomLine>(), new LossyConverter<Room>(), new LossyConverter<RoomPerson>(), new LossyConverter<Blocked>(), new LossyConverter<MyShow>(), new LossyConverter<OwnShelf>(), new LossyConverter<OwnRow>(),
        new LossyConverter<RecapCard>(), new LossyConverter<RecapCard.Item>(), new LossyConverter<RecapCard.Bar>(), new LossyConverter<RecapCard.Fact>(), new LossyConverter<Sticker>(), new LossyConverter<KlipyPage.Item>(),
        new LossyConverter<PluginSetting>(), new LossyConverter<PluginSetting.Option>(), new LossyConverter<PluginAction>(), new LossyConverter<PluginDoor>(), new LossyConverter<PluginSection>(), new LossyConverter<PluginBlock>(),
        new LossyConverter<PluginStat>(), new LossyConverter<PluginPress>(), new LossyConverter<PluginLine>(), new LossyConverter<PluginTab>(), new LossyConverter<PluginPoint>(), new LossyConverter<Lossy<string>>(),
        new LossyConverter<PluginLogin>(), new LossyConverter<MyPlugin>(), new LossyConverter<MyCatalog.Item>(), new LossyConverter<OfflineOptions.Size>(), new LossyConverter<OfflineNow>(), new LossyConverter<SavedVideo>(),
        new LossyConverter<OfflineReport.Seen>(), new LossyConverter<HuntSource>(), new LossyConverter<AgentSource>(), new LossyConverter<AppFile>(),
    ];

    /// <summary>Не разобралось — JsonException; в ответах сервера её превращает в понятные слова `Api`</summary>
    public static T Read<T>(byte[] json) => ReadOrNull<T>(json) ?? throw new JsonException("пусто");
    /// <summary>Сервер вправе ответить и `null`: импорта ещё не было, гифок нет</summary>
    public static T? ReadOrNull<T>(byte[] json) => JsonSerializer.Deserialize(WithoutNulls(json), Json.For<T>());
    public static T Read<T>(string json) => Read<T>(Encoding.UTF8.GetBytes(json));
    public static byte[] Write<T>(T value) => JsonSerializer.SerializeToUtf8Bytes(value, Json.For<T>());
    public static JsonNode Node<T>(T value) => JsonSerializer.SerializeToNode(value, Json.For<T>())!;

    /// <summary>
    /// `"поле": null` — то же, что поля нет: берётся значение по умолчанию. Такие пары забиваем пробелами вместе с запятой после них;
    /// запятую перед последней парой разборщику разрешено не заметить
    /// </summary>
    internal static ReadOnlySpan<byte> WithoutNulls(byte[] json) {
        // BOM разборщик не любит
        var start = json.AsSpan().StartsWith("\uFEFF"u8) ? 3 : 0;
        var r = new Utf8JsonReader(json.AsSpan(start), new() { AllowTrailingCommas = true });
        List<(int From, int To)>? empty = null;
        var (key, named) = (0, false);
        while (r.Read()) {
            if (r.TokenType == JsonTokenType.Null && named) {
                var end = (int)r.BytesConsumed + start;
                while (end < json.Length && json[end] is (byte)' ' or (byte)'\n' or (byte)'\r' or (byte)'\t') end++;
                (empty ??= []).Add((key, end < json.Length && json[end] == ',' ? end + 1 : (int)r.BytesConsumed + start));
            }
            if (named = r.TokenType == JsonTokenType.PropertyName) key = (int)r.TokenStartIndex + start;
        }
        if (empty != null) { json = [.. json]; foreach (var (from, to) in empty) json.AsSpan(from, to - from).Fill((byte)' '); }
        return json.AsSpan(start);
    }

    /// <summary>Тело запроса из пар: `Wire.Body(("name", "Мира"), ("langs", new[] { "ru" }), ("email", null))`. `null` так и уходит — им стирают</summary>
    public static JsonObject Body(params ReadOnlySpan<(string Name, object? Value)> fields) {
        var o = new JsonObject();
        foreach (var (k, v) in fields) o[k] = Element(v);
        return o;
    }
    /// <summary>То же, но пустое не пишем вовсе</summary>
    public static JsonObject Filled(params ReadOnlySpan<(string Name, object? Value)> fields) {
        var o = new JsonObject();
        foreach (var (k, v) in fields) if (v != null) o[k] = Element(v);
        return o;
    }
    internal static JsonNode? Element(object? v) => v switch {
        null => null,
        JsonNode n => n.DeepClone(),
        string s => JsonValue.Create(s),
        bool b => JsonValue.Create(b),
        int n => JsonValue.Create(n),
        long n => JsonValue.Create(n),
        double n => JsonValue.Create(n),
        // Через текст: иначе 1.1f уехало бы как 1.10000002384186
        float n => JsonValue.Create(double.Parse(n.ToString(CultureInfo.InvariantCulture), CultureInfo.InvariantCulture)),
        Enum e => JsonValue.Create(e.Raw()),
        IEnumerable<KeyValuePair<string, object?>> map => new JsonObject(map.Select(p => KeyValuePair.Create(p.Key, Element(p.Value)))),
        IEnumerable list => new JsonArray([.. list.Cast<object?>().Select(Element)]),
        _ => throw new ArgumentException($"не умею класть в JSON {v.GetType()}"),
    };
}

/// <summary>Всё, что приходит и уходит в JSON. Вложенное находится само; здесь — ответы целиком и то, что внутри собранных руками (Reader)</summary>
[JsonSourceGenerationOptions(GenerationMode = JsonSourceGenerationMode.Metadata)]
[JsonSerializable(typeof(string)), JsonSerializable(typeof(int?)), JsonSerializable(typeof(long)), JsonSerializable(typeof(double)), JsonSerializable(typeof(bool?)), JsonSerializable(typeof(Dictionary<string, string>)), JsonSerializable(typeof(Dictionary<string, PluginValue>))]
// Одинаковые имена внутри разных моделей
[JsonSerializable(typeof(DubReach.Place), TypeInfoPropertyName = "DubPlace"), JsonSerializable(typeof(TitleFriend.Place), TypeInfoPropertyName = "FriendPlace"), JsonSerializable(typeof(Inside.Sound), TypeInfoPropertyName = "InsideSound"), JsonSerializable(typeof(Room.Sound), TypeInfoPropertyName = "RoomSound")]
[JsonSerializable(typeof(Lossy<Inside.Sound>), TypeInfoPropertyName = "InsideSounds"), JsonSerializable(typeof(Lossy<MyCatalog.Item>), TypeInfoPropertyName = "CatalogItems"), JsonSerializable(typeof(Lossy<KlipyPage.Item>), TypeInfoPropertyName = "KlipyItems")]
[JsonSerializable(typeof(ApiError.Failure), TypeInfoPropertyName = "ApiFailure"), JsonSerializable(typeof(ApiError.Failure.E), TypeInfoPropertyName = "ApiFailureE")]
// Вход и человек
[JsonSerializable(typeof(AuthMethods)), JsonSerializable(typeof(Me)), JsonSerializable(typeof(UserSettings)), JsonSerializable(typeof(OwnAgents)), JsonSerializable(typeof(MyHub)), JsonSerializable(typeof(HomeTied)), JsonSerializable(typeof(DeviceStart)), JsonSerializable(typeof(DevicePoll)), JsonSerializable(typeof(Lossy<Device>))]
[JsonSerializable(typeof(Entered)), JsonSerializable(typeof(NoticeList)), JsonSerializable(typeof(PushState)), JsonSerializable(typeof(Lossy<Blocked>))]
// Каталог
[JsonSerializable(typeof(Page<TitleCard>)), JsonSerializable(typeof(Lossy<TitleCard>)), JsonSerializable(typeof(Lossy<ContinueItem>)), JsonSerializable(typeof(Glance)), JsonSerializable(typeof(Shelf)), JsonSerializable(typeof(Lossy<Shelf>)), JsonSerializable(typeof(Lossy<Spotlight>)), JsonSerializable(typeof(Home))]
[JsonSerializable(typeof(Soundtrack.Answer), TypeInfoPropertyName = "SoundtrackAnswer"), JsonSerializable(typeof(Lossy<Genre>)), JsonSerializable(typeof(PersonDetail)), JsonSerializable(typeof(Lossy<Episode>)), JsonSerializable(typeof(VersionsResponse)), JsonSerializable(typeof(TitleDetail)), JsonSerializable(typeof(TitleRest)), JsonSerializable(typeof(SearchResult))]
[JsonSerializable(typeof(TitleRequest)), JsonSerializable(typeof(Lossy<TitleRequest>)), JsonSerializable(typeof(Follow)), JsonSerializable(typeof(FollowSearch)), JsonSerializable(typeof(AnimeInfo)), JsonSerializable(typeof(AnimeSchedule)), JsonSerializable(typeof(Lossy<DubReach>)), JsonSerializable(typeof(Premiere)), JsonSerializable(typeof(SagaRef))]
[JsonSerializable(typeof(DiscoverResult)), JsonSerializable(typeof(DiscoveredTitle)), JsonSerializable(typeof(Explore)), JsonSerializable(typeof(ExplorePage)), JsonSerializable(typeof(ExploreFields)), JsonSerializable(typeof(Facets)), JsonSerializable(typeof(Facets.Value), TypeInfoPropertyName = "FacetValue"), JsonSerializable(typeof(Saga)), JsonSerializable(typeof(Lossy<Saga>))]
[JsonSerializable(typeof(Lossy<CollectionCard>)), JsonSerializable(typeof(CollectionCard)), JsonSerializable(typeof(CollectionDetail)), JsonSerializable(typeof(Marks)), JsonSerializable(typeof(Lossy<MyShow>)), JsonSerializable(typeof(Recall)), JsonSerializable(typeof(MyDubs)), JsonSerializable(typeof(Lossy<Studio>))]
[JsonSerializable(typeof(OwnShelf)), JsonSerializable(typeof(Lossy<OwnShelf>)), JsonSerializable(typeof(OwnRow)), JsonSerializable(typeof(Lossy<OwnRow>)), JsonSerializable(typeof(Lossy<DiscoverItem>)), JsonSerializable(typeof(ListExport)), JsonSerializable(typeof(ListImport))]
// Раздачи
[JsonSerializable(typeof(ReleaseList)), JsonSerializable(typeof(Lossy<TitleRelease>)), JsonSerializable(typeof(ReleaseList.Failure), TypeInfoPropertyName = "ReleaseFailure"), JsonSerializable(typeof(Lossy<ReleaseList.Failure>)), JsonSerializable(typeof(Inside))]
[JsonSerializable(typeof(LiveLook)), JsonSerializable(typeof(LiveEnd)), JsonSerializable(typeof(HuntStart)), JsonSerializable(typeof(HuntSaid)), JsonSerializable(typeof(Download)), JsonSerializable(typeof(Lossy<Download>))]
// Просмотр
[JsonSerializable(typeof(ClientCaps)), JsonSerializable(typeof(PlaybackSession)), JsonSerializable(typeof(FoundSubtitles)), JsonSerializable(typeof(OfflineOrder)), JsonSerializable(typeof(OfflineOptions)), JsonSerializable(typeof(OfflineCopy)), JsonSerializable(typeof(Lossy<OfflineNow>)), JsonSerializable(typeof(OfflineReport))]
[JsonSerializable(typeof(SavedVideo)), JsonSerializable(typeof(SavedIndex)), JsonSerializable(typeof(Room)), JsonSerializable(typeof(Lossy<Room>)), JsonSerializable(typeof(RoomHear)), JsonSerializable(typeof(ServerTime)), JsonSerializable(typeof(StickerThrow)), JsonSerializable(typeof(Lossy<RoomLine>))]
[JsonSerializable(typeof(Sticker)), JsonSerializable(typeof(Lossy<Sticker>)), JsonSerializable(typeof(GifAccess)), JsonSerializable(typeof(KlipyPage)), JsonSerializable(typeof(KlipyPage.Item), TypeInfoPropertyName = "KlipyItem")]
// Друзья и итоги года
[JsonSerializable(typeof(FriendList)), JsonSerializable(typeof(FriendPage)), JsonSerializable(typeof(FriendAnswer)), JsonSerializable(typeof(FoundPerson)), JsonSerializable(typeof(Lossy<FoundPerson>)), JsonSerializable(typeof(Lossy<TitleFriend>)), JsonSerializable(typeof(TitleFriend))]
[JsonSerializable(typeof(Recap)), JsonSerializable(typeof(RecapInvite)), JsonSerializable(typeof(RecapLook?)), JsonSerializable(typeof(RecapGuess)), JsonSerializable(typeof(RecapCard.Item), TypeInfoPropertyName = "RecapItem"), JsonSerializable(typeof(Lossy<RecapCard.Item>), TypeInfoPropertyName = "RecapItems"), JsonSerializable(typeof(Lossy<RecapCard.Bar>)), JsonSerializable(typeof(Lossy<RecapCard.Fact>))]
// Плагины
[JsonSerializable(typeof(PluginValue)), JsonSerializable(typeof(Lossy<PluginSetting>)), JsonSerializable(typeof(Lossy<PluginAction>)), JsonSerializable(typeof(PluginDone)), JsonSerializable(typeof(Lossy<PluginDoor>)), JsonSerializable(typeof(PluginPage)), JsonSerializable(typeof(Lossy<PluginSection>))]
[JsonSerializable(typeof(Lossy<PluginStat>)), JsonSerializable(typeof(Lossy<PluginPress>)), JsonSerializable(typeof(Lossy<PluginLine>)), JsonSerializable(typeof(Lossy<PluginTab>)), JsonSerializable(typeof(Lossy<PluginPoint>)), JsonSerializable(typeof(Lossy<Lossy<string>>))]
[JsonSerializable(typeof(MyPlugin)), JsonSerializable(typeof(Lossy<MyPlugin>)), JsonSerializable(typeof(MyCatalog)), JsonSerializable(typeof(MyCatalog.Item), TypeInfoPropertyName = "CatalogItem"), JsonSerializable(typeof(PluginOffer)), JsonSerializable(typeof(PluginOAuthStart)), JsonSerializable(typeof(PluginTested)), JsonSerializable(typeof(PluginFinished))]
// Обновление и домашний агент
[JsonSerializable(typeof(AppsInfo)), JsonSerializable(typeof(UpdateMemo))]
[JsonSerializable(typeof(AgentConfig)), JsonSerializable(typeof(AgentToken)), JsonSerializable(typeof(AgentInfo)), JsonSerializable(typeof(Lossy<AgentSource>))]
internal sealed partial class WireContext : JsonSerializerContext;
