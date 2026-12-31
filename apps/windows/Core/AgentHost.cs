using System.Diagnostics;

namespace DalyCinema.Core;

/// <summary>
/// Запущенный помощник. Делает его приложение: `dalycinema-agent run --stdio` для агента этого сервера, `hub --stdio` — для агента DalyHub; stdin и stdout перенаправлены, окна нет, stderr — в никуда.
/// Из среды — ничего своего: в ней могли оказаться чужие ключи и прокси. Windows без SystemRoot сети не даст, остальное не нужно.
/// </summary>
public interface IAgentProcess : IDisposable {
    Stream Input { get; }
    Stream Output { get; }
    /// <summary>Кончается, когда процесс вышел</summary>
    Task Exited { get; }
    void Kill();
}

/// <summary>
/// Держит помощника запущенным: упал — поднимает с нарастающей паузой. Токен уходит только в stdin.
/// Умрёт приложение — канал закроется, и помощник выйдет сам. `launch` бросил исключение — это тоже падение.
/// Звать из одной нити, из окна: новости приходят туда же
/// </summary>
public sealed class AgentHost(Func<IAgentProcess> launch, IReadOnlyList<TimeSpan>? pauses = null, TimeSpan? steady = null, TimeSpan? patience = null) {
    private readonly IReadOnlyList<TimeSpan> pauses = pauses ?? [.. new[] { 1, 2, 5, 15, 60 }.Select(s => TimeSpan.FromSeconds(s))];
    /// <summary>Проработал столько — следующее падение снова считается первым</summary>
    private readonly TimeSpan steady = steady ?? TimeSpan.FromSeconds(60);
    /// <summary>Сколько ждём, пока выйдет сам</summary>
    private readonly TimeSpan patience = patience ?? TimeSpan.FromSeconds(3);
    private CancellationTokenSource? run;
    /// <summary>Уже отпущен, но ещё выходит</summary>
    private Task leaving = Task.CompletedTask;

    /// <summary>Работающий помощник и сказанное, пока его ещё не было</summary>
    private IAgentProcess? now;
    private readonly List<byte[]> waiting = [];

    public event Action<AgentEvent>? Heard;
    /// <summary>Строка помощника как есть: у агента DalyHub свои слова</summary>
    public event Action<string>? Line;

    public void Start(AgentConfig config) => Begin(config.Line());
    public void Begin(byte[] first) {
        Stop();
        waiting.Clear();
        run = new();
        leaving = Keep(first, leaving, run.Token);
    }
    public void Say(byte[] line) { if (now is { } p) _ = Tell(p, line); else if (run != null) waiting.Add(line); }
    /// <summary>Кончается, когда помощник вышел: приложению при закрытии стоит дождаться</summary>
    public Task Stop() {
        run?.Cancel();
        run = null;
        return leaving;
    }

    private async Task Keep(byte[] first, Task before, CancellationToken stop) {
        // Прежний успел бы подключиться вслед за новым и занять его место на сервере
        await before;
        for (var failures = 0; !stop.IsCancellationRequested; failures++) {
            var born = Stopwatch.GetTimestamp();
            await Live(first, stop);
            if (stop.IsCancellationRequested) return;
            if (Stopwatch.GetElapsedTime(born) >= steady) failures = 0;
            Heard?.Invoke(new AgentEvent.State(AgentEvent.Link.Connecting));
            await Task.Delay(pauses[Math.Min(failures, pauses.Count - 1)], stop).ConfigureAwait(ConfigureAwaitOptions.SuppressThrowing | ConfigureAwaitOptions.ContinueOnCapturedContext);
        }
    }

    /// <summary>Одна жизнь помощника: от запуска до выхода</summary>
    private async Task Live(byte[] first, CancellationToken stop) {
        IAgentProcess p;
        try { p = launch(); } catch (Exception) { return; }
        using var _ = p;
        // Один раз: `Exited` вправе каждый раз отдавать новое ожидание
        var exited = p.Exited;
        Heard?.Invoke(new AgentEvent.State(AgentEvent.Link.Connecting));
        await Tell(p, first);
        for (; waiting.Count > 0; waiting.RemoveAt(0)) await Tell(p, waiting[0]);
        now = p;
        // Сначала дочитано последнее слово, потом разбираемся, почему вышел
        var done = Task.WhenAll(Listen(p, stop), exited);
        await Task.WhenAny(done, Task.Delay(Timeout.Infinite, stop));
        // Новый помощник мог уже занять место
        if (now == p) now = null;
        if (!stop.IsCancellationRequested) return;
        await Tell(p, AgentConfig.Stop);
        try { p.Input.Close(); } catch (IOException) { }
        // Не вышел сам — помогаем
        if (await Task.WhenAny(exited, Task.Delay(patience, CancellationToken.None)) == exited) return;
        p.Kill();
        await exited;
    }
    /// <summary>Помощник мог уже упасть: запись в закрытый канал не должна уронить приложение</summary>
    private Task Tell(IAgentProcess p, byte[] line) => told = Write(told, p, line);
    /// <summary>Строго по очереди: «отпусти компьютер» не должно обогнать «выходи»</summary>
    private Task told = Task.CompletedTask;
    private static async Task Write(Task before, IAgentProcess p, byte[] line) { await before; try { await p.Input.WriteAsync(line); await p.Input.FlushAsync(); } catch (Exception e) when (e is IOException or ObjectDisposedException) { } }
    private async Task Listen(IAgentProcess p, CancellationToken stop) {
        var (lines, part) = (new LineCutter(), new byte[4096]);
        try {
            for (int n; (n = await p.Output.ReadAsync(part)) > 0;) foreach (var line in lines.Add(part.AsSpan(0, n))) {
                if (stop.IsCancellationRequested) break;
                Line?.Invoke(line);
                if (AgentEvent.Of(line) is { } e) Heard?.Invoke(e);
            }
        } catch (Exception e) when (e is IOException or ObjectDisposedException) { }
    }
}
