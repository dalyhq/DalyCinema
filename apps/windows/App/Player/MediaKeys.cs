using System.Runtime.InteropServices;
using Windows.Media;
using Windows.Media.Playback;
using Windows.Storage.Streams;

namespace DalyCinema;

/// <summary>Карточка Windows над громкостью и мультимедийные клавиши. Событиями управляет система: приходят они не в потоке окна</summary>
sealed class MediaKeys : IDisposable {
    private readonly PlayerModel player;
    private readonly SystemMediaTransportControls keys;
    private string? shown;
    private long told;
    private bool gone;

    public MediaKeys(PlayerModel player, MediaPlayer media) {
        this.player = player;
        keys = media.SystemMediaTransportControls;
        keys.IsPlayEnabled = keys.IsPauseEnabled = keys.IsStopEnabled = keys.IsFastForwardEnabled = keys.IsRewindEnabled = true;
        keys.ButtonPressed += Pressed;
        keys.PlaybackPositionChangeRequested += Asked;
        keys.IsEnabled = true;
    }
    private void Do(Action work) => App.Later(() => { if (!gone) work(); });
    private void Pressed(SystemMediaTransportControls s, SystemMediaTransportControlsButtonPressedEventArgs e) {
        var b = e.Button;
        Do(() => {
            switch (b) {
                case SystemMediaTransportControlsButton.Play: player.Play(); break;
                case SystemMediaTransportControlsButton.Pause: player.Pause(); break;
                case SystemMediaTransportControlsButton.Stop: player.App.Go(player.App.ClosePlayer); break;
                case SystemMediaTransportControlsButton.FastForward: player.Jump(10); break;
                case SystemMediaTransportControlsButton.Rewind: player.Jump(-10); break;
                case SystemMediaTransportControlsButton.Next: player.PlayNext(); break;
            }
        });
    }
    private void Asked(SystemMediaTransportControls s, PlaybackPositionChangeRequestedEventArgs e) { var ms = e.RequestedPlaybackPosition.TotalMilliseconds; Do(() => player.Seek(ms)); }

    /// <summary>`moved` — место поменялось скачком: полоса на карточке не ждёт своей очереди</summary>
    public void Update(bool moved = true) {
        if (gone || player.Session is not { } s || !moved && Environment.TickCount64 - told < 5000) return;
        told = Environment.TickCount64;
        keys.PlaybackStatus = player.Phase is not PlayerModel.Stage.Ready ? MediaPlaybackStatus.Changing : player.IsPlaying ? MediaPlaybackStatus.Playing : MediaPlaybackStatus.Paused;
        keys.PlaybackRate = player.Rate;
        keys.IsNextEnabled = s.Next?.Available == true;
        keys.UpdateTimelineProperties(new() { StartTime = default, MinSeekTime = default, EndTime = Ms(s.DurationMs), MaxSeekTime = Ms(s.DurationMs), Position = Ms(Math.Clamp(player.PositionMs, 0, s.DurationMs)) });
        if (shown == s.Id) return;
        shown = s.Id;
        var card = keys.DisplayUpdater;
        card.ClearAll();
        card.Type = MediaPlaybackType.Video;
        card.VideoProperties.Title = s.Title.Title;
        card.VideoProperties.Subtitle = player.Subtitle ?? "";
        card.Update();
        _ = Picture(s);
    }
    private static TimeSpan Ms(double ms) => TimeSpan.FromMilliseconds(ms);
    /// <summary>Карточка живёт и поверх чужих окон, поэтому картинка — всего тайтла, а не кадр серии</summary>
    private async Task Picture(PlaybackSession s) {
        if ((s.Title.Backdrop ?? s.Title.Poster) is not { } path) return;
        if ((path.StartsWith("file:", StringComparison.Ordinal) ? path : player.Api.Image(path, 480)) is not { } url) return;
        try {
            if (await Ui.Pictures.Data(url) is not { } data || gone || shown != s.Id) return;
            var stream = new InMemoryRandomAccessStream();
            using (var w = new DataWriter(stream.GetOutputStreamAt(0))) { w.WriteBytes(data); await w.StoreAsync(); }
            if (gone || shown != s.Id) return;
            keys.DisplayUpdater.Thumbnail = RandomAccessStreamReference.CreateFromStream(stream);
            keys.DisplayUpdater.Update();
        } catch (COMException e) { App.Log(e); }
    }

    public void Dispose() {
        if (gone) return;
        gone = true;
        keys.ButtonPressed -= Pressed;
        keys.PlaybackPositionChangeRequested -= Asked;
        keys.DisplayUpdater.ClearAll();
        keys.IsEnabled = false;
    }
}

/// <summary>Экран не гаснет, пока идёт кино. Просим Windows напрямую: DisplayRequest рассчитан на приложения из магазина</summary>
static class Awake {
    [DllImport("kernel32.dll")] private static extern uint SetThreadExecutionState(uint state);
    private const uint keep = 0x80000000, system = 1, display = 2;
    private static bool on;
    public static bool On { set { if (on == value) return; on = value; SetThreadExecutionState(value ? keep | system | display : keep); } }
}
