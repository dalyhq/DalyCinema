namespace DalyCinema.Core.Tests;

/// <summary>Закачка с докачкой против настоящего HTTP-сервера, который умеет оборвать связь</summary>
public sealed class FetchTests : IDisposable {
    private readonly DirectoryInfo folder = Directory.CreateTempSubdirectory("dalycinema");
    private readonly Server server;
    private readonly Api api;
    private byte[] film = [.. Enumerable.Range(0, 1_000_000).Select(it => (byte)(it * 31 + it / 977))];
    private string tag = "\"one\"";
    /// <summary>После стольких байт сервер бросает трубку</summary>
    private int cut = int.MaxValue, slow;
    private readonly List<string?> asked = [];
    private readonly string to;

    public FetchTests() {
        to = Path.Combine(folder.FullName, "video.part");
        server = new(async x => {
            if (x.Path() == "/busy") { await x.Json("""{"error":{"code":"unavailable","message":"копия ещё готовится"}}""", 503); return; }
            var range = x.Request.Headers["Range"];
            lock (asked) asked.Add(range);
            var from = x.Request.Headers["If-Range"] == tag && range != null ? int.Parse(range[6..^1]) : 0;
            var r = x.Response;
            r.Headers["ETag"] = tag;
            if (from >= film.Length) { r.StatusCode = 416; r.Headers["Content-Range"] = $"bytes */{film.Length}"; r.Close(); return; }
            if (from > 0) { r.StatusCode = 206; r.Headers["Content-Range"] = $"bytes {from}-{film.Length - 1}/{film.Length}"; }
            r.ContentLength64 = film.Length - from;
            for (var at = from; at < film.Length && at < cut;) {
                var n = Math.Min(50_000, Math.Min(film.Length - at, cut - at));
                await r.OutputStream.WriteAsync(film.AsMemory(at, n));
                at += n;
                if (slow > 0) await Task.Delay(slow);
            }
            if (cut < film.Length) { await Task.Delay(100); r.Abort(); } else r.Close();
        });
        api = new(server.Base, "t");
    }
    public void Dispose() { server.Dispose(); folder.Delete(true); }
    private Task Fetch(string path = "/file", Action<long, long>? moved = null, CancellationToken ct = default) => api.Fetch(path, to, moved ?? ((_, _) => { }), ct);

    [Fact] public async Task ContinuesWhereItBroke() {
        cut = 400_000;
        await Assert.ThrowsAsync<ApiError.Offline>(() => Fetch());
        Assert.Equal(400_000, new FileInfo(to).Length);
        cut = int.MaxValue;
        var (last, least) = ((0L, 0L), long.MaxValue);
        await Fetch(moved: (n, all) => (last, least) = ((n, all), Math.Min(least, n)));
        Assert.Equal([null, "bytes=400000-"], asked);
        Assert.Equal(film, File.ReadAllBytes(to));
        Assert.Equal((1_000_000, 1_000_000), last);
        Assert.True(least > 400_000);
        // Оборвалось уже после последнего байта: качать нечего
        last = default;
        await Fetch(moved: (n, all) => last = (n, all));
        Assert.Equal((1_000_000, 1_000_000), last);
        Assert.Equal(film, File.ReadAllBytes(to));
        FileFetch.ForgetMark(to);
        Assert.Equal(["video.part"], folder.GetFiles().Select(f => f.Name));
    }
    /// <summary>Пока связи не было, файл на сервере заменили: чужие половины не склеиваем</summary>
    [Fact] public async Task StartsOverWhenReplaced() {
        cut = 400_000;
        await Assert.ThrowsAsync<ApiError.Offline>(() => Fetch());
        (cut, tag, film) = (int.MaxValue, "\"two\"", [.. Enumerable.Repeat((byte)7, 300_000)]);
        await Fetch();
        Assert.Equal(film, File.ReadAllBytes(to));
    }
    [Fact] public async Task PauseKeepsWhatCame() {
        slow = 40;
        using var stop = new CancellationTokenSource();
        var work = Fetch(ct: stop.Token);
        await Until(() => File.Exists(to) && new FileInfo(to).Length >= 100_000);
        stop.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => work);
        var n = new FileInfo(to).Length;
        Assert.InRange(n, 100_000, film.Length - 1);
        slow = 0;
        await Fetch();
        Assert.Equal($"bytes={n}-", asked[^1]);
        Assert.Equal(film, File.ReadAllBytes(to));
    }
    [Fact] public async Task RefusalLeavesNoFile() {
        var e = await Assert.ThrowsAsync<ApiError.Server>(() => Fetch("/busy"));
        Assert.Equal((503, "копия ещё готовится"), (e.Status, e.Message));
        Assert.False(File.Exists(to));
        server.Dispose();
        await Assert.ThrowsAsync<ApiError.Offline>(() => Fetch());
    }
    [Fact] public async Task DiskIsNotTheServer() {
        File.WriteAllText(Path.Combine(folder.FullName, "file"), "");
        var e = await Assert.ThrowsAsync<DiskError>(() => api.Fetch("/file", Path.Combine(folder.FullName, "нет", "video.part"), (_, _) => { }));
        Assert.False(e.Full);
    }
}
