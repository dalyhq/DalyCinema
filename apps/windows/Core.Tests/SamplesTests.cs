using System.Reflection;
using System.Text.Json;

namespace DalyCinema.Core.Tests;

/// <summary>Настоящие ответы мока сервера (`bun tools/mock.mjs`), сохранённые в samples: читаются все и не пусты</summary>
public class SamplesTests {
    internal static byte[] Sample(string name) => File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "samples", name + ".json"));
    private static T Read<T>(string name) => Wire.Read<T>(Sample(name));
    /// <summary>Сколько элементов прислал сервер: терпимый разбор молча терял бы их</summary>
    private static int Sent(string name, string? key = null) { using var d = JsonDocument.Parse(Sample(name)); return (key == null ? d.RootElement : d.RootElement.GetProperty(key)).GetArrayLength(); }
    private static Lossy<T> All<T>(string name, string? key = null, Func<Lossy<T>>? of = null) {
        var list = of == null ? Read<Lossy<T>>(name) : of();
        Assert.NotEmpty(list);
        Assert.Equal(Sent(name, key), list.Count);
        return list;
    }

    [Fact] public void People() {
        var me = Read<Me>("me");
        Assert.Contains(Role.Admin, me.Roles);
        Assert.NotEmpty(me.Name);
        Assert.Equal(SkipMode.Ask, me.Settings.Skip.Recap);
        Assert.NotEmpty(Read<AuthMethods>("auth-methods").ServerName);
        Assert.NotEmpty(Read<DeviceStart>("device-start").UserCode);
        All<Device>("devices");
        var agents = Read<OwnAgents>("own-agents");
        Assert.Equal(Sent("own-agents", "computers"), agents.Computers.Count);
        Assert.NotNull(agents.Shared);
        All("notifications", "items", () => Read<NoticeList>("notifications").Items);
        Assert.False(Read<PushState>("push").Apple);
        var friends = Read<FriendList>("friends");
        All("friends", "friends", () => friends.Friends);
        Assert.NotNull(Read<FriendPage>("friend").Friend.Name);
        All<FoundPerson>("friends-search");
    }
    [Fact] public void Catalog() {
        var home = Read<Home>("home");
        All("home", "shelves", () => home.Shelves);
        All("home", "spotlight", () => home.Spotlight);
        Assert.All(home.Shelves, s => Assert.False(s.IsEmpty));
        Assert.Contains(home.Shelves, s => s.IsContinue);
        All("titles", "items", () => Read<Page<TitleCard>>("titles").Items);
        foreach (var name in new[] { "series", "movie" }) {
            var t = Read<TitleDetail>(name);
            Assert.NotEmpty(t.Card.Title);
            Assert.True(t.Available);
            All(name, "cast", () => t.Rest.Cast);
        }
        var series = Read<TitleDetail>("series");
        All("series", "seasons", () => series.Rest.Seasons);
        Assert.NotNull(series.Rest.Target);
        Assert.NotNull(series.Anime);
        All<Episode>("episodes");
        var versions = Read<VersionsResponse>("versions");
        All("versions", "versions", () => versions.Versions);
        Assert.All(versions.Versions, v => Assert.NotEmpty(v.Audio));
        Assert.NotNull(versions.Selection.VersionId);
        Assert.NotEmpty(Read<Glance>("glance").Card.Id);
        All<TitleCard>("similar");
        All("recall", "episodes", () => Read<Recall>("recall").Episodes);
        All<TitleFriend>("title-friends");
        All("facets", "genres", () => Read<Facets>("facets").Genres);
        All("facets", "audioLangs", () => Read<Facets>("facets").AudioLangs);
        All<Genre>("genres");
        All("person", "titles", () => Read<PersonDetail>("person").Titles);
        var found = Read<SearchResult>("search");
        All("search", "titles", () => found.Titles);
        All<CollectionCard>("collections");
        All("collection", "items", () => Read<CollectionDetail>("collection").Items);
        All<MyShow>("watching");
        All<OwnShelf>("shelves");
        Assert.All(All<OwnRow>("shelf-rows"), r => Assert.False(r.IsEmpty));
        All<Studio>("studios");
        All("dubs", "studios", () => Read<MyDubs>("dubs").Studios);
        Assert.True(Read<AnimeSchedule>("schedule").Ready);
        var recap = Read<Recap>("recap");
        All("recap", "cards", () => recap.Cards);
        Assert.NotNull(recap.Finale);
        Assert.Contains(recap.Cards, c => c.Guess != null);
        Assert.Equal(231, Read<ListExport>("lists-export")[ListKind.Json]);
    }
    [Fact] public void EverythingElseInCinema() {
        foreach (var name in new[] { "explore", "explore-movies" }) {
            var x = Read<Explore>(name);
            Assert.True(x.Enabled);
            All(name, "spotlight", () => x.Spotlight);
            Assert.All(All(name, "shelves", () => x.Shelves), s => Assert.NotEmpty(s.Items));
        }
        All("explore-movies", "sagas", () => Read<Explore>("explore-movies").Sagas!.Value);
        All("explore-page", "items", () => Read<ExplorePage>("explore-page").Items);
        All("explore-filters", "genres", () => Read<ExploreFields>("explore-filters").Genres);
        All("sagas", "parts", () => Read<Saga>("sagas").Parts!.Value);
        Assert.NotEmpty(Read<DiscoveredTitle>("discover-adopt").Id);
        Assert.Empty(Read<DiscoverResult>("discover").Items);
    }
    [Fact] public void Watching() {
        var s = Read<PlaybackSession>("playback");
        All("playback", "markers", () => s.Markers);
        All("playback", "versions", () => s.Versions);
        All("playback", "qualities", () => s.Qualities);
        All("playback", "subtitles", () => s.Subtitles);
        Assert.NotNull(s.Storyboard);
        Assert.NotEmpty(s.Version.Audio);
        All("offline-options", "qualities", () => Read<OfflineOptions>("offline-options").Qualities);
        Assert.NotNull(Read<OfflineCopy>("offline").Session);
        All<OfflineNow>("offline-sync");
        Assert.All(All<Room>("rooms"), r => Assert.NotEmpty(r.People));
        Assert.NotNull(Read<Room>("room").Episode);
        Assert.All(All("releases", "items", () => Read<ReleaseList>("releases").Items), r => Assert.NotEmpty(Format.ReleaseMeta(r)));
        All<Download>("downloads");
        Assert.All(All<TitleRequest>("requests"), r => Assert.NotEqual(RequestState.Unknown, r.State));
        Assert.NotEmpty(Read<FollowSearch>("follow-search").Message);
    }
    [Fact] public void Plugins() {
        All<MyPlugin>("plugins");
        All("plugin-catalog", "plugins", () => Read<MyCatalog>("plugin-catalog").Plugins);
        All<PluginAction>("plugin-actions");
        All<PluginDoor>("plugin-pages");
        Assert.All(All<PluginSection>("plugin-sections"), s => Assert.DoesNotContain(new PluginBlock.Unknown(), s.Blocks));
        var page = Read<PluginPage>("plugin-page-pl2");
        Assert.DoesNotContain(new PluginBlock.Unknown(), All("plugin-page-pl2", "blocks", () => page.Blocks));
    }
    [Fact] public void Agent() {
        Assert.NotEmpty(Read<AgentToken>("admin-agent-token").Token);
        Assert.NotNull(Read<AgentInfo>("admin-agent"));
        Assert.Contains(All<AgentSource>("admin-indexers").Concat(All<AgentSource>("admin-plugins")), s => s.ViaAgent == true);
    }

    /// <summary>Забытый вид списка или модели выяснился бы только на живом ответе</summary>
    [Fact] public void EveryModelIsKnownToTheSerializer() {
        var seen = new HashSet<Type>();
        var types = typeof(Wire).Assembly.GetTypes().Where(t => t.IsPublic || t.IsNestedPublic).SelectMany(t => t.GetProperties(BindingFlags.Public | BindingFlags.Instance)).Select(p => Nullable.GetUnderlyingType(p.PropertyType) ?? p.PropertyType)
            .Where(t => t.IsGenericType && t.GetGenericTypeDefinition() == typeof(Lossy<>) && !t.ContainsGenericParameters)
            // Своё, не с сервера
            .Where(t => t != typeof(Lossy<CatalogFields.Choice>) && t != typeof(Lossy<Cue.Run>));
        foreach (var t in types.Where(seen.Add)) {
            Assert.True(Wire.Json.GetTypeInfo(t).Converter.GetType() is { IsGenericType: true } c && c.GetGenericTypeDefinition() == typeof(LossyConverter<>), t.ToString());
            Assert.NotNull(Wire.Json.GetTypeInfo(t.GetGenericArguments()[0]));
        }
        Assert.True(seen.Count > 50);
    }
}
