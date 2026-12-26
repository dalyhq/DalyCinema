using System.Net.Http.Headers;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Media.Core;
using Windows.Media.Playback;

namespace DalyCinema.Ui;

/// <summary>Трейлер по кругу и без звука. До первого кадра он прозрачен: под ним остаётся картинка</summary>
static class Trailers {
    public static UIElement View(string path) {
        var view = new MediaPlayerElement { Stretch = Stretch.UniformToFill, IsHitTestVisible = false, IsTabStop = false, Opacity = 0, OpacityTransition = new ScalarTransition { Duration = TimeSpan.FromMilliseconds(300) } }.Mute();
        if (App.Now.Model.Api is not { } api || api.Resolve(path) is not { } url) return view;
        var gone = false;
        MediaPlayer? player = null; Source? source = null; Film? film = null;
        OnGone(() => { gone = true; view.SetMediaPlayer(null); player?.Dispose(); source?.Dispose(); film?.Dispose(); });
        Launch(async ct => {
            try {
                // Токен — только своему серверу
                film = await Film.Open(url, url.Authority == api.Base.Authority ? api.Token : null, ct);
                if (gone) { film?.Dispose(); return; }
                if (film == null) return;
                source = new(film);
                player = new MediaPlayer { IsMuted = true, IsLoopingEnabled = true, AutoPlay = true };
                player.CommandManager.IsEnabled = false;
                player.PlaybackSession.PlaybackStateChanged += (s, _) => { if (s.PlaybackState == MediaPlaybackState.Playing) App.Later(() => { if (!gone) view.Opacity = 1; }); };
                player.Source = source.Item;
                view.SetMediaPlayer(player);
            } catch (Exception e) when (e is not OperationCanceledException) { /* трейлер — украшение: без него остаётся кадр */ }
        });
        return view;
    }
    private sealed class Source : IDisposable {
        private readonly MediaSource media;
        public MediaPlaybackItem Item { get; }
        public Source(Film film) {
            media = MediaSource.CreateFromStream(film.AsRandomAccessStream(), film.Type);
            Item = new(media);
            // Дорожка звука, даже выключенная, остановила бы чужую музыку
            Item.AudioTracksChanged += (x, _) => { try { x.AudioTracks.SelectedIndex = -1; } catch (Exception) { } };
        }
        public void Dispose() => media.Dispose();
    }

    /// <summary>Файл на сервере, который читают кусками с любого места: проигрывателю Windows заголовок со входом иначе не передать</summary>
    private sealed class Film : Stream {
        private readonly Uri url; private readonly string? token;
        private readonly CancellationTokenSource shut = new();
        private HttpResponseMessage? answer; private Stream? body; private long at;
        public string Type { get; private set; } = "video/mp4";
        private long length;
        private Film(Uri url, string? token) => (this.url, this.token) = (url, token);

        /// <summary>null — сервер не отдаёт файл частями</summary>
        public static async Task<Film?> Open(Uri url, string? token, CancellationToken ct) {
            var f = new Film(url, token);
            try { await f.Ask(0, ct); return f; } catch (Exception e) when (e is HttpRequestException or IOException) { f.Dispose(); return null; }
        }
        private async Task Ask(long from, CancellationToken ct) {
            body = null; answer?.Dispose(); answer = null;
            using var r = new HttpRequestMessage(HttpMethod.Get, url) { Headers = { Range = new RangeHeaderValue(from, null) } };
            if (token != null) r.Headers.Authorization = new("Bearer", token);
            answer = await Api.Client.SendAsync(r, HttpCompletionOption.ResponseHeadersRead, ct).ConfigureAwait(false);
            if (answer.StatusCode != System.Net.HttpStatusCode.PartialContent || answer.Content.Headers.ContentRange?.Length is not { } n) throw new HttpRequestException("без частей");
            (length, at) = (n, from);
            if (answer.Content.Headers.ContentType?.MediaType is { } t) Type = t;
            body = await answer.Content.ReadAsStreamAsync(ct).ConfigureAwait(false);
        }
        public override async ValueTask<int> ReadAsync(Memory<byte> to, CancellationToken ct = default) {
            if (Position >= length) return 0;
            using var both = CancellationTokenSource.CreateLinkedTokenSource(ct, shut.Token);
            if (body == null || at != Position) await Ask(Position, both.Token).ConfigureAwait(false);
            var n = await body!.ReadAsync(to, both.Token).ConfigureAwait(false);
            at += n; Position = at;
            return n;
        }
        public override Task<int> ReadAsync(byte[] to, int start, int count, CancellationToken ct) => ReadAsync(to.AsMemory(start, count), ct).AsTask();
        public override int Read(byte[] to, int start, int count) => ReadAsync(to.AsMemory(start, count)).AsTask().GetAwaiter().GetResult();
        public override bool CanRead => true;
        public override bool CanSeek => true;
        public override bool CanWrite => false;
        public override long Length => length;
        public override long Position { get; set; }
        public override long Seek(long offset, SeekOrigin origin) => Position = origin switch { SeekOrigin.Begin => offset, SeekOrigin.End => length + offset, _ => Position + offset };
        public override void Flush() { }
        public override void SetLength(long value) => throw new NotSupportedException();
        public override void Write(byte[] from, int start, int count) => throw new NotSupportedException();
        protected override void Dispose(bool all) { if (all) { shut.Cancel(); answer?.Dispose(); } base.Dispose(all); }
    }
}
