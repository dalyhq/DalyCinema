using System.Diagnostics;
using Windows.Media.Playback;

namespace DalyCinema;

/// <summary>
/// Кадры плеера → сеть → экран, в своём потоке. Кадр, на который не хватило времени, пропускается: очередь не копим, звук идёт своим чередом.
/// Команды приходят из потока окна, ответы уходят туда же.
/// </summary>
sealed class Enhancer {
    /// <summary>Чем считать и куда рисовать: точки экрана и видимая часть кадра</summary>
    public readonly record struct Order(string File, int Width, int Height, double FromX, double FromY, double PartX, double PartY, double Dots);
    /// <summary>Как прошла секунда. `Frame` — сколько кадр живёт на экране, мс; `Missed` — доля пропущенных</summary>
    public sealed record Second(string File, double Ms, double Frame, double Missed, (int w, int h) From, (int w, int h) To);

    private readonly MediaPlayer player;
    private readonly AutoResetEvent wake = new(false);
    private readonly Thread thread;
    private readonly Lock gate = new(), touch = new();
    private Order order;
    private bool changed, again;
    private volatile bool stop;
    private int fresh, came;
    private Task<Painter>? next; private string? nextFile;

    /// <summary>Сеть собрана: пора просить у плеера кадры</summary>
    public event Action? Ready;
    /// <summary>Первый кадр на экране; число — указатель на цепочку кадров, живёт до `Stop`</summary>
    public event Action<nint>? Shown;
    public event Action<Second>? Counted;
    /// <summary>Рисовать больше нечем. Поток уже закончился</summary>
    public event Action<Exception>? Broken;

    public Enhancer(MediaPlayer player, Order first) {
        (this.player, order) = (player, first);
        player.VideoFrameAvailable += Came;
        thread = new(Work) { IsBackground = true, Name = "Upscale", Priority = ThreadPriority.AboveNormal };
    }
    /// <summary>Отдельно от создания: сперва подписываются</summary>
    public void Start() => thread.Start();
    private void Came(MediaPlayer sender, object args) { Interlocked.Increment(ref came); Volatile.Write(ref fresh, 1); wake.Set(); }

    public void Set(Order o) { lock (gate) { if (order == o) return; (order, changed) = (o, true); } wake.Set(); }
    /// <summary>Взять нынешний кадр, не дожидаясь следующего: на паузе его не будет</summary>
    public void Take() { Volatile.Write(ref fresh, 1); wake.Set(); }
    /// <summary>Видео сменилось: о первом кадре нового сказать отдельно</summary>
    public void Again() { lock (gate) again = true; }
    /// <summary>После этого плеер можно закрывать: к нему уже никто не обращается</summary>
    public void Stop() {
        if (stop) return;
        player.VideoFrameAvailable -= Came;
        // Ждём только обращения к плееру, а не всей работы: в это время может собираться сеть
        lock (touch) stop = true;
        wake.Set();
    }

    private void Tell(Action work) { if (!stop) App.Later(() => { if (!stop) work(); }); }

    private void Work() {
        Gpu? gpu = null; Painter? painter = null; Gpu.Tex? frame = null; Gpu.Chain? chain = null;
        Exception? why = null;
        try {
            Order o;
            lock (gate) o = order;
            gpu = new Gpu();
            var file = o.File;
            painter = new Painter(gpu, file);
            Tell(() => Ready?.Invoke());
            var (first, drawn, since, painted, times) = (true, false, Stopwatch.GetTimestamp(), 0, new List<double>());
            while (true) {
                wake.WaitOne();
                if (stop) return;
                bool moved, anew;
                lock (gate) (o, moved, changed, anew, again) = (order, changed, false, again, false);
                if (anew) first = true;
                // Другая сеть собирается в стороне: пока её нет, рисует прежняя
                if (next == null && o.File != file) { var (g, f) = (gpu, o.File); nextFile = f; next = Task.Run(() => new Painter(g, f)); next.ContinueWith(_ => wake.Set()); }
                var other = false;
                if (next is { IsCompleted: true }) {
                    var made = next.GetAwaiter().GetResult();
                    // Пока собирали, могли передумать
                    if (nextFile == o.File) { painter.Dispose(); (painter, file, other) = (made, o.File, true); times.Clear(); } else { made.Dispose(); wake.Set(); }
                    (next, nextFile) = (null, null);
                }
                var taken = Interlocked.Exchange(ref fresh, 0) == 1 && Copy(gpu, ref frame);
                if (frame == null || !(taken || moved || other)) continue;

                var (w, h) = Fitted(o, frame);
                chain ??= gpu.Screen(w, h);
                gpu.Begin();
                if (taken || other || !drawn) painter.Think(frame);
                drawn = true;
                chain.Fit(w, h, (float)(o.Width / o.Dots / w), (float)(o.Height / o.Dots / h));
                painter.Draw(frame, chain.Target, w, h, o.FromX, o.FromY, o.PartX, o.PartY);
                var ms = gpu.End(chain.Show);
                if (taken) { painted++; if (ms is { } x) times.Add(x); }
                if (first && taken) { first = false; nint it; unsafe { it = (nint)(void*)chain.It; } Tell(() => Shown?.Invoke(it)); }

                var passed = Stopwatch.GetElapsedTime(since).TotalMilliseconds;
                if (passed < 1000) continue;
                var got = Interlocked.Exchange(ref came, 0);
                // На паузе и после перемотки считать нечего
                if (passed < 2000 && got >= 5 && times.Count > 0 && Playing) {
                    times.Sort();
                    var s = new Second(file, times[times.Count / 2], passed / got, Math.Clamp((got - painted) / (double)got, 0, 1), (frame.Width, frame.Height), (w, h));
                    Tell(() => Counted?.Invoke(s));
                }
                (since, painted) = (Stopwatch.GetTimestamp(), 0); times.Clear();
            }
        } catch (Exception e) { why = e; } finally {
            static void Quietly(Action? work) { try { work?.Invoke(); } catch (Exception e) { App.Log(e); } }
            Quietly(() => { if (next != null) { next.Wait(); next.Result.Dispose(); } });
            Quietly(() => chain?.Dispose()); Quietly(() => painter?.Dispose()); Quietly(() => frame?.Dispose()); Quietly(() => gpu?.Dispose());
            if (why != null) Tell(() => Broken?.Invoke(why));
        }
    }
    private bool Playing { get { lock (touch) return !stop && player.PlaybackSession.PlaybackState == MediaPlaybackState.Playing; } }
    /// <summary>Не больше чем вдвое: крупнее сеть не рисует, дальше растянет сама Windows</summary>
    private static (int w, int h) Fitted(Order o, Gpu.Tex frame) {
        var k = Math.Min(1, Math.Min(frame.Width * 2 * o.PartX / o.Width, frame.Height * 2 * o.PartY / o.Height));
        return (Math.Max(1, (int)Math.Round(o.Width * k)), Math.Max(1, (int)Math.Round(o.Height * k)));
    }
    /// <summary>false — у плеера кадра нет: видео только что сменили или закрыли</summary>
    private bool Copy(Gpu gpu, ref Gpu.Tex? frame) {
        using var _ = touch.EnterScope();
        if (stop) return false;
        var (w, h) = ((int)player.PlaybackSession.NaturalVideoWidth, (int)player.PlaybackSession.NaturalVideoHeight);
        if (w == 0 || h == 0) return false;
        if (frame == null || (frame.Width, frame.Height) != (w, h)) { frame?.Dispose(); frame = null; frame = gpu.Frame(w, h); }
        try { using var s = Gpu.Surface(frame); player.CopyFrameToVideoSurface(s); return true; } catch (Exception e) when (e is System.Runtime.InteropServices.COMException or InvalidOperationException or ArgumentException) { gpu.Alive(); return false; }
    }
}
