using System.Security.Cryptography;
using System.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Streams;

namespace DalyCinema.Ui;

/// <summary>Картинки: память, диск, сеть. Одна и та же одновременно качается один раз</summary>
static class Pictures {
    private const long Limit = 400L << 20;
    private static readonly string dir = Path.Combine(Places.Cache, "pictures");
    private static readonly Dictionary<string, WeakReference<BitmapImage>> ready = [];
    private static readonly Dictionary<string, Task<byte[]?>> going = [];
    private static readonly SemaphoreSlim gate = new(8);
    private static readonly HttpClient http = new(new SocketsHttpHandler { AutomaticDecompression = System.Net.DecompressionMethods.All, ConnectTimeout = TimeSpan.FromSeconds(15) }) { Timeout = TimeSpan.FromSeconds(60) };

    /// <summary>Немного постоянных ширин, чтобы кеш сервера и устройства не дробился</summary>
    public static int Step(double px) { foreach (var w in (int[])[160, 320, 480, 640, 960, 1280, 1920, 2560]) if (w >= px) return w; return 3840; }

    public static BitmapImage? Ready(string url) => ready.TryGetValue(url, out var r) && r.TryGetTarget(out var b) ? b : null;
    /// <summary>null — получить не вышло</summary>
    public static async Task<BitmapImage?> Get(string url, CancellationToken ct) {
        if (Ready(url) is { } known) return known;
        var data = await Data(url).WaitAsync(ct);
        if (data == null) return null;
        if (Ready(url) is { } meanwhile) return meanwhile;
        var b = new BitmapImage();
        try {
            using var s = new InMemoryRandomAccessStream();
            using (var w = new DataWriter(s.GetOutputStreamAt(0))) { w.WriteBytes(data); await w.StoreAsync(); }
            await b.SetSourceAsync(s);
        } catch (Exception e) when (e is not OperationCanceledException) { return null; }
        ready[url] = new(b);
        return b;
    }
    public static Task<byte[]?> Data(string url) {
        if (going.TryGetValue(url, out var t)) return t;
        t = Fetch(url);
        going[url] = t;
        _ = Forget();
        return t;
        async Task Forget() { try { await t; } finally { going.Remove(url); } }
    }
    private static async Task<byte[]?> Fetch(string url) {
        if (Uri.TryCreate(url, UriKind.Absolute, out var u) && u.IsFile) try { return await File.ReadAllBytesAsync(u.LocalPath); } catch (IOException) { return null; }
        var file = Path.Combine(dir, Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(url)))[..32]);
        try { if (File.Exists(file)) { var kept = await File.ReadAllBytesAsync(file); File.SetLastAccessTimeUtc(file, DateTime.UtcNow); return kept; } } catch (IOException) { }
        await gate.WaitAsync();
        try {
            var data = await Task.Run(() => http.GetByteArrayAsync(url));
            // Имя файл получает, только когда записан целиком
            await Task.Run(() => { try { Directory.CreateDirectory(dir); var part = file + "." + Guid.NewGuid().ToString("N")[..6]; File.WriteAllBytes(part, data); File.Move(part, file, true); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { } });
            return data;
        } catch (Exception e) when (e is HttpRequestException or TaskCanceledException or IOException) { return null; } finally { gate.Release(); }
    }
    /// <summary>При запуске: давно не нужное уходит с диска</summary>
    public static Task Tidy() => Task.Run(() => {
        try {
            long kept = 0;
            foreach (var f in new DirectoryInfo(dir).EnumerateFiles().OrderByDescending(f => f.LastAccessTimeUtc)) if ((kept += f.Length) > Limit) f.Delete();
        } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    });
    public static void Wipe() { try { Directory.Delete(dir, true); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { } ready.Clear(); }
}

static partial class Kit {
    /// <summary>Сколько точек экрана в одной нашей</summary>
    public static double Dots => App.Now.Window.Content?.XamlRoot?.RasterizationScale ?? 1;

    /// <summary>
    /// Картинка сервера, заполняющая место. Без картинки — тихая подложка со знаком. `width` — ширина на экране: по ней выбирается размер.
    /// `veiled` — «Без спойлеров»: кадр угадывается, но ничего не выдаёт. `top` — сколько сверху важнее, чем снизу (0 — верх, 0.5 — середина).
    /// </summary>
    public static Grid Picture(Func<string?> path, double width, bool symbol = true, Brush? fill = null, double radius = 0, Func<bool>? veiled = null, AlignmentY y = AlignmentY.Center, AlignmentX x = AlignmentX.Center) {
        var mark = symbol ? Glyph(Math.Min(40, width / 3), Ink.Fill1).Center().Mid() : null;
        var image = Plate(null, null, radius).Fade(0);
        // Размытое — та же картинка в три десятка точек, растянутая на всё место
        Launch(() => { var v = veiled?.Invoke() ?? false; return (url: Url(path(), v ? 32 : width * Dots, v), v); }, async (k, ct) => {
            if (k.url == null) { image.Opacity = 0; if (mark != null) mark.Visibility = Visibility.Visible; return; }
            var now = Pictures.Ready(k.url);
            var b = now ?? await Pictures.Get(k.url, ct);
            if (ct.IsCancellationRequested) return;
            image.OpacityTransition = now != null || Calm ? null : new ScalarTransition { Duration = TimeSpan.FromMilliseconds(240) };
            image.Background = b == null ? null : new ImageBrush { ImageSource = b, Stretch = Stretch.UniformToFill, AlignmentY = y, AlignmentX = x };
            image.Opacity = b == null ? 0 : k.v ? 0.6 : 1;
            if (mark != null) mark.Visibility = b == null ? Visibility.Visible : Visibility.Collapsed;
        });
        return Box(Plate(null, fill ?? Ink.Ink2, radius), mark, image).Mute();
    }
    public static Grid Picture(string? path, double width, bool symbol = true, Brush? fill = null, double radius = 0, Func<bool>? veiled = null, AlignmentY y = AlignmentY.Center, AlignmentX x = AlignmentX.Center) => Picture(() => path, width, symbol, fill, radius, veiled, y, x);
    private static string? Url(string? path, double px, bool small = false) => path == null ? null : path.StartsWith("file:") ? path : App.Now.Model.Api?.Image(path, small ? 160 : Pictures.Step(px));

    /// <summary>Человек: картинка или первая буква имени</summary>
    public static Grid Avatar(string name, string? url, double size = 36) => (url != null
        ? Picture(url, size, false, Ink.Ink3, size / 2)
        : Box(Plate(null, Ink.Ink3, size / 2), Txt(name.Length > 0 ? name[..1].ToUpper() : "", Math.Round(size * 0.42), Weight.Semi, Ink.Text2, 1).Center().Mid())).Size(size, size).Left().Mid().Mute();
}
