using System.Runtime.CompilerServices;
using System.Text.Json;

namespace DalyCinema.Core;

/// <summary>Что у человека поменялось, пока приложение открыто</summary>
public abstract record Change {
    public sealed record Settings(UserSettings All) : Change;
    /// <summary>Озвучка или другой выбор у тайтла</summary>
    public sealed record Title(string Id) : Change;
    /// <summary>Вход отозвали или закрыли доступ</summary>
    public sealed record Access : Change;
    /// <summary>Связь вернулась: пока её не было, могло поменяться что угодно</summary>
    public sealed record Back : Change;

    /// <summary>null — сервер новее приложения и говорит о незнакомом</summary>
    public static Change? Read(string text) {
        try {
            using var d = JsonDocument.Parse(text);
            string? Word(string name) => d.RootElement.TryGetProperty(name, out var v) ? v.GetString() : null;
            return Word("type") switch {
                "settings" => new Settings(Wire.Read<UserSettings>(d.RootElement.GetProperty("settings").GetRawText())),
                "title" when Word("titleId") is { } id => new Title(id),
                "access" => new Access(),
                _ => null,
            };
        } catch (Exception e) when (e is JsonException or InvalidOperationException or KeyNotFoundException) { return null; }
    }
}

/// <summary>Живая связь `/api/me/changes`: сама возвращается после обрыва. `News` слушают из одного места, `Wake` зовут откуда угодно</summary>
public sealed class ChangeLink(Api api) {
    private const double longest = 600_000;
    /// <summary>Пауза перед новой попыткой: 2 с, 4, 8… до 10 минут; разброс — чтобы после сбоя не вернулись все разом</summary>
    public static double DelayMs(int n, double? random = null) => Math.Min(longest, 2000 * Math.Pow(2, Math.Min(n, 20)) * (0.75 + (random ?? Random.Shared.NextDouble()) / 2));

    private readonly SemaphoreSlim awake = new(0, 1);
    private volatile bool waiting;
    /// <summary>Сеть вернулась или в приложение вернулись: не ждём конца паузы</summary>
    public void Wake() { if (waiting) try { waiting = false; awake.Release(); } catch (SemaphoreFullException) { } }

    public async IAsyncEnumerable<Change> News([EnumeratorCancellation] CancellationToken ct = default) {
        for (var (tries, first) = (0, true); ; first = false) {
            var (status, since) = (0, Environment.TickCount64);
            Socket? s = null;
            try { s = await api.OpenSocket("/api/me/changes", ct).ConfigureAwait(false); } catch (ApiError.Server e) { status = e.Status; } catch (ApiError) { }
            if (s != null) {
                await using var over = s.ConfigureAwait(false);
                if (!first) yield return new Change.Back();
                await using var messages = s.Messages(ct).GetAsyncEnumerator(ct);
                while (true) {
                    try { if (!await messages.MoveNextAsync().ConfigureAwait(false)) break; } catch (ApiError) { break; }
                    if (Change.Read(messages.Current) is { } c) yield return c;
                }
                // Связь держалась — прежние неудачи забыты
                if (Environment.TickCount64 - since > 30_000) tries = 0;
            }
            if (status == 401) yield return new Change.Access();
            // Старый сервер о такой связи не знает, и поторопить его нечем
            if (status == 404) { await Task.Delay((int)longest, ct).ConfigureAwait(false); continue; }
            waiting = true;
            if (await awake.WaitAsync((int)DelayMs(tries++), ct).ConfigureAwait(false)) tries = 0;
            waiting = false;
        }
    }
}
