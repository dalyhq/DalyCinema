using System.Text.Json.Nodes;

namespace DalyCinema.Core.Tests;

/// <summary>Те же проверки, что у сайта: apps/web/tests/stickers.test.ts</summary>
public class StickerTests {
    [Fact] public void PictureWithoutBars() {
        Assert.Equal(new Picture.Box(0, 100, 1600, 800), Picture.Place(1600, 1000, 2, filled: false));
        Assert.Equal(new Picture.Box(-200, 0, 2000, 1000), Picture.Place(1600, 1000, 2, filled: true));
        Assert.Equal(new Picture.Box(250, 0, 500, 500), Picture.Place(1000, 500, 1, filled: false));
        Assert.Equal(160, Picture.Place(160, 90, double.NaN, filled: false).Width);
    }
    [Fact] public void SamePlaceOnAnyScreen() {
        var box = Picture.Place(1600, 1000, 2, filled: false);
        Assert.Equal(new Picture.Point(0.5, 0.5), Picture.Hit(800, 500, box));
        Assert.Null(Picture.Hit(800, 50, box));
        Assert.Null(Picture.Hit(0, 0, new(0, 0, 0, 0)));
    }
    [Fact] public void DrawingsSitStraight() {
        var s = new StickerThrow("ff", "a", "Лев", Sticker.Drawings[0], 0, 0, 0.2);
        Assert.True(s.Tilt == 0 && s.Sticker is { Drawing: "glasses", Foreign: false });
        Assert.Equal(255 % 21 - 10, (s with { Sticker = Sticker.Emoji[0] }).Tilt);
        Assert.Null(new Sticker("1", "Мем", "/api/stickers/1/image").Drawing);
    }
    [Fact] public void NotTooOften() {
        var t = new Throttle();
        Assert.Equal([.. Enumerable.Repeat(true, 6), false], Enumerable.Range(0, 7).Select(n => t.Allows(n * 100)).ToArray());
        Assert.True(t.Allows(6500));
    }
    [Fact] public void SoundsAndClips() {
        var s = Read<Sticker>("""{"id":"1","name":"Бам","imageUrl":"/stickers/crown.png","soundUrl":"/s","soundIcon":"💥","soundColor":"red","width":1,"height":1,"mine":true}""");
        Assert.True(s is { Loud: true, Voiceable: true, SoundIcon: "💥", SoundColor: "red" } && Sticker.Drawings[0].Voiceable && !Sticker.Emoji[0].Voiceable);
        Assert.Equal(180, (new StickerThrow("ff", "a", "Лев", s, 0, 0, 0.2) with { Angle = 180 }).Tilt);
        Assert.Contains("\"angle\":-90", new RoomSay.Sticker("1", new(0.5, 0.5, 0.3, -90)).Text);
        Assert.DoesNotContain("angle", new RoomSay.Sticker("1", new(0.5, 0.5, 0.3)).Text);
        var p = Read<KlipyPage>("""{"result":true,"data":{"data":[{"slug":"boat","title":"Лодка","file":{"mp4":"https://static.klipy.com/a.mp4","webp":"https://static.klipy.com/a.webp"},"file_meta":{"mp4":{"width":1280,"height":592}}},{"slug":"mute","file":{"gif":"https://static.klipy.com/b.gif"}}],"has_next":false}}""");
        var g = Assert.Single(p.Gifs(GifKind.Clips, "лодка"));
        Assert.True(g is { ClipUrl: "https://static.klipy.com/a.mp4", Id: "https://static.klipy.com/a.webp", Width: 1280 });
        Assert.Contains("a.mp4", new RoomSay.Gif(g, new(0.5, 0.5, 0.3)).Text);
    }
    [Fact] public void KlipyAnswers() {
        static string File(int n) => $$"""{"url":"https://static.klipy.com/{{n}}.webp","width":200,"height":100,"size":{{n}}}""";
        var p = Read<KlipyPage>($$$"""{"result":true,"data":{"data":[{"id":7,"slug":"cat-7","title":"Кот","file":{"hd":{"webp":{{{File(9_000_000)}}} },"md":{"webp":{{{File(500)}}} },"xs":{"webp":{{{File(10)}}} } } },{"id":8,"slug":"empty","file":{}}],"has_next":true}}""");
        var g = Assert.Single(p.Gifs(GifKind.Gifs, "кот"));
        Assert.True(g is { ImageUrl: "https://static.klipy.com/500.webp", Gif.Thumb: "https://static.klipy.com/10.webp", Aspect: 2, Foreign: true } && p.Data?.HasNext == true);
        Assert.Equal("https://api.klipy.com/api/v1/k/stickers/trending?page=2&per_page=24&customer_id=me&content_filter=high&locale=ru&format_filter=webp%2Cgif",
            KlipyPage.Url(new("https://api.klipy.com/api/v1/k", "me", "high"), GifKind.Stickers, "", 2, "ru"));
        // Windows сама крутит только GIF
        Assert.EndsWith("&format_filter=gif&q=%D0%BA%D0%BE%D1%82", KlipyPage.Url(new("https://api.klipy.com/api/v1/k", "me", "high"), GifKind.Gifs, "кот", 1, "ru", "gif"));
    }
}

public class HealthTests {
    private static JsonObject Take(Health h, double now, Health.Counted? c = null, double? drift = null) => h.Take(now, c ?? new(), aheadMs: 9000, rate: 1, driftMs: drift, hidden: false);
    private static IEnumerable<int> Of(JsonObject o, params string[] keys) => keys.Select(k => int.Parse(o[k]!.ToJsonString()));

    [Fact] public void CountsPlayAndStalls() {
        var h = new Health(0);
        // Первая загрузка — не ожидание
        h.State(playing: false, waiting: true, 0);
        h.State(playing: true, waiting: false, 2000);
        h.State(playing: false, waiting: true, 6000);
        h.State(playing: true, waiting: false, 7500);
        var o = Take(h, 10_000, new(7, 5e6), drift: 12.6);
        Assert.Equal([6500, 1, 1500, 10_000, 7, 13, 5_000_000], Of(o, "playedMs", "stalls", "stallMs", "ms", "dropped", "driftMs", "netBps"));
        // Дальше — только новое
        var next = Take(h, 20_000, new(9));
        Assert.Equal([10_000, 0, 2], Of(next, "playedMs", "stalls", "dropped"));
        Assert.True(!next.ContainsKey("netBps") && !next.ContainsKey("driftMs") && !next.ContainsKey("error"));
    }
    [Fact] public void SeekIsNotAStall() {
        var h = new Health(0);
        h.State(playing: true, waiting: false, 0);
        h.Seek(1000);
        h.State(playing: false, waiting: true, 1000);
        h.State(playing: true, waiting: false, 3000);
        Assert.Equal([1, 0, 0, 2000], Of(Take(h, 4000), "seeks", "stalls", "stallMs", "playedMs"));
    }
}
