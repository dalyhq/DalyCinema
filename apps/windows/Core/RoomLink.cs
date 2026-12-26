using System.Runtime.CompilerServices;
using System.Text.Json;

namespace DalyCinema.Core;

/// <summary>Новость канала: связь появилась или пропала, сказала комната, комнату закрыли — после этого новостей не будет</summary>
public abstract record RoomNews {
    public sealed record Link(bool On) : RoomNews;
    public sealed record Heard(RoomHear Message) : RoomNews;
    public sealed record Closed : RoomNews;
}

/// <summary>
/// Канал комнаты: сам подключается, сверяет часы, замечает тишину и возвращается после обрыва. Место, готовность и чат — дело плеера.
/// `await foreach (var news in link.News(ct))` — из одного места; `Say` и `Online` — откуда угодно
/// </summary>
public sealed class RoomLink(Api api, string id) {
    private static readonly TimeSpan tick = TimeSpan.FromMilliseconds(250);
    /// <summary>Столько тишины — и связь считаем оборванной: сама система замечает это не скоро</summary>
    private const long deadMs = 13_000, pingMs = 5000;

    public ServerClock Clock { get; } = new();
    public bool Linked { get; private set; }
    /// <summary>Место комнаты на этот миг</summary>
    public double Position(Room room, double durationMs = double.PositiveInfinity) => room.Position(Clock.Now(ServerClock.Local), durationMs);

    private readonly SemaphoreSlim awake = new(0, 1);
    private volatile Socket? socket;
    private volatile CancellationTokenSource? talk;
    private volatile int tries;

    /// <summary>false — связи нет, и сказанное пропало</summary>
    public bool Say(RoomSay m) => socket?.Send(m.Text) == true;
    /// <summary>Сеть вернулась: не ждём конца паузы</summary>
    public void Online() {
        if (Linked || tries == 0) return;
        tries = 0;
        try { awake.Release(); } catch (SemaphoreFullException) { }
        try { talk?.Cancel(); } catch (ObjectDisposedException) { }
    }

    public async IAsyncEnumerable<RoomNews> News([EnumeratorCancellation] CancellationToken ct = default) {
        while (true) {
            await foreach (var m in Talk(ct).ConfigureAwait(false)) {
                if (m is RoomHear.Room && !Linked) { tries = 0; Linked = true; yield return new RoomNews.Link(true); }
                yield return new RoomNews.Heard(m);
            }
            if (Linked) { Linked = false; yield return new RoomNews.Link(false); }
            while (true) {
                await awake.WaitAsync((int)Reconnect.DelayMs(tries++), ct).ConfigureAwait(false);
                // Комнату могли закрыть: спрашиваем, прежде чем стучаться снова
                Room? room = null;
                var closed = false;
                try { room = await api.Get<Room>($"/api/rooms/{id}", ct: ct).ConfigureAwait(false); } catch (ApiError e) { closed = e.IsNotFound; }
                if (closed) { yield return new RoomNews.Closed(); yield break; }
                if (room == null) continue;
                yield return new RoomNews.Heard(new RoomHear.Room(room));
                break;
            }
        }
    }

    /// <summary>Одна связь, от подключения до обрыва</summary>
    private async IAsyncEnumerable<RoomHear> Talk([EnumeratorCancellation] CancellationToken ct) {
        using var over = CancellationTokenSource.CreateLinkedTokenSource(ct);
        talk = over;
        var s = await Quietly(() => api.OpenSocket($"/api/rooms/{id}/live", over.Token)).ConfigureAwait(false);
        if (s == null) yield break;
        socket = s;
        var heard = Environment.TickCount64;
        var opened = false;
        var beating = Beat();
        try {
            await using var messages = s.Messages(over.Token).GetAsyncEnumerator(over.Token);
            while (await Quietly(async () => await messages.MoveNextAsync().ConfigureAwait(false)).ConfigureAwait(false)) {
                Volatile.Write(ref heard, Environment.TickCount64);
                Volatile.Write(ref opened, true);
                RoomHear m;
                try { m = Wire.Read<RoomHear>(messages.Current); } catch (JsonException) { continue; }
                if (m is RoomHear.Pong p) Clock.Pong(p.T, p.Now.Ms, ServerClock.Local);
                yield return m;
            }
        } finally {
            socket = null;
            await over.CancelAsync().ConfigureAwait(false);
            await beating.ConfigureAwait(false);
            await s.DisposeAsync().ConfigureAwait(false);
            talk = null;
        }

        // Обрыв — не беда: вернёмся. Наружу выходит только своя отмена
        async Task<T?> Quietly<T>(Func<Task<T>> work) {
            try { return await work().ConfigureAwait(false); } catch (Exception e) when (e is ApiError || e is OperationCanceledException && !ct.IsCancellationRequested) { return default; }
        }
        async Task Beat() {
            // Часы сверяем сразу несколькими короткими вопросами
            var (greetings, next) = (5, 0L);
            while (!over.IsCancellationRequested) {
                var now = Environment.TickCount64;
                if (now - Volatile.Read(ref heard) > deadMs) { await over.CancelAsync().ConfigureAwait(false); return; }
                if (Volatile.Read(ref opened) && now >= next) { s.Send(new RoomSay.Ping(ServerClock.Local).Text); next = now + (--greetings > 0 ? 150 : pingMs); }
                await Task.Delay(greetings > 0 && Volatile.Read(ref opened) ? TimeSpan.FromMilliseconds(150) : tick, over.Token).ConfigureAwait(ConfigureAwaitOptions.SuppressThrowing);
            }
        }
    }
}
