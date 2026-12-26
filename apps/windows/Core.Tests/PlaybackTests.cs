using static DalyCinema.Core.Playback;

namespace DalyCinema.Core.Tests;

public class PlaybackTests {
    private static Marker Mark(MarkerType type, int from, int to, double confidence = 0.95, bool verified = false) => new($"{type}-{from}", type, from * 1000, to * 1000, confidence, verified);
    private static readonly Marker[] saito = [Mark(MarkerType.Recap, 0, 52), Mark(MarkerType.Opening, 58, 148), Mark(MarkerType.Ending, 1310, 1400, 0.7), Mark(MarkerType.Preview, 1400, 1450)];
    private const int dur = 1_450_000;
    private static Offer? At(int ms, Marker[]? markers = null, SkipSettings? skip = null, bool hasNext = true) => OfferAt(ms, markers ?? saito, skip ?? new(), dur, hasNext);

    [Fact] public void OffersSkipThenNext() {
        Assert.Equal(new Offer.Skip(saito[1]), At(60_000));
        Assert.Null(At(55_000));
        Assert.Equal(new Offer.Next(1_310_000), At(1_311_000));
        Assert.Null(At(1_420_000, hasNext: false));
    }
    [Fact] public void AutoSkipNeedsConfidence() {
        var auto = new SkipSettings(Opening: SkipMode.Auto);
        Assert.Equal(new Offer.AutoSkip(saito[1]), At(60_000, skip: auto));
        var weak = Mark(MarkerType.Opening, 58, 148, 0.6);
        var verified = weak with { Verified = true };
        Assert.Equal(new Offer.Skip(weak), At(60_000, [weak], auto));
        Assert.Equal(new Offer.AutoSkip(verified), At(60_000, [verified], auto));
        Assert.Null(At(60_000, skip: new(Opening: SkipMode.Never)));
    }
    [Fact] public void SceneAfterCreditsIsNotLost() {
        var ending = Mark(MarkerType.Ending, 1200, 1290);
        Assert.Null(TailStart([ending], dur));
        Assert.Equal(new Offer.Skip(ending), At(1_210_000, [ending]));
        Assert.Equal(1_435_000, TailStart([], dur));
    }
    [Fact] public void StoryboardTiles() {
        var s = new Storyboard("/s/{n}.jpg", 320, 180, 10, 10, 10_000, 145);
        Assert.Equal([new Tile(0, 2, 1), new Tile(1, 3, 2), new Tile(1, 4, 4)], new[] { 125_000, 1_234_000, 99_999_999 }.Select(ms => TileAt(s, ms)!.Value));
        Assert.Null(TileAt(new("", 0, 0, 0, 0, 0, 0), 5));
    }
    [Fact] public void AudioByNameThenOrder() {
        AudioTrack[] t = [.. new[] { "a", "b" }.Select(id => new AudioTrack(id, "Русский", DubType.Multi, "aac", 2))];
        Assert.Equal([0, 1, null], new string[][] { ["b", "a"], ["Rus", "Jap"], ["Rus"] }.Select(o => AudioIndex("b", t, o)));
    }
    [Fact] public void MasterRewrite() {
        const string m = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"id1\",URI=\"audio/id1.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"a\"\nvideo.m3u8\n";
        var o = MasterPlaylist.Rewrite(m, new("http://h:1/api/play/k/master.m3u8"), new Dictionary<string, string> { ["id1"] = "Маяк \"5.1\"" });
        Assert.Contains("NAME=\"Маяк '5.1'\",URI=\"http://h:1/api/play/k/audio/id1.m3u8\"", o);
        Assert.Contains("\nhttp://h:1/api/play/k/video.m3u8\n", o);
    }
}
