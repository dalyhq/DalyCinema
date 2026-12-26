using Windows.Media.Core;
using Windows.Media.Playback;
using Windows.Media.Streaming.Adaptive;
using Windows.Web.Http;
using Windows.Web.Http.Filters;
using Windows.Web.Http.Headers;
using AudioTrack = DalyCinema.Core.AudioTrack;
using HttpClient = Windows.Web.Http.HttpClient;

namespace DalyCinema;

/// <summary>Почему видео остановилось: связь, сеанс на сервере кончился, этого Windows не умеет</summary>
enum Fault { Network, Gone, Decoder }

/// <summary>Проигрыватель Windows. Его события приходят из чужих потоков — отсюда они выходят уже в потоке окна и только о том видео, которое играет сейчас</summary>
sealed class Engine : IDisposable {
    public MediaPlayer Player { get; } = new() { AutoPlay = false, AudioCategory = MediaPlayerAudioCategory.Movie };
    private MediaPlaybackItem? item;
    private MediaSource? source;
    private AdaptiveMediaSource? stream;
    private HttpClient? http;
    /// <summary>Растёт с каждым видео: события прежнего не в счёт</summary>
    private volatile int run;
    private volatile bool gone;
    /// <summary>До скольких загружена лента HLS: сама система об этом говорит не всегда</summary>
    private double loadedTo;

    /// <summary>Последний кусок не загрузился. Дальше система может молчать сколько угодно: решает модель</summary>
    public bool Dry { get; private set; }

    public event Action? Opened, Changed, Ended, Landed, Resized;
    public event Action<Fault, string>? Failed;

    public Engine() {
        // Мультимедийные клавиши — у нас: плеер Windows знает только своё видео, а не серии и комнату
        Player.CommandManager.IsEnabled = false;
        Player.MediaOpened += (_, _) => On(() => Opened?.Invoke());
        Player.MediaEnded += (_, _) => On(() => Ended?.Invoke());
        Player.MediaFailed += (_, e) => { var (kind, what) = (e.Error, $"{e.Error} 0x{e.ExtendedErrorCode?.HResult ?? 0:X8}"); On(() => Failed?.Invoke(kind is MediaPlayerError.DecodingError or MediaPlayerError.SourceNotSupported ? Fault.Decoder : Fault.Network, what)); };
        Player.PlaybackSession.PlaybackStateChanged += (_, _) => On(() => Changed?.Invoke());
        Player.PlaybackSession.SeekCompleted += (_, _) => On(() => Landed?.Invoke());
        // HLS меняет размер кадра и посреди просмотра
        Player.PlaybackSession.NaturalVideoSizeChanged += (_, _) => On(() => Resized?.Invoke());
    }
    private void On(Action work) {
        var own = run;
        App.Later(() => { if (!gone && own == run) work(); });
    }

    /// <summary>
    /// HLS качает наш клиент: токен — в заголовке, в адресах его нет. Файл целиком система берёт сама: у неё свой запас вперёд и докачка с места,
    /// а адрес и так открывается только по номеру сеанса, входа для него не нужно.
    /// </summary>
    /// <returns>false — не открылось: об этом уже сказано в `Failed`, либо попросили другое</returns>
    public async Task<bool> Open(PlaybackSession s, Uri url, Api api) {
        Drop();
        var own = run;
        if (s.Mode == StreamMode.Hls) {
            http = Client(url, api);
            var made = await AdaptiveMediaSource.CreateFromUriAsync(url, http);
            if (gone || own != run) { made.MediaSource?.Dispose(); return false; }
            if (made.MediaSource is not { } a) {
                var code = made.HttpResponseMessage?.StatusCode;
                Failed?.Invoke(made.Status == AdaptiveMediaSourceCreationStatus.ManifestDownloadFailure ? Lost(code) ? Fault.Gone : Fault.Network : Fault.Decoder, $"{made.Status} {(int?)code} 0x{made.ExtendedError?.HResult ?? 0:X8}");
                return false;
            }
            stream = a;
            a.DownloadCompleted += Got;
            a.DownloadFailed += Missed;
            source = MediaSource.CreateFromAdaptiveMediaSource(a);
        } else source = MediaSource.CreateFromUri(url);
        item = new MediaPlaybackItem(source);
        Player.Source = item;
        return true;
    }
    private static bool Lost(HttpStatusCode? code) => code is HttpStatusCode.NotFound or HttpStatusCode.Gone or HttpStatusCode.Unauthorized or HttpStatusCode.Forbidden;
    private static HttpClient Client(Uri url, Api api) {
        var filter = new HttpBaseProtocolFilter { AllowUI = false, CookieUsageBehavior = HttpCookieUsageBehavior.NoCookies };
        // Сегменты живут, пока идёт сеанс: на диске им делать нечего
        filter.CacheControl.ReadBehavior = HttpCacheReadBehavior.NoCache;
        filter.CacheControl.WriteBehavior = HttpCacheWriteBehavior.NoCache;
        var c = new HttpClient(filter);
        // Чужому адресу вход не показываем
        if (api.Token is { } token && url.Host.Equals(api.Base.Host, StringComparison.OrdinalIgnoreCase) && url.Port == api.Base.Port) c.DefaultRequestHeaders.Authorization = new HttpCredentialsHeaderValue("Bearer", token);
        return c;
    }
    private void Got(AdaptiveMediaSource s, AdaptiveMediaSourceDownloadCompletedEventArgs e) {
        if (e.ResourceType != AdaptiveMediaSourceResourceType.MediaSegment || e.Position is not { } at || e.ResourceDuration is not { } length) return;
        var to = (at + length).TotalMilliseconds;
        On(() => (loadedTo, Dry) = (Math.Max(loadedTo, to), false));
    }
    private void Missed(AdaptiveMediaSource s, AdaptiveMediaSourceDownloadFailedEventArgs e) {
        // Обрывы система повторяет сама, а вот пропавший сеанс не вернётся
        if (Lost(e.HttpResponseMessage?.StatusCode)) { var (code, kind) = ((int)e.HttpResponseMessage!.StatusCode, e.ResourceType); On(() => Failed?.Invoke(Fault.Gone, $"{kind} {code}")); } else On(() => Dry = true);
    }

    public MediaPlaybackState State => gone ? MediaPlaybackState.None : Player.PlaybackSession.PlaybackState;
    public double Ms => gone ? 0 : Player.PlaybackSession.Position.TotalMilliseconds;
    public (double width, double height) Size => gone ? (0, 0) : (Player.PlaybackSession.NaturalVideoWidth, Player.PlaybackSession.NaturalVideoHeight);
    public double NetBps => stream?.InboundBitsPerSecond ?? 0;
    /// <summary>До какого места уже загружено</summary>
    public double Loaded {
        get {
            if (gone) return 0;
            var ms = Ms;
            try { foreach (var r in Player.PlaybackSession.GetBufferedRanges()) if (r.Start.TotalMilliseconds <= ms + 100 && r.End.TotalMilliseconds > ms) return r.End.TotalMilliseconds; } catch (Exception e) when (e is System.Runtime.InteropServices.COMException or InvalidOperationException) { }
            return Math.Max(ms, loadedTo);
        }
    }
    public double Volume { set { if (!gone) Player.Volume = Math.Clamp(value, 0, 1); } }
    public double Rate { get => gone ? 1 : Player.PlaybackSession.PlaybackRate; set { if (!gone) Player.PlaybackSession.PlaybackRate = value; } }
    public void Run() { if (!gone) Player.Play(); }
    public void Halt() { if (!gone) Player.Pause(); }
    public void Seek(int ms) { if (gone) return; loadedTo = 0; Player.PlaybackSession.Position = TimeSpan.FromMilliseconds(ms); }

    /// <summary>Переключает озвучку внутри открытого потока; false — здесь её нет</summary>
    public bool Voice(string id, IReadOnlyList<AudioTrack> tracks) {
        if (gone || item is not { } i) return tracks.Count <= 1;
        // Имя дорожки в потоке — её номер на сервере; где именно система его покажет, зависит от версии Windows
        string Named(Windows.Media.Core.AudioTrack t) => new[] { t.Name, t.Label, t.Id }.FirstOrDefault(n => tracks.Any(x => x.Id == n)) ?? t.Name ?? "";
        if (Playback.AudioIndex(id, tracks, [.. i.AudioTracks.Select(Named)]) is not { } n) return tracks.Count <= 1;
        if (i.AudioTracks.SelectedIndex != n) i.AudioTracks.SelectedIndex = n;
        return true;
    }

    /// <summary>Видео больше нет: звук молчит, связь закрыта</summary>
    public void Drop() {
        run++;
        (loadedTo, Dry) = (0, false);
        Player.Pause();
        Player.Source = null;
        if (stream is { } s) { s.DownloadCompleted -= Got; s.DownloadFailed -= Missed; }
        source?.Dispose();
        stream?.Dispose();
        http?.Dispose();
        (item, source, stream, http) = (null, null, null, null);
    }
    public void Dispose() {
        if (gone) return;
        try { Drop(); } finally { gone = true; Player.Dispose(); }
    }
}
