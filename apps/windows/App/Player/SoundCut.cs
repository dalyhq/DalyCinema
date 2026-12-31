using Microsoft.UI.Dispatching;
using Windows.Media.Core;
using Windows.Media.Playback;
using Windows.Storage.Streams;

namespace DalyCinema;

/// <summary>Звук для мема или, если нет `To`, своё видео. Нет `Data` — меняем только значок, нет `Cut` — послушать не вышло</summary>
sealed record SoundDraft(Sticker? To, SoundCut? Cut = null, byte[]? Data = null, string Name = "", string Color = "blue");

/// <summary>Какой кусок взять из выбранного файла: шесть секунд звука или десять видео</summary>
sealed partial class SoundCut : IDisposable {
    public double Long { get; private init; } = Sticker.SoundLong;
    public double Whole { get; private set; }
    /// <summary>Короткий берём целиком, выбирать в нём нечего</summary>
    public bool Spare => Whole > Long + 0.2;
    public State<double> From { get; } = new();
    public State<bool> Playing { get; } = new();
    /// <summary>Видео показывает, с какого кадра начнётся</summary>
    public MediaPlayer Player => player;
    private readonly MediaPlayer player = new() { AudioCategory = MediaPlayerAudioCategory.SoundEffects };
    private readonly DispatcherQueueTimer timer = DispatcherQueue.GetForCurrentThread().CreateTimer();
    private readonly InMemoryRandomAccessStream stream;
    /// <summary>Таймер ждёт, пока ползунок остановится, а не пока кончится звук</summary>
    private bool waiting;

    private SoundCut(InMemoryRandomAccessStream from) {
        stream = from;
        // Карточка Windows остаётся у кино
        player.CommandManager.IsEnabled = false;
        timer.IsRepeating = false;
        timer.Tick += (_, _) => { if (waiting) Hear(); else Hush(); };
    }
    /// <summary>null — файл не разобрался. `film` — вид видео</summary>
    public static async Task<SoundCut?> Open(byte[] data, string? film = null) {
        var c = new SoundCut(await StickerStore.Streamed(data)) { Long = film == null ? Sticker.SoundLong : Sticker.ClipLong };
        var ready = new TaskCompletionSource<double>(TaskCreationOptions.RunContinuationsAsynchronously);
        c.player.MediaOpened += (p, _) => ready.TrySetResult(p.PlaybackSession.NaturalDuration.TotalSeconds);
        c.player.MediaFailed += (_, _) => ready.TrySetResult(0);
        c.player.Source = MediaSource.CreateFromStream(c.stream, film ?? StickerStore.Kind(data));
        if (await Task.WhenAny(ready.Task, Task.Delay(5000)) == ready.Task && (c.Whole = await ready.Task) > 0) return c;
        c.Dispose();
        return null;
    }
    public void Move(double to) { Hush(); From.Value = to; player.PlaybackSession.Position = TimeSpan.FromSeconds(to); Wait(0.35, true); }
    public void Hear() {
        player.PlaybackSession.Position = TimeSpan.FromSeconds(From.Value);
        player.Play();
        Playing.Value = true;
        Wait(Math.Min(Long, Whole), false);
    }
    public void Hush() { timer.Stop(); player.Pause(); Playing.Value = false; }
    private void Wait(double seconds, bool moving) { waiting = moving; timer.Stop(); timer.Interval = TimeSpan.FromSeconds(seconds); timer.Start(); }
    public void Dispose() { timer.Stop(); player.Dispose(); stream.Dispose(); }
}
