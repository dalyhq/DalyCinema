using System.Collections.Concurrent;
using System.IO.Pipelines;
using System.Text;

namespace DalyCinema.Core.Tests;

/// <summary>Одна нить, как у окна: продолжения приходят по очереди туда же</summary>
internal sealed class Window : SynchronizationContext {
    private readonly BlockingCollection<Action> queue = [];
    public override void Post(SendOrPostCallback d, object? state) { if (!queue.IsAddingCompleted) queue.Add(() => d(state)); }
    public static void Run(Func<Task> work) {
        var (was, window) = (Current, new Window());
        SetSynchronizationContext(window);
        try {
            var t = work();
            t.ContinueWith(_ => window.queue.CompleteAdding(), TaskScheduler.Default);
            foreach (var next in window.queue.GetConsumingEnumerable()) next();
            t.GetAwaiter().GetResult();
        } finally { SetSynchronizationContext(was); }
    }
}

/// <summary>Помощник понарошку: видно, что ему сказали, и можно говорить за него</summary>
internal sealed class Helper : IAgentProcess {
    private readonly Pipe input = new(), output = new();
    private readonly TaskCompletionSource exited = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly bool stubborn;
    public ConcurrentQueue<string> Told { get; } = new();
    public bool Killed { get; private set; }
    public Stream Input { get; }
    public Stream Output { get; }
    /// <summary>Каждый раз новое ожидание, как у Process.WaitForExitAsync</summary>
    public Task Exited => Task.WhenAll(exited.Task, Task.CompletedTask);
    public Helper(bool stubborn = false) {
        this.stubborn = stubborn;
        (Input, Output) = (input.Writer.AsStream(), output.Reader.AsStream());
        _ = Task.Run(async () => { using var r = new StreamReader(input.Reader.AsStream()); while (await r.ReadLineAsync() is { } s) { Told.Enqueue(s); if (s.Contains("\"stop\"") && !this.stubborn) Die(); } });
    }
    public void Say(string line) => output.Writer.WriteAsync(Encoding.UTF8.GetBytes(line + "\n")).AsTask().Wait();
    public void State(string state, string? why = null) => Say(why == null ? $$"""{"type":"state","state":"{{state}}"}""" : $$"""{"type":"state","state":"{{state}}","reason":"{{why}}"}""");
    public void Die() { output.Writer.Complete(); exited.TrySetResult(); }
    public void Kill() { Killed = true; Die(); }
    public void Dispose() { }
}

internal sealed class Store : IAgentStore {
    public readonly Dictionary<string, AgentToken> Tokens = [];
    private readonly HashSet<string> flags = [];
    public AgentToken? Token(AgentKind kind, string server) => Tokens.GetValueOrDefault($"{kind} {server}");
    public void Keep(AgentKind kind, string server, AgentToken? token) { if (token == null) Tokens.Remove($"{kind} {server}"); else Tokens[$"{kind} {server}"] = token; }
    public bool Flag(string key) => flags.Contains(key);
    public void Flag(string key, bool on) { if (on) flags.Add(key); else flags.Remove(key); }
}

public class AgentTests {
    private static readonly AgentConfig config = new("https://cinema.example/", "тайна", true, false, "ПК");
    private static readonly TimeSpan[] fast = [TimeSpan.FromMilliseconds(20)];
    private static AgentHost Host(List<Helper> born, bool stubborn = false) => new(() => { var h = new Helper(stubborn); born.Add(h); return h; }, fast, patience: TimeSpan.FromMilliseconds(100));

    /// <summary>Слово в слово то, что читает и пишет crates/agent</summary>
    [Fact] public void Lines() {
        Assert.Equal("""{"server":"https://cinema.example/","token":"тайна","homeNetwork":true,"thisComputer":false,"name":"ПК"}""" + "\n", Encoding.UTF8.GetString(config.Line()));
        Assert.Equal(new AgentEvent.State(AgentEvent.Link.Online), AgentEvent.Of("""{"type":"state","state":"online"}"""));
        Assert.Equal(new AgentEvent.State(AgentEvent.Link.Refused, AgentReason.OldAgent), AgentEvent.Of("""{"type":"state","state":"refused","reason":"old_agent","новое":1}"""));
        Assert.Equal(new AgentEvent.State(AgentEvent.Link.Offline, AgentReason.Unknown), AgentEvent.Of("""{"type":"state","state":"offline","reason":"звёзды"}"""));
        Assert.Equal(new AgentEvent.Request("Архив", "films.example", false), AgentEvent.Of("""{"type":"request","source":"Архив","host":"films.example","ok":false}"""));
        Assert.All(new[] { "", "паника", "[]", "{}", """{"type":"state","state":"сон"}""", """{"type":"request","source":"А"}""", """{"type":7}""" }, s => Assert.Null(AgentEvent.Of(s)));
        Assert.True(AgentConfig.Secure(new("https://a.example")) && AgentConfig.Secure(new("http://localhost:8500")) && AgentConfig.Secure(new("http://[::1]:8500")) && !AgentConfig.Secure(new("http://cinema.local:8500")));
    }
    [Fact] public void StreamIsCutIntoLines() {
        var c = new LineCutter();
        var bytes = Encoding.UTF8.GetBytes("раз\n\nдва\nтр");
        Assert.Equal(["раз", "два"], bytes.SelectMany(b => c.Add([b])));
        Assert.Equal(["три"], c.Add("и\n"u8));
        // Бесконечная строка в памяти не копится
        Assert.Empty(c.Add(new byte[LineCutter.Limit + 5]));
        Assert.Equal(["жив"], c.Add("хвост\nжив\n"u8));
    }
    [Fact] public void StatusAfterNews() {
        static AgentEvent.State News(AgentEvent.Link l, AgentReason? why = null) => new(l, why);
        var refused = new AgentStatus.Connecting().After(News(AgentEvent.Link.Refused, AgentReason.Replaced));
        Assert.Equal(new AgentStatus.Refused(AgentReason.Replaced), refused);
        // Пробует снова после отказа: отказ виден, пока не ответят иначе
        Assert.Equal(refused, refused.After(News(AgentEvent.Link.Connecting)));
        Assert.Equal(new AgentStatus.Online(), refused.After(News(AgentEvent.Link.Online)));
        Assert.Equal(new AgentStatus.Off(), new AgentStatus.Off().After(News(AgentEvent.Link.Online)));
        Assert.True(!refused.IsTrouble && !refused.IsFinal && new AgentStatus.Refused(AgentReason.BadToken) is { IsTrouble: true, IsFinal: true } && new AgentStatus.Refused(AgentReason.OldServer) is { IsTrouble: true, IsFinal: false });
        Assert.Equal("Сейчас работает «Полка». Этот компьютер подключится сам, когда место освободится.", AgentText.Why(refused, "Полка"));
        foreach (var k in Enum.GetValues<AgentReason>()) Assert.NotEmpty(AgentText.Why(new AgentStatus.Refused(k), own: true)!);
    }

    [Fact] public void FallenIsRaised() => Window.Run(async () => {
        var (born, heard) = (new List<Helper>(), new List<AgentEvent>());
        var host = Host(born);
        host.Heard += heard.Add;
        host.Start(config);
        await Until(() => born.Count == 1 && !born[0].Told.IsEmpty);
        Assert.Equal(Encoding.UTF8.GetString(config.Line()).TrimEnd(), born[0].Told.Single());
        born[0].State("online");
        born[0].Die();
        await Until(() => born.Count == 2 && !born[1].Told.IsEmpty);
        Assert.Contains(new AgentEvent.State(AgentEvent.Link.Online), heard);
        // Новые настройки: прежний прощается раньше, чем появится следующий
        host.Start(config with { HomeNetwork = false });
        await Until(() => born.Count == 3 && !born[2].Told.IsEmpty);
        Assert.True(born[1].Told.Last().Contains("stop") && !born[1].Killed && born[2].Told.Single().Contains("\"homeNetwork\":false"));
        await host.Stop();
        Assert.True(born[2].Exited.IsCompleted);
        await Task.Delay(80);
        Assert.Equal(3, born.Count);
    });
    [Fact] public void StubbornIsKilled() => Window.Run(async () => {
        var born = new List<Helper>();
        var host = Host(born, stubborn: true);
        host.Start(config);
        await Until(() => born.Count == 1 && !born[0].Told.IsEmpty);
        await host.Stop();
        Assert.True(born[0].Killed);
    });
    [Fact] public void BrokenLaunchIsNotTheEnd() => Window.Run(async () => {
        var n = 0;
        var host = new AgentHost(() => { n++; throw new InvalidOperationException(); }, fast);
        host.Start(config);
        await Until(() => n >= 3);
        await host.Stop();
    });

    private static Me Me(params Role[] roles) => new("u", "Мира", new(), Roles: roles);
    /// <summary>Сервер, который помнит, чей токен общий</summary>
    private sealed class Cinema : IDisposable {
        public string? Shared, Own;
        public readonly Server Server;
        public Cinema() => Server = new(x => (x.Request.HttpMethod, x.Path()) switch {
            ("GET", "/api/admin/agent") => x.Json(Shared == null ? """{"token":null,"online":false}""" : $$"""{"token":{"id":"{{Shared}}","createdAt":"2026-12-01T00:00:00Z"},"online":true,"host":"Полка"}"""),
            ("POST", "/api/admin/agent/token") => x.Json($$"""{"id":"{{Shared = "new"}}","token":"тайна"}"""),
            ("DELETE", "/api/admin/agent/token") => Gone(x, () => Shared = null),
            ("GET", "/api/admin/indexers") => x.Json("""[{"id":"1","name":"Архив","viaAgent":true},{"id":"2","name":"Витрина","viaAgent":false},{"id":"3","name":"Маяк","kind":"plugin","viaAgent":true}]"""),
            ("GET", "/api/admin/plugins") => x.Json("""[{"id":"p","name":"Маяк","viaAgent":true}]"""),
            ("GET", "/api/me/agents") => x.Json(Own == null ? """{"max":3,"allowed":true,"computers":[]}""" : $$"""{"max":3,"allowed":true,"computers":[{"id":"{{Own}}","name":"ПК","createdAt":"2026-12-01T00:00:00Z"}]}"""),
            ("POST", "/api/me/agents") => x.Json($$"""{"id":"{{Own = "own"}}","token":"своя тайна"}"""),
            ("DELETE", "/api/me/agents/own") => Gone(x, () => Own = null),
            _ => x.Json("{}", 404),
        });
        private static Task Gone(System.Net.HttpListenerContext x, Action what) { what(); return x.Json("", 204); }
        public void Dispose() => Server.Dispose();
    }

    [Fact] public void SharedAgentLivesWithTheLogin() => Window.Run(async () => {
        using var s = new Cinema { Shared = "чужой" };
        var (born, store) = (new List<Helper>(), new Store());
        var a = new AgentModel(AgentKind.Shared, store, Host(born), "ПК");
        a.Attach(new(s.Server.Base, "t"));
        Assert.True(a is { Enabled: false, Available: true, Secure: true });
        // Уже настроен на другом компьютере: сначала вопрос
        Assert.Null(await a.TurnOn());
        Assert.True(a.Asking?.Host == "Полка" && !a.Enabled && s.Shared == "чужой");
        await a.TurnOn(replacing: true);
        Assert.True(a.Asking == null && a.Status is AgentStatus.Connecting && store.Tokens.Values.Single().Id == "new");
        await Until(() => born.Count == 1 && !born[0].Told.IsEmpty);
        born[0].State("online");
        await Until(() => a.Status is AgentStatus.Online && a.Sources != null);
        Assert.Equal(["Архив", "Маяк"], a.Sources!.Select(x => x.Name));
        born[0].Say("""{"type":"request","source":"Маяк","host":"films.example","ok":true}""");
        await Until(() => a.Sources!.Any(x => x.Last == new AgentModel.Seen("films.example", true)));
        // Галочка — новые настройки, а не новый токен
        a.AllowHomeNetwork(true);
        await Until(() => born.Count == 2 && !born[1].Told.IsEmpty);
        Assert.Contains("\"homeNetwork\":true", born[1].Told.First());
        a.Pause(true);
        Assert.IsType<AgentStatus.Paused>(a.Status);
        a.Pause(false);
        await Until(() => born.Count == 3 && !born[2].Told.IsEmpty);
        // Токен отозвали: пробовать снова нечего
        born[2].State("refused", "bad_token");
        await Until(() => a.Status is AgentStatus.Refused);
        await Until(() => born[2].Exited.IsCompleted);
        await Task.Delay(80);
        Assert.Equal(3, born.Count);
        a.Check(Me(Role.Admin));
        Assert.True(a.Enabled);
        a.Check(Me(Role.Viewer));
        Assert.True(!a.Enabled && store.Tokens.Count == 0 && !a.HomeNetwork && s.Shared == "new");
    });
    [Fact] public void TurningOffForgetsOnlyOurs() => Window.Run(async () => {
        using var s = new Cinema();
        var a = new AgentModel(AgentKind.Shared, new Store(), Host([]), "ПК");
        a.Attach(new(s.Server.Base, "t"));
        await a.TurnOn();
        s.Shared = "сменил нас";
        await a.TurnOff();
        Assert.True(!a.Enabled && s.Shared == "сменил нас");
        await a.TurnOn(replacing: true);
        await a.TurnOff();
        Assert.Null(s.Shared);
    });
    [Fact] public void OwnAgent() => Window.Run(async () => {
        using var s = new Cinema();
        var (born, store) = (new List<Helper>(), new Store());
        var a = new AgentModel(AgentKind.Own, store, Host(born), "ПК");
        a.Attach(new(s.Server.Base, "t"));
        await a.TurnOn();
        Assert.True(a.Enabled && s.Own == "own");
        // Доступ забирали и вернули: компьютер там уже записан, второй не нужен
        await a.TurnOn();
        Assert.Equal(1, s.Server.Asked.Count(x => x == "POST /api/me/agents"));
        a.Check(Me(Role.Viewer));
        Assert.True(a.Enabled);
        // Приложение открыли снова
        await a.Quit();
        var again = new AgentModel(AgentKind.Own, store, Host(born), "ПК");
        again.Attach(new(s.Server.Base, "t"));
        Assert.True(again.Enabled);
        // Другой сервер, где входа нет: прежний токен ему не достаётся
        again.Attach(new(new("https://other.example/")));
        Assert.True(!again.Enabled && store.Tokens.Count == 1);
        await again.Quit();
        again.Attach(new(s.Server.Base, "t"));
        await again.TurnOff();
        Assert.True(s.Own == null && store.Tokens.Count == 0);
    });
    [Fact] public void OpenNetworkAndOldServer() => Window.Run(async () => {
        var a = new AgentModel(AgentKind.Own, new Store(), Host([]), "ПК");
        a.Attach(new(new("http://cinema.local:8500/"), "t"));
        Assert.True(!a.Secure && await a.TurnOn() == AgentText.Insecure && !a.Enabled);
        using var s = new Server(x => x.Json("{}", 404));
        a.Attach(new(s.Base, "t"));
        Assert.True(await a.TurnOn() == AgentText.OldServer && !a.Enabled && !a.Busy);
        Assert.False(new AgentModel(AgentKind.Own, new Store(), null, "ПК").Available);
    });
}
