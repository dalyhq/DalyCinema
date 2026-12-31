using System.Runtime.InteropServices;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;
using Windows.Media.Core;
using Windows.Media.Playback;
using Windows.Storage.Streams;

namespace DalyCinema;

/// <summary>Картинки и звуки стикеров. Мемы лежат за входом, поэтому их берёт клиент сервера, а не общий кеш картинок</summary>
static class StickerStore {
    /// <summary>Чужой службе — ни куки, ни ключа от нашего сервера</summary>
    public static HttpClient Outside { get; } = new(new SocketsHttpHandler { UseCookies = false, AutomaticDecompression = System.Net.DecompressionMethods.All }) { Timeout = TimeSpan.FromSeconds(12) };
    private const long limit = 60_000_000;
    private static readonly Dictionary<string, byte[]> kept = [];
    private static readonly List<string> order = [];
    private static long weight;

    /// <summary>null — получить не вышло. `small` — для лотка: там их десятки</summary>
    public static async Task<byte[]?> Data(Sticker s, Api? api, bool small = false) {
        if ((small ? s.Gif?.Thumb ?? s.ImageUrl : s.ImageUrl) is not { } path) return null;
        if (kept.TryGetValue(path, out var known)) return known;
        var file = s.Drawing is { } name ? Path.Combine(AppContext.BaseDirectory, "Assets", "stickers", name + ".png") : null;
        try { return Keep(path, file != null && File.Exists(file) ? await File.ReadAllBytesAsync(file) : s.Foreign ? await Outside.GetByteArrayAsync(path) : api == null ? null : await api.Data(path)); } catch (Exception e) when (e is ApiError or HttpRequestException or OperationCanceledException or IOException) { return null; }
    }
    private static byte[]? Keep(string path, byte[]? data) {
        if (data == null || !kept.TryAdd(path, data)) return data;
        order.Add(path);
        for (weight += data.Length; weight > limit && order.Count > 1; order.RemoveAt(0)) { weight -= kept[order[0]].Length; kept.Remove(order[0]); }
        return data;
    }

    // Звук мема. У остальных — тишина: на кадре их и так видно

    private static MediaPlayer? heard;
    /// <summary>Послушать самому: следующее прослушивание обрывает прошлое</summary>
    public static async Task Hear(Sticker s, Api api) {
        Unhear();
        if (s.ClipUrl is not { } film) { await Play(s.SoundUrl, 1, api, p => heard = p); return; }
        if (api.Resolve(film) is not { } url) return;
        heard = new() { AudioCategory = MediaPlayerAudioCategory.SoundEffects };
        heard.CommandManager.IsEnabled = false;
        heard.Source = MediaSource.CreateFromUri(url);
        heard.Play();
    }
    public static void Unhear() { var p = heard; heard = null; if (p == null) return; if (playing.Contains(p)) p.Pause(); else p.Dispose(); }

    // Клипы: видео открываем заранее, чтобы на кадр оно попало готовым

    private static readonly Dictionary<string, MediaPlayer> films = [];
    /// <summary>Сколько секунд идёт клип; 0 — не открылся</summary>
    public static async Task<double> Prepare(string id, Uri? url) {
        if (url == null) return 0;
        var p = new MediaPlayer { AudioCategory = MediaPlayerAudioCategory.SoundEffects };
        p.CommandManager.IsEnabled = false;
        var ready = new TaskCompletionSource<double>(TaskCreationOptions.RunContinuationsAsynchronously);
        p.MediaOpened += (x, _) => ready.TrySetResult(x.PlaybackSession.NaturalDuration.TotalSeconds);
        p.MediaFailed += (_, _) => ready.TrySetResult(0);
        if (films.Remove(id, out var old)) old.Dispose();
        films[id] = p;
        p.Source = MediaSource.CreateFromUri(url);
        var whole = await Task.WhenAny(ready.Task, Task.Delay(Sticker.Stick)) == ready.Task ? await ready.Task : 0;
        if (whole <= 0) Forget(id);
        return whole;
    }
    public static MediaPlayer? Film(string id) => films.GetValueOrDefault(id);
    public static void Forget(string id) { if (films.Remove(id, out var p)) p.Dispose(); }

    private static readonly List<MediaPlayer> playing = [];
    public static async Task Play(string? path, double volume, Api api, Action<MediaPlayer>? taken = null) {
        if (path == null || volume <= 0) return;
        try {
            if (!kept.TryGetValue(path, out var data)) data = Keep(path, await api.Data(path));
            if (data == null) return;
            var p = new MediaPlayer { Volume = volume * 0.8, AudioCategory = MediaPlayerAudioCategory.SoundEffects };
            // Карточка Windows остаётся у кино
            p.CommandManager.IsEnabled = false;
            var stream = await Streamed(data);
            taken?.Invoke(p);
            void Over() => App.Later(() => { if (heard == p) heard = null; if (playing.Remove(p)) { p.Dispose(); stream.Dispose(); } });
            p.MediaEnded += (_, _) => Over();
            p.MediaFailed += (_, _) => Over();
            playing.Add(p);
            p.Source = MediaSource.CreateFromStream(stream, Kind(data));
            p.Play();
        } catch (Exception e) when (e is ApiError or COMException or OperationCanceledException) { }
    }
    public static void Hush() { foreach (var p in playing.ToArray()) p.Dispose(); playing.Clear(); }
    /// <summary>Сервер вида звука не говорит: узнаём по первым байтам</summary>
    public static string Kind(byte[] d) => d.AsSpan() switch { [0x4F, 0x67, 0x67, 0x53, ..] => "audio/ogg", [0x52, 0x49, 0x46, 0x46, ..] => "audio/wav", [0x66, 0x4C, 0x61, 0x43, ..] => "audio/flac", [_, _, _, _, 0x66, 0x74, 0x79, 0x70, ..] => "audio/mp4", _ => "audio/mpeg" };

    public static async Task<InMemoryRandomAccessStream> Streamed(byte[] data) {
        var s = new InMemoryRandomAccessStream();
        using (var w = new DataWriter(s.GetOutputStreamAt(0))) { w.WriteBytes(data); await w.StoreAsync(); }
        s.Seek(0);
        return s;
    }

    // Картинка: GIF крутит сама Windows, а WebP — мы

    /// <summary>Показывает картинку, пока её не отменят. `side` — точек экрана по большей стороне</summary>
    public static async Task Show(Image into, byte[] data, int side, CancellationToken ct) {
        if (!Ui.Kit.Calm && data.Length > 21 && data.AsSpan(8, 8).SequenceEqual("WEBPVP8X"u8) && (data[20] & 2) != 0 && await Film(data, side, ct) is { } film) { Roll(into, film, ct); return; }
        if (ct.IsCancellationRequested) return;
        var b = new BitmapImage { AutoPlay = !Ui.Kit.Calm };
        // Поток не закрываем: GIF дочитывает из него следующие кадры
        var s = await Streamed(data);
        try { await b.SetSourceAsync(s); } catch (COMException) { return; }
        if (!ct.IsCancellationRequested) into.Source = b;
    }
    private static async Task<List<(SoftwareBitmapSource frame, int ms)>?> Film(byte[] data, int side, CancellationToken ct) {
        try {
            using var s = await Streamed(data);
            var d = await BitmapDecoder.CreateAsync(s);
            if (d.FrameCount < 2) return null;
            var k = Math.Min(1, side / (double)Math.Max(1, Math.Max(d.PixelWidth, d.PixelHeight)));
            var size = new BitmapTransform { ScaledWidth = (uint)Math.Max(1, d.PixelWidth * k), ScaledHeight = (uint)Math.Max(1, d.PixelHeight * k), InterpolationMode = BitmapInterpolationMode.Linear };
            var film = new List<(SoftwareBitmapSource, int)>();
            // Длинную не обрезаем, а прореживаем: иначе шутка кончится на середине
            var step = Math.Max(1, (d.FrameCount + 59) / 60);
            for (uint i = 0; i < d.FrameCount; i++) {
                var f = await d.GetFrameAsync(i);
                if (ct.IsCancellationRequested) return null;
                // Кадр-заплатка без остальной картинки: такое вернее показать неподвижным
                if (f.PixelWidth != d.PixelWidth || f.PixelHeight != d.PixelHeight) return null;
                var ms = 100;
                try { if ((await f.BitmapProperties.GetPropertiesAsync(["/ANMF/FrameDuration"])).TryGetValue("/ANMF/FrameDuration", out var v)) ms = Convert.ToInt32(v.Value); } catch (Exception e) when (e is COMException or ArgumentException) { }
                if (ms < 20) ms = 100;
                if (i % step != 0) { var (last, was) = film[^1]; film[^1] = (last, was + ms); continue; }
                using var bitmap = await f.GetSoftwareBitmapAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, size, ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage);
                var source = new SoftwareBitmapSource();
                await source.SetBitmapAsync(bitmap);
                film.Add((source, ms));
            }
            return film;
        } catch (Exception e) when (e is COMException or ArgumentException) { return null; }
    }
    private static void Roll(Image into, List<(SoftwareBitmapSource frame, int ms)> film, CancellationToken ct) {
        var n = 0;
        var t = DispatcherQueue.GetForCurrentThread().CreateTimer();
        t.IsRepeating = false;
        void Next() {
            if (ct.IsCancellationRequested) { foreach (var (f, _) in film) f.Dispose(); return; }
            into.Source = film[n].frame;
            t.Interval = TimeSpan.FromMilliseconds(film[n].ms);
            n = (n + 1) % film.Count;
            t.Start();
        }
        t.Tick += (_, _) => Next();
        Next();
    }
}
