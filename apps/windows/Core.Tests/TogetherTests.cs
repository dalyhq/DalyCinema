using System.Text.Json.Nodes;

namespace DalyCinema.Core.Tests;

/// <summary>Те же проверки, что у сайта: apps/web/tests/together.test.ts</summary>
public class TogetherTests {
    private static readonly double zero = ServerTime.Of("2026-01-01T00:00:00.000Z")!.Value.Ms;
    private static Room Of(RoomState state = RoomState.Playing, double ms = 1000, (string, bool)[]? people = null, string id = "r") =>
        new(id, new("t", Kind.Movie, "Т"), new("a", "a"), (people ?? []).Select(p => new RoomPerson(p.Item1, p.Item1, p.Item2)).ToLossy(), state, ms, new(zero));

    /// <summary>Плеер в воображении: идёт со своей скоростью, перемотка занимает `lag` мс</summary>
    private static (List<(int T, double D)> Log, int Seeks) Play(double drift, double lag = 0, double speed = 1, int ms = 30_000) {
        var k = new Keeper();
        var (d, hold, seeks, log) = (drift, 0.0, 0, new List<(int, double)>());
        for (var t = 0; t < ms; t += 250) {
            if (hold > 0) { var h = Math.Min(hold, 250); hold -= h; d -= h; continue; }
            var s = k.Next(d, t);
            if (s.Seek is { } to) { seeks++; d = to; hold = lag; }
            log.Add((t, d));
            d += 250 * (s.Rate * speed - 1);
        }
        return (log, seeks);
    }

    [Fact] public void ClockTrustsFastestAnswer() {
        var c = new ServerClock();
        Assert.True(!c.Known && c.Now(5) == 5);
        c.Pong(sent: 1000, now: 6200, got: 1400);
        c.Pong(sent: 2000, now: 7010, got: 2020);
        Assert.True(c.Known && c.Now(3000) == 8000);
        // Мусор не в счёт
        c.Pong(sent: 10, now: 0, got: 0);
        c.Pong(sent: 0, now: double.NaN, got: 1);
        Assert.Equal(8000, c.Now(3000));
    }
    [Fact] public void ClockForgetsOldAnswers() {
        var c = new ServerClock();
        c.Pong(sent: 0, now: 100, got: 0);
        for (var i = 1; i <= 8; i++) c.Pong(sent: i * 1000, now: i * 1000 + 510, got: i * 1000 + 20);
        Assert.Equal(500, c.Now(0));
    }
    [Fact] public void ServerTimeKeepsMilliseconds() =>
        Assert.Equal([5010.0, 5000.0, 123.0, null], new[] { "2026-01-01T00:00:05.010Z", "2026-01-01T00:00:05Z", "2026-01-01T03:00:00.123456+03:00", "не время" }.Select(s => ServerTime.Of(s)?.Ms - zero));

    [Fact] public void RoomPosition() {
        Assert.Equal(3500, Of().Position(zero + 2500));
        Assert.Equal(1000, Of(RoomState.Paused).Position(zero + 2500));
        Assert.Equal(1000, Of().Position(zero - 400));
        Assert.Equal(5000, Of().Position(zero + 9e6, 5000));
    }

    [Fact] public void NearIsLeftAlone() => Assert.Equal(new Keeper.Step(1), new Keeper().Next(40, 0));
    [Fact] public void RateIsGentle() {
        foreach (var d in new double[] { -250, -120, -61, 61, 120, 250 }) { var s = new Keeper().Next(d, 0); Assert.True(s.Seek == null && s.Rate is >= 0.97 and <= 1.03 && (1 - s.Rate) * d > 0, $"{d}"); }
    }
    [Fact] public void SmallDriftNeedsNoSeek() { foreach (var d in new double[] { -240, 240 }) { var (log, seeks) = Play(d); Assert.True(seeks == 0 && Math.Abs(log[^1].D) < 60); } }
    [Fact] public void BigDriftIsOneSeek() { var (log, seeks) = Play(4000); Assert.True(seeks == 1 && Math.Abs(log[^1].D) < 60); }
    [Fact] public void SlowSeekIsLearned() { var (log, seeks) = Play(-9000, lag: 700); Assert.True(seeks == 2 && log.Where(p => p.T > 2500).All(p => Math.Abs(p.D) < 300)); }
    [Fact] public void FastPlayerStaysClose() { var (log, seeks) = Play(0, speed: 1.01, ms: 120_000); Assert.True(seeks == 0 && log.All(p => Math.Abs(p.D) < Keeper.FarMs)); }
    [Fact] public void WaitsAfterForeignSeek() {
        var k = new Keeper();
        k.Moved(1000);
        Assert.Equal(new Keeper.Step(1), k.Next(900, 1200));
    }

    [Fact] public void ReconnectGrowsToCeiling() {
        Assert.Equal([500.0, 4000, 8000], new[] { 0, 3, 20 }.Select(n => Reconnect.DelayMs(n, 0.5)));
        Assert.True(Reconnect.DelayMs(20, 1) <= 10_000);
    }
    [Fact] public void PeopleWeWaitFor() {
        Assert.Equal(["b"], Of(RoomState.Paused, people: [("a", false), ("b", false), ("c", true)]).Waits("a"));
        Assert.Empty(Of(people: [("b", false)]).Waits(null));
        Assert.Equal(["b"], Of(people: [("a", true), ("b", true)]).Joined(Of(people: [("a", true)])));
    }

    [Fact] public void JumpsPastUs() {
        var w = new JumpWatch();
        Assert.Equal([false, false, true, false, true], [w.Jumped(1000, 0, true), w.Jumped(1250, 250, true), w.Jumped(11_500, 500, true), w.Jumped(11_750, 750, true), w.Jumped(1750, 1000, false)]);
        // Подгрузка и сон — не перемотка
        Assert.Equal([false, false], [w.Jumped(1750, 1250, true), w.Jumped(90_000, 60_000, true)]);
        // Вдвое быстрее — ещё не перемотка
        w.Reset();
        Assert.False(w.Jumped(0, 0, playing: true, rate: 2) || w.Jumped(1980, 990, playing: true, rate: 2));
        w.Reset();
        Assert.False(w.Jumped(5, 60_250, true));
    }

    [Fact] public void MessagesWeSend() {
        static void Says(string want, RoomSay m) => Assert.True(JsonNode.DeepEquals(JsonNode.Parse(want), JsonNode.Parse(m.Text)), m.Text);
        Says("""{"type":"seek","positionMs":1500}""", new RoomSay.Seek(1500.4));
        Says("""{"type":"ready","ready":false}""", new RoomSay.Ready(false));
        Says("""{"type":"ping","t":1700000000123}""", new RoomSay.Ping(1_700_000_000_123));
        Says("""{"type":"episode","episodeId":"e"}""", new RoomSay.Episode("e"));
        Says("""{"type":"rate","rate":1.5}""", new RoomSay.Rate(1.5));
        Says("""{"type":"audio","audioTrackId":"x"}""", new RoomSay.Audio("x"));
        Says("""{"type":"chat","text":"да"}""", new RoomSay.Chat("да"));
        Says("""{"type":"react","emoji":"🔥"}""", new RoomSay.React("🔥"));
        Says("""{"type":"sticker","sticker":"boom","x":0.5,"y":0.25,"size":0.2}""", new RoomSay.Sticker("boom", new(0.5, 0.25, 0.2)));
        Says("""{"type":"gif","gif":{"url":"https://gifs.example.org/a.gif","name":"а","width":2.5,"height":1.5},"x":0.5,"y":0.25,"size":0.2}""", new RoomSay.Gif(new("a", "а", "https://gifs.example.org/a.gif", Width: 2.5, Height: 1.5), new(0.5, 0.25, 0.2)));
    }
    [Fact] public void MessagesWeHear() {
        Assert.Equal(new RoomHear.Pong(5, new(zero + 250)), Read<RoomHear>("""{"type":"pong","t":5,"now":"2026-01-01T00:00:00.250Z"}"""));
        Assert.Equal(new RoomHear.Pong(5, new(7)), Read<RoomHear>("""{"type":"pong","t":5,"now":7}"""));
        Assert.Equal(new RoomHear.Unknown(), Read<RoomHear>("""{"type":"чат"}"""));
        Assert.Equal(new RoomHear.Hush("а"), Read<RoomHear>("""{"type":"hush","text":"а"}"""));
        Assert.Equal("Привет", Assert.IsType<RoomHear.Chat>(Read<RoomHear>("""{"type":"chat","messages":[{"id":"1","by":"a","name":"Лея","avatarUrl":null,"text":"Привет","at":"2026-01-01T00:00:00.123Z"}]}""")).Messages[0].Text);
        Assert.True(Read<RoomHear>("""{"type":"sticker","id":"0a","by":"a","name":"Лея","sticker":{"id":"boom","name":"","width":1,"height":1,"mine":false},"x":0.5,"y":0.4,"size":0.2}""") is RoomHear.Sticker { Thrown: { Sticker.Id: "boom", Y: 0.4 } });
        var r = Assert.IsType<RoomHear.Room>(Read<RoomHear>("""
            {"type":"room","room":{"id":"r","title":{"id":"t","kind":"series","title":"Т"},"episode":null,"host":{"id":"a","name":"Мира"},
            "people":[{"id":"a","name":"Мира","avatarUrl":null,"ready":true}],"state":"playing","positionMs":92000,"at":"2026-01-01T00:00:00.500Z",
            "audio":{"id":"x","lang":"ru","studio":"Тихая студия","dubType":"multi","by":"Мира"},"rate":1.5,"rateBy":"a"}}
            """)).Value;
        Assert.True(r.Position(zero + 1500) == 93_500 && r.People[0].Ready && r.Episode == null);
        static AudioTrack Track(string id, string lang, string? studio, DubType type) => new(id, lang, type, "aac", 2, Lang: lang, Studio: studio);
        AudioTrack[] other = [Track("1", "ja", null, DubType.Original), Track("2", "ru", "Другая", DubType.Multi), Track("3", "ru", "Тихая студия", DubType.Multi)];
        Assert.Equal(["3", null, "2"], new[] { other, other[..1], other[1..2] }.Select(l => r.Audio!.Same(l)?.Id));
    }

    [Fact] public void Invites() {
        const string id = "019b0000-0000-7000-8000-000000000001";
        var mine = new Uri("http://cinema.local:8500/");
        var link = Invite.Link(Of(id: id), mine).AbsoluteUri;
        Assert.Equal($"http://cinema.local:8500/watch/t?room={id}", link);
        var here = new Invite.Found.Room(id);
        Assert.Equal(here, Invite.Parse($" {link}\n", mine));
        Assert.Equal(here, Invite.Parse($"http://cinema.local:8500/watch/t?e=1&room={id}", mine));
        Assert.Equal(here, Invite.Parse($"dalycinema://watch/t?room={id}", mine));
        Assert.Equal(here, Invite.Parse($"http://cinema.example/watch/t?room={id}", new("https://cinema.example")));
        Assert.Equal(new Invite.Found.OtherServer(), Invite.Parse($"https://other.example/watch/t?room={id}", mine));
        Assert.Equal(new Invite.Found.OtherServer(), Invite.Parse($"http://cinema.local/watch/t?room={id}", mine));
        foreach (var s in new[] { "http://cinema.local:8500/watch/t", "тихий маяк", "/watch/t", "http://cinema.local:8500/watch/t?room=../../me", $"http://cinema.local:8500/title/t?room={id}" }) Assert.Null(Invite.Parse(s, mine));
    }
}
