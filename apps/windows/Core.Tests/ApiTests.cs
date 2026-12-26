using System.Text;

namespace DalyCinema.Core.Tests;

public class ApiTests {
    private const string secret = "вход-не-для-журнала";
    private static readonly Api example = new(new("https://cinema.example/"), "secret-token");

    [Fact] public void Addresses() {
        static IEnumerable<string> All(string s) => Api.Candidates(s).Select(u => u.AbsoluteUri);
        Assert.Equal(["http://cinema.local:8500/", "https://cinema.local:8500/"], All(" cinema.local:8500/ "));
        Assert.Equal(["https://cinema.example.com/", "http://cinema.example.com/"], All("cinema.example.com"));
        Assert.Equal(["http://192.168.0.5:8500/", "https://192.168.0.5:8500/"], All("192.168.0.5:8500"));
        Assert.Equal(["https://cinema.example/"], All("https://cinema.example/title/1?a=b"));
        Assert.All(new[] { "", "   ", "ftp://a.example", "https://" }, s => Assert.Empty(All(s)));
    }
    [Fact] public void Pictures() {
        Assert.Equal("https://cinema.example/api/images/a.jpg?w=500&q=2", example.Image("/api/images/a.jpg", 500));
        Assert.Equal("https://image.tmdb.org/t/p/w780/a.jpg", example.Image("https://image.tmdb.org/t/p/w500/a.jpg", 501));
        Assert.Equal("https://image.tmdb.org/t/p/original/a.jpg", example.Image("https://image.tmdb.org/t/p/w500/a.jpg", 3000));
        Assert.Equal("https://other.example/a.png", example.Image("https://other.example/a.png", 100));
        Assert.True(example.Image(null, 100) == null && example.Resolve("file:///etc/passwd") == null && example.Resolve("javascript:alert(1)") == null);
        Assert.Equal("https://cinema.example/api/plugins/1/icon?png=192", example.Icon("/api/plugins/1/icon"));
    }
    /// <summary>Вход — только своему серверу и только заголовком</summary>
    [Fact] public void TokenStaysHome() {
        using var own = example.Request("GET", "/api/me", [("a", "б &"), ("нет", null), ("on", true), ("n", 1.5)]);
        Assert.Equal("Bearer secret-token", own.Headers.Authorization?.ToString());
        Assert.Equal("https://cinema.example/api/me?a=%D0%B1%20%26&on=true&n=1.5", own.RequestUri!.AbsoluteUri);
        Assert.Equal("ru", own.Headers.AcceptLanguage.ToString());
        foreach (var path in new[] { "https://other.example/x", "//other.example/x", "https://cinema.example:444/x" }) { using var r = example.Request("GET", path); Assert.Null(r.Headers.Authorization); }
        Assert.DoesNotContain("secret", $"{example} {new AgentConfig("s", "secret", false, false, "n")} {new AgentToken("1", "secret")}");
    }
    [Fact] public async Task Refusals() {
        using var s = new Server(x => x.Path() switch {
            "/api/me" or "/api/auth/login" => x.Json("""{"error":{"code":"unauthorized","message":"Неверный пароль"}}""", 401),
            "/api/html" => x.Json("<html>", 502),
            "/api/slow" => x.Json("""{"error":{"code":"torrent_slow","message":"Медленно"}}""", 503),
            "/api/plugin" => x.Json("""{"error":{"code":"plugin_login","message":"Войдите"}}""", 409),
            "/api/lists/import" => x.Json("null"),
            "/api/drop" => x.Drop(),
            _ => x.Json("""{"error":{"code":"not_found","message":"Нет такого"}}""", 404),
        });
        var api = new Api(s.Base, secret.Length.ToString());
        async Task<ApiError> Failed(string path, string method = "GET") => await Assert.ThrowsAnyAsync<ApiError>(() => api.Call(method, path));
        Assert.IsType<ApiError.Unauthorized>(await Failed("/api/me"));
        Assert.True(await Failed("/api/auth/login", "POST") is ApiError.Server { Status: 401, Message: "Неверный пароль" });
        Assert.True(await Failed("/api/html") is ApiError.Server { Code: "unknown", Message: "Ошибка сервера (502)" });
        Assert.True((await Failed("/api/slow")).IsTorrentSlow && (await Failed("/api/plugin")).IsPluginAccount && (await Failed("/api/none")).IsNotFound);
        Assert.IsType<ApiError.Offline>(await Failed("/api/drop"));
        Assert.Null(await api.Find<ListImport>("/api/lists/import"));
        await Assert.ThrowsAsync<ApiError.BadResponse>(() => api.Get<Me>("/api/lists/import"));
        s.Dispose();
        Assert.Equal("Не удалось подключиться к серверу", (await Failed("/api/me")).Message);
        Assert.Equal("Такого адреса нет", (await Assert.ThrowsAsync<ApiError.Offline>(() => new Api(new("http://нет.invalid/")).Get<Me>("/api/me"))).Message);
    }
    [Fact] public async Task PatienceAndCancel() {
        using var s = new Server(async x => { await Task.Delay(3000); await x.Json("{}"); });
        var api = new Api(s.Base);
        Assert.Equal("Сервер не отвечает", (await Assert.ThrowsAsync<ApiError.Offline>(() => api.Get<Home>("/", timeout: TimeSpan.FromMilliseconds(100)))).Message);
        // Передумали сами — это не ошибка
        using var stop = new CancellationTokenSource(100);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => api.Get<Home>("/", ct: stop.Token));
    }
    [Fact] public async Task FirstAsksTwice() {
        var n = 0;
        using var s = new Server(x => Interlocked.Increment(ref n) == 1 ? x.Drop() : x.Json("""{"serverName":"К","version":"1","password":true}"""));
        Assert.Equal("К", (await new Api(s.Base).First<AuthMethods>("/api/auth/methods")).ServerName);
    }
    [Fact] public async Task BodiesAndPacking() {
        string? got = null;
        using var s = new Server(async x => {
            got = $"{x.Request.ContentType} {await new StreamReader(x.Request.InputStream).ReadToEndAsync()}";
            x.Response.Headers["Content-Encoding"] = "br";
            using (var br = new System.IO.Compression.BrotliStream(x.Response.OutputStream, System.IO.Compression.CompressionLevel.Fastest)) br.Write("""{"id":"s","number":1,"episodeCount":2}"""u8);
            x.Response.Close();
        });
        Assert.Equal(2, (await new Api(s.Base).Send<Season>("POST", "/", Wire.Body(("name", "Мира"), ("gone", null), ("n", 2)))).EpisodeCount);
        Assert.Equal("""application/json; charset=utf-8 {"name":"Мира","gone":null,"n":2}""", got);
        await new Api(s.Base).Upload<Season>("/", [65, 66]);
        Assert.Equal("application/octet-stream AB", got);
    }
    [Fact] public async Task LiveSearch() {
        var left = new TaskCompletionSource();
        using var s = new Server(async x => {
            if (x.Path() == "/old") { await x.Json("<html>", type: "text/html"); return; }
            x.Response.ContentType = "text/event-stream";
            x.Response.SendChunked = true;
            var o = x.Response.OutputStream;
            await o.WriteAsync(Encoding.UTF8.GetBytes(": тишина\n\nevent: look\ndata: {\"done\":1,\"total\":2}\n\nevent: новое\ndata: {}\n\n"));
            await o.FlushAsync();
            try { while (true) { await Task.Delay(50); await o.WriteAsync(Encoding.UTF8.GetBytes("event: look\ndata: {\"done\":2,\"total\":2}\n\n")); await o.FlushAsync(); } } catch (Exception) { left.TrySetResult(); }
        });
        var api = new Api(s.Base);
        var heard = new List<LiveEvent?>();
        await foreach (var (name, data) in api.Events("/live", [("q", "маяк")])) { heard.Add(LiveEvent.Of<TitleRelease>(name, data)); if (heard.Count == 3) break; }
        Assert.Equal([new LiveLook(1, 2), null, new LiveLook(2, 2)], heard);
        // Перестали слушать — сервер это видит
        await left.Task.WaitAsync(TimeSpan.FromSeconds(10));
        await Assert.ThrowsAsync<ApiError.BadResponse>(async () => { await foreach (var _ in api.Events("/old")) { } });
    }
    [Fact] public void QrIsReadable() {
        // Узор версии 1: углы-мишени и размер
        var m = Qr.Matrix("https://a.example/")!;
        Assert.True(m.Length == 25 && m.All(r => r.Length == 25));
        foreach (var (y, x) in new[] { (0, 0), (0, 18), (18, 0) }) Assert.Equal(["#######", "#     #", "# ### #", "# ### #", "# ### #", "#     #", "#######"], Enumerable.Range(0, 7).Select(i => string.Concat(Enumerable.Range(0, 7).Select(j => m[y + i][x + j] ? '#' : ' '))));
        Assert.Null(Qr.Matrix(new('я', 5000)));
    }
}

public class RoomLinkTests {
    private const string room = """{"id":"r","title":{"id":"t","kind":"movie","title":"Тихий маяк"},"host":{"id":"a","name":"Мира"},"people":[],"state":"paused","positionMs":1000,"at":"2026-01-01T00:00:00Z"}""";

    /// <summary>Подключились, сверили часы, связь оборвалась, вернулись, комнату закрыли</summary>
    [Fact] public async Task ComesBackAndCloses() {
        var (visits, closed) = (0, false);
        var said = new System.Collections.Concurrent.ConcurrentQueue<string>();
        string? login = null;
        using var s = new Server(async x => {
            if (x.Path() == "/api/rooms/r") { await (closed ? x.Json("{}", 404) : x.Json(room)); return; }
            if (closed) { await x.Json("{}", 404); return; }
            login = x.Request.Headers["Authorization"];
            var n = Interlocked.Increment(ref visits);
            var ws = (await x.AcceptWebSocketAsync(null)).WebSocket;
            await ws.Say($$"""{"type":"room","room":{{room}}}""");
            await ws.Say("""{"type":"из будущего"}""");
            await ws.Say("не JSON");
            while (await ws.Hear() is { } text) {
                if (text.Contains("ping")) { await ws.Say($$"""{"type":"pong","t":{{System.Text.Json.JsonDocument.Parse(text).RootElement.GetProperty("t").GetRawText()}},"now":"2030-01-01T00:00:00Z"}"""); continue; }
                said.Enqueue(text);
                if (n == 2) closed = true;
                await ws.CloseOutputAsync(System.Net.WebSockets.WebSocketCloseStatus.NormalClosure, null, CancellationToken.None);
                return;
            }
        });
        var link = new RoomLink(new(s.Base, "вход".Length.ToString()), "r");
        Assert.False(link.Say(new RoomSay.Pause(5)));
        var news = new List<string>();
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(20));
        try { await foreach (var n in link.News(limit.Token)) {
            news.Add(n switch { RoomNews.Link l => l.On ? "связь" : "обрыв", RoomNews.Heard h => h.Message.GetType().Name, _ => "закрыта" });
            if (n is RoomNews.Heard { Message: RoomHear.Pong } && link.Linked && said.Count < visits) Assert.True(link.Say(new RoomSay.Chat("я тут")));
        } } catch (OperationCanceledException) { Assert.Fail(string.Join(' ', news)); }
        Assert.Equal(["связь", "Room", "Unknown", "Pong", "обрыв", "Room", "связь", "Room", "Unknown", "Pong", "обрыв", "закрыта"], news.Where((n, i) => i == 0 || n != "Pong" || news[i - 1] != "Pong"));
        Assert.Equal(2, said.Count);
        Assert.True(login == "Bearer 4" && link.Clock.Known && link.Clock.Now(ServerClock.Local) > Date.UtcNow.AddYears(1).ToUnixTimeMilliseconds());
        Assert.DoesNotContain(s.Asked, a => a.Contains('?'));
    }
    [Fact] public async Task LeavingIsQuick() {
        using var s = new Server(async x => { var ws = (await x.AcceptWebSocketAsync(null)).WebSocket; await ws.Say($$"""{"type":"room","room":{{room}}}"""); while (await ws.Hear() != null) { } });
        var link = new RoomLink(new(s.Base), "r");
        await foreach (var n in link.News()) if (n is RoomNews.Heard) break;
        Assert.False(link.Say(new RoomSay.Pause(5)));
        using var stop = new CancellationTokenSource(200);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(async () => { await foreach (var _ in link.News(stop.Token)) { } });
    }
}
