using Microsoft.UI.Dispatching;
using Windows.Media.Core;
using Windows.Media.Playback;
using Windows.Storage.Streams;

namespace DalyCinema;

/// <summary>Звук длиннее нужного: ждём, пока человек выберет место</summary>
sealed partial class SoundCut : IDisposable {
    /// <summary>Столько секунд оставляет сервер</summary>
    public const double Long = 6;
    public Sticker Sticker { get; }
    public byte[] Data { get; }
    public double Whole { get; private set; }
    public State<double> From { get; } = new();
    public State<bool> Playing { get; } = new();
    private readonly MediaPlayer player = new() { AudioCategory = MediaPlayerAudioCategory.SoundEffects };
    private readonly DispatcherQueueTimer timer = DispatcherQueue.GetForCurrentThread().CreateTimer();
    private readonly InMemoryRandomAccessStream stream;
    /// <summary>Таймер ждёт, пока ползунок остановится, а не пока кончится звук</summary>
    private bool waiting;

    private SoundCut(Sticker s, byte[] data, InMemoryRandomAccessStream from) {
        (Sticker, Data, stream) = (s, data, from);
        // Карточка Windows остаётся у кино
        player.CommandManager.IsEnabled = false;
        timer.IsRepeating = false;
        timer.Tick += (_, _) => { if (waiting) Hear(); else Hush(); };
    }
    /// <summary>null — выбирать не из чего: звук короткий или не разобрался</summary>
    public static async Task<SoundCut?> Open(Sticker s, byte[] data) {
        var c = new SoundCut(s, data, await StickerStore.Streamed(data));
        var ready = new TaskCompletionSource<double>(TaskCreationOptions.RunContinuationsAsynchronously);
        c.player.MediaOpened += (p, _) => ready.TrySetResult(p.PlaybackSession.NaturalDuration.TotalSeconds);
        c.player.MediaFailed += (_, _) => ready.TrySetResult(0);
        c.player.Source = MediaSource.CreateFromStream(c.stream, StickerStore.Kind(data));
        if (await Task.WhenAny(ready.Task, Task.Delay(5000)) == ready.Task && (c.Whole = await ready.Task) > Long + 0.2) return c;
        c.Dispose();
        return null;
    }
    public void Move(double to) { Hush(); From.Value = to; Wait(0.35, true); }
    public void Hear() {
        player.PlaybackSession.Position = TimeSpan.FromSeconds(From.Value);
        player.Play();
        Playing.Value = true;
        Wait(Long, false);
    }
    public void Hush() { timer.Stop(); player.Pause(); Playing.Value = false; }
    private void Wait(double seconds, bool moving) { waiting = moving; timer.Stop(); timer.Interval = TimeSpan.FromSeconds(seconds); timer.Start(); }
    public void Dispose() { timer.Stop(); player.Dispose(); stream.Dispose(); }
}
