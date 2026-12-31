using System.Net.WebSockets;

namespace DalyCinema.Core.Tests;

public class SettingsTests {
    private static UserSettings Up(Upscale mode, bool clean = false) => new() { Upscale = new(mode, clean) };
    private static System.Text.Json.Nodes.JsonObject Ask(string part, string key, object? value) => Wire.Body((part, Wire.Body((key, value))));

    [Fact] public void Новое_в_договоре_и_старый_сервер() {
        var s = Read<UserSettings>("""{"player":{"skipBackMs":10000,"rememberSpeed":true,"speed":1.25},"upscale":{"mode":"max","clean":true},"together":{"stickers":false}}""");
        Assert.True(s is { Player: { RememberSpeed: true, Speed: 1.25 }, Upscale: { Mode: Upscale.Max, Clean: true }, Together: { Stickers: false, StickerSound: true, ChatOver: true } });
        Assert.True(Read<UserSettings>("{}") is { Player: null, Upscale: null, Together: null });
        Assert.Equal(Upscale.Off, Read<UserSettings>("""{"upscale":{"mode":"ультра"}}""").Upscale!.Mode);
    }
    /// <summary>Старый сервер о приватной сессии молчит: выключенной она бы только казалась</summary>
    [Fact] public void Приватная_сессия() {
        Assert.Null(Read<UserSettings>("{}").PrivateSession);
        var off = Read<UserSettings>("""{"privateSession":false}""");
        var on = off.With(Wire.Body(("privateSession", true)));
        Assert.True(off.PrivateSession == false && on.PrivateSession == true);
        var w = new Wishes(off);
        w.Hear(on);
        Assert.True(w.Now.PrivateSession);
    }
    [Fact] public void Меняется_только_названное() {
        var s = new UserSettings { AudioLangs = ["ru", "ja"], Skip = new(Ending: SkipMode.Never), Upscale = new(Upscale.Fine, true) };
        var next = s.With(Ask("skip", "opening", SkipMode.Auto)).With(Ask("upscale", "mode", Upscale.Max)).With(Ask("together", "chatOver", false)).With(Wire.Body(("audioLangs", new[] { "en" })));
        Assert.Equal(s with { AudioLangs = ["en"], Skip = new(Opening: SkipMode.Auto, Ending: SkipMode.Never), Upscale = new(Upscale.Max, true), Together = new(ChatOver: false) }, next);
        Assert.Equal("""{"upscale":{"mode":"max","clean":true}}""", SettingsChange.Join(SettingsChange.Join(null, Ask("upscale", "mode", Upscale.Max)), Ask("upscale", "clean", true)).ToJsonString());
    }
    [Fact] public void Выбор_виден_сразу_а_отказ_возвращает_прежнее() {
        var w = new Wishes(Up(Upscale.Fine));
        var (max, clean) = (Ask("upscale", "mode", Upscale.Max), Ask("upscale", "clean", true));
        w.Ask(max); w.Ask(clean);
        Assert.Equal(Up(Upscale.Max, true), w.Now);
        // Второе ещё в пути, и ответ на первое о нём не знает
        Assert.False(w.Done(max, Up(Upscale.Max)));
        Assert.Equal(Up(Upscale.Max, true), w.Now);
        Assert.False(w.Done(clean, null));
        Assert.Equal(Up(Upscale.Max), w.Now);
    }
    [Fact] public void Пока_просьба_в_пути_чужое_ждёт() {
        var w = new Wishes(Up(Upscale.Off));
        w.Hear(Up(Upscale.Auto)); Assert.Equal(Up(Upscale.Auto), w.Now);
        var max = Ask("upscale", "mode", Upscale.Max);
        w.Ask(max); w.Hear(Up(Upscale.Light));
        Assert.Equal(Up(Upscale.Max), w.Now);
        Assert.True(w.Done(max, Up(Upscale.Max)), "другое устройство тоже что-то меняло: пора перечитать");
        // Своё же эхо — не новость
        w.Ask(max); w.Hear(Up(Upscale.Max)); Assert.False(w.Done(max, Up(Upscale.Max)));
        var turn = w.Turn; w.Hear(Up(Upscale.Max)); Assert.NotEqual(turn, w.Turn);
    }
    [Fact] public void Без_сети_выбор_ждёт_и_уходит_по_порядку() {
        var w = new Wishes(Up(Upscale.Fine));
        var (max, clean, off) = (Ask("upscale", "mode", Upscale.Max), Ask("upscale", "clean", true), Ask("upscale", "mode", Upscale.Off));
        Assert.Null(w.Next); Assert.Null(w.Unsent);
        w.Ask(max); w.Ask(clean); w.Ask(off);
        // Связь вернулась, и сервер прислал то, что выбрали на другом устройстве: своё остаётся сверху
        w.Hear(Up(Upscale.Light));
        Assert.Equal(Up(Upscale.Off, true), w.Now);
        Assert.Equal("""{"upscale":{"mode":"off","clean":true}}""", w.Unsent!.ToJsonString());
        Assert.Same(max, w.Next); w.Done(max, Up(Upscale.Max));
        Assert.Same(clean, w.Next); w.Done(clean, Up(Upscale.Max, true));
        Assert.Same(off, w.Next); w.Done(off, Up(Upscale.Off, true));
        Assert.Null(w.Next); Assert.Equal(Up(Upscale.Off, true), w.Now);
    }
    [Fact] public void Перезапуск_сервера_не_отказ() {
        Assert.True(new ApiError.Offline("").IsAway);
        Assert.Equal([false, false, false, true, true, true], new[] { 400, 409, 500, 502, 503, 504 }.Select(n => new ApiError.Server(n, "", "").IsAway));
    }
    [Fact] public void Пропуск_в_открытой_серии() {
        // Опенинг у этого тайтла выбран отдельно, остальное идёт за общим
        var own = new SkipSettings(Opening: SkipMode.Auto);
        Assert.Equal(new SkipSettings(Opening: SkipMode.Auto, Ending: SkipMode.Never), own.Follow(new(), new(Opening: SkipMode.Never, Ending: SkipMode.Never)));
        Assert.Equal(new SkipSettings(Opening: SkipMode.Never), own.Follow(new(Opening: SkipMode.Auto), new(Opening: SkipMode.Never)));
    }

    [Fact] public void Что_говорит_сервер() {
        Assert.Equal(new Change.Title("t"), Change.Read("""{"type":"title","titleId":"t"}"""));
        Assert.Equal(new Change.Access(), Change.Read("""{"type":"access","code":"session_closed","message":"вход закрыт"}"""));
        Assert.Equal(new Change.Settings(Up(Upscale.Fine)), Change.Read("""{"type":"settings","settings":{"upscale":{"mode":"fine","clean":false},"новое":1}}"""));
        foreach (var x in new[] { """{"type":"из будущего"}""", """{"type":"title"}""", """{"type":"settings"}""", """{"type":7}""", "[]", "не JSON", "" }) Assert.Null(Change.Read(x));
    }
    [Fact] public void Пауза_растёт_до_десяти_минут() {
        Assert.Equal((2000, 4000, 600_000, 600_000), (ChangeLink.DelayMs(0, 0.5), ChangeLink.DelayMs(1, 0.5), ChangeLink.DelayMs(10, 0.5), ChangeLink.DelayMs(5000, 0)));
        Assert.InRange(ChangeLink.DelayMs(0), 1500, 2500);
    }
    [Fact] public async Task Связь_возвращается_и_просит_перечитать() {
        var visits = 0;
        string? login = null;
        using var s = new Server(async x => {
            login = x.Request.Headers["Authorization"];
            var n = Interlocked.Increment(ref visits);
            if (n == 3) { await x.Json("{}", 401); return; }
            var ws = (await x.AcceptWebSocketAsync(null)).WebSocket;
            await ws.Say("""{"type":"из будущего"}""");
            await ws.Say($$"""{"type":"title","titleId":"{{n}}"}""");
            await ws.CloseOutputAsync(WebSocketCloseStatus.NormalClosure, null, CancellationToken.None);
        });
        var link = new ChangeLink(new(s.Base, "4"));
        var news = new List<Change>();
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        // Не ждём паузу целиком: будто вернулись в окно
        using var hurry = new Timer(_ => link.Wake(), null, 0, 50);
        await foreach (var c in link.News(limit.Token)) { news.Add(c); if (c is Change.Access) break; }
        Assert.Equal([new Change.Title("1"), new Change.Back(), new Change.Title("2"), new Change.Access()], news);
        Assert.Equal("Bearer 4", login);
    }
    [Fact] public async Task Старый_сервер_не_беспокоим() {
        using var s = new Server(x => x.Json("{}", 404));
        var link = new ChangeLink(new(s.Base));
        using var stop = new CancellationTokenSource(1500);
        using var hurry = new Timer(_ => link.Wake(), null, 0, 50);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(async () => { await foreach (var _ in link.News(stop.Token)) { } });
        Assert.Single(s.Asked);
    }
}
