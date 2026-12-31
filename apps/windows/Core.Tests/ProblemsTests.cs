namespace DalyCinema.Core.Tests;

public class ProblemsTests {
    [Fact] public void StepsKeepNoSearchWordsAndNoRepeats() {
        Steps.Screen("home");
        for (var i = 0; i < 3; i++) Steps.Api("GET", "/api/search?q=вымысел", 500);
        Steps.Screen("problem");
        Assert.Equal(["home", "GET /api/search 500", "problem"], Steps.All.TakeLast(3).Select(s => s.What));
        Assert.Equal("home", Steps.Place);
        Parallel.For(0, 200, i => Steps.Screen($"s{i}"));
        Assert.Equal(30, Steps.All.Count);
    }
    [Fact] public void ScreensAreNamedAsOnTheSite() => Assert.Equal(["plugin-catalog", "title"], new[] { "PluginCatalog", "Title" }.Select(Steps.Word));

    [Fact] public async Task RefusalsBecomeSteps() {
        using var s = new Server(x => x.Path() switch { "/api/good" => x.Json("{}"), "/api/slow" => Task.Delay(3000), _ => x.Json("{}", 404) });
        var api = new Api(s.Base);
        Steps.Screen("start");
        await api.Call("GET", "/api/good");
        await Assert.ThrowsAnyAsync<ApiError>(() => api.Raw("GET", "/api/none?q=a", [("w", 1)]));
        using (var stop = new CancellationTokenSource(100)) await Assert.ThrowsAnyAsync<OperationCanceledException>(() => api.Call("GET", "/api/slow", ct: stop.Token));
        var gone = s.Base;
        s.Dispose();
        await Assert.ThrowsAnyAsync<ApiError>(() => new Api(gone).Call("PUT", "/api/away"));
        Assert.Equal(["start", "GET /api/none 404", "PUT /api/away 0"], Steps.All.TakeLast(3).Select(x => x.What));
    }

    [Fact] public void LetterSaysOnlyWhatIsKnown() {
        Assert.Equal("""{"text":"а","app":"1.2.0 (7)","system":"Windows 10.0","trail":[{"ago":2,"kind":"screen","what":"title"}]}""", new Letter("а", "1.2.0 (7)", "Windows 10.0", null, [new(2, "screen", "title")]).Body().ToJsonString(Wire.Json));
        Assert.Equal("AAA=", (string?)new Letter("а", "1", "w", "title", [], "AAA=").Body()["shot"]);
    }

    private static void Break() => throw new InvalidOperationException("причина");
    private static async Task BreakLater() { await Task.Yield(); Break(); }
    [Fact] public async Task TheCauseIsThePlace() {
        var inner = await Assert.ThrowsAsync<InvalidOperationException>(BreakLater);
        var c = Crash.Of(new AggregateException(new TaskCanceledException(), new Exception("обёртка", inner)), "1.0.0", "Windows", false)!;
        Assert.Equal(("System.InvalidOperationException", "причина"), (c.Kind, c.Message));
        Assert.Equal((typeof(ProblemsTests).FullName, "Break"), (c.Frames[0].Module, c.Frames[0].Function));
        Assert.Contains(c.Frames, f => f.Function == "BreakLater" && f.Module == typeof(ProblemsTests).FullName);
        // Ни диска, ни имени того, кто собирал
        Assert.Equal("ProblemsTests.cs", c.Frames[0].File);
        Assert.True(c.Frames[0].Line > 0);
        var body = c.Body();
        Assert.False((bool)body["crash"]!);
        Assert.Equal("Break", (string?)body["frames"]![0]!["function"]);
    }
    [Fact] public void TroublesOfOthersAreNotOurs() {
        foreach (var e in new Exception[] { new ApiError.BadResponse(), new TaskCanceledException(), new HttpRequestException("x"), new IOException("x", new System.Net.Sockets.SocketException()), new AggregateException(new ApiError.Unauthorized()) }) Assert.Null(Crash.Of(e, "1", "w", false));
        Assert.NotNull(Crash.Of(new IOException("x"), "1", "w", true));
    }
    [Fact] public void NamesAreAsInTheCode() {
        Assert.Equal(("A.Api", "Raw"), Crash.Plain("A.Api+<Raw>d__45", "MoveNext"));
        Assert.Equal(("A.Screen", "Send"), Crash.Plain("A.Screen+<>c__DisplayClass0_0", "<Make>g__Send|1"));
        Assert.Equal(("A.Screen", "Send"), Crash.Plain("A.Screen+<>c__DisplayClass0_0+<<Make>g__Send|1>d", "MoveNext"));
        Assert.Equal(("A.Screen", "Make"), Crash.Plain("A.Screen+<>c", "<Make>b__0_2"));
        Assert.Equal(("A.List`1+Row", ".ctor"), Crash.Plain("A.List`1+Row", ".ctor"));
    }
}
