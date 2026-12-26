using System.Diagnostics;

namespace DalyCinema.Core;

/// <summary>
/// Запущенный помощник. Делает его приложение: `dalycinema-agent run --stdio`, stdin и stdout перенаправлены, окна нет, stderr — в никуда.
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

    public event Action<AgentEvent>? Heard;

    public void Start(AgentConfig config) {
        Stop();
        run = new();
        leaving = Keep(config, leaving, run.Token);
    }
    /// <summary>Кончается, когда помощник вышел: приложению при закрытии стоит дождаться</summary>
    public Task Stop() {
        run?.Cancel();
        run = null;
        return leaving;
    }

    private async Task Keep(AgentConfig config, Task before, CancellationToken stop) {
        // Прежний успел бы подключиться вслед за новым и занять его место на сервере
        await before;
        for (var failures = 0; !stop.IsCancellationRequested; failures++) {
            var born = Stopwatch.GetTimestamp();
            await Live(config, stop);
            if (stop.IsCancellationRequested) return;
            if (Stopwatch.GetElapsedTime(born) >= steady) failures = 0;
            Heard?.Invoke(new AgentEvent.State(AgentEvent.Link.Connecting));
            await Task.Delay(pauses[Math.Min(failures, pauses.Count - 1)], stop).ConfigureAwait(ConfigureAwaitOptions.SuppressThrowing | ConfigureAwaitOptions.ContinueOnCapturedContext);
        }
    }

    /// <summary>Одна жизнь помощника: от запуска до выхода</summary>
    private async Task Live(AgentConfig config, CancellationToken stop) {
        IAgentProcess p;
        try { p = launch(); } catch (Exception) { return; }
        using var _ = p;
        // Один раз: `Exited` вправе каждый раз отдавать новое ожидание
        var exited = p.Exited;
        Heard?.Invoke(new AgentEvent.State(AgentEvent.Link.Connecting));
        await Tell(p, config.Line());
        // Сначала дочитано последнее слово, потом разбираемся, почему вышел
        var done = Task.WhenAll(Listen(p, stop), exited);
        await Task.WhenAny(done, Task.Delay(Timeout.Infinite, stop));
        if (!stop.IsCancellationRequested) return;
        await Tell(p, AgentConfig.Stop);
        try { p.Input.Close(); } catch (IOException) { }
        // Не вышел сам — помогаем
        if (await Task.WhenAny(exited, Task.Delay(patience, CancellationToken.None)) == exited) return;
        p.Kill();
        await exited;
    }
    /// <summary>Помощник мог уже упасть: запись в закрытый канал не должна уронить приложение</summary>
    private static async Task Tell(IAgentProcess p, byte[] line) { try { await p.Input.WriteAsync(line); await p.Input.FlushAsync(); } catch (Exception e) when (e is IOException or ObjectDisposedException) { } }
    private async Task Listen(IAgentProcess p, CancellationToken stop) {
        var (lines, part) = (new LineCutter(), new byte[4096]);
        try {
            for (int n; (n = await p.Output.ReadAsync(part)) > 0;) foreach (var line in lines.Add(part.AsSpan(0, n))) if (!stop.IsCancellationRequested && AgentEvent.Of(line) is { } e) Heard?.Invoke(e);
        } catch (Exception e) when (e is IOException or ObjectDisposedException) { }
    }
}
