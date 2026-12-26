using System.Runtime.InteropServices;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Media.Playback;

namespace DalyCinema;

/// <summary>
/// «Улучшение»: что выбрано, есть ли над чем работать и по силам ли это устройству. Правила — docs/upscale.md, кадры — `Enhancer`.
/// Выключено или работать не с чем — видео идёт обычным путём Windows, а сеть и её слои из памяти убраны.
/// </summary>
sealed partial class Upscaler(PlayerModel p) : Model {
    /// <summary>Выбор один на все устройства человека</summary>
    public Upscale Choice => p.App.Settings?.Upscale?.Mode ?? Upscale.Off;
    public bool Clean => p.App.Settings?.Upscale?.Clean == true;
    public void Pick(Upscale mode) => Pick(("mode", mode), mode == Choice);
    public void Pick(bool clean) => Pick(("clean", clean), clean == Clean);
    /// <summary>Выбрали здесь рукой — пробуем заново, даже если раньше не тянуло</summary>
    private void Pick((string, object?) change, bool same) {
        (Limits, Tired, lost, told) = (null, false, 0, false);
        if (same) Restart(); else p.App.Go(() => p.App.UpdateSettings(Wire.Body(("upscale", Wire.Body(change)))));
    }

    /// <summary>Чего не тянет это устройство: помнит только оно само</summary>
    private string? Limits { get => Read(field); set { p.App.Prefs["upscaleLimit"] = value; Write(ref field, value); } } = p.App.Prefs["upscaleLimit"];
    private Upscale? Limit => Upscales.Limit(Limits, p.Natural, DateTimeOffset.Now);

    /// <summary>У остального такой строки в настройках нет</summary>
    public bool Fits => p.Session?.Title.Drawn() == true;
    /// <summary>Почему сейчас улучшать нечего или нечем</summary>
    public string? Why => p.Session is { Version.Hdr: not null } s && s.Decision?.Video != "transcode" ? L("В\u00A0HDR не\u00A0работает") : !Able ? L("Видеоядро этого устройства так не\u00A0умеет") : place is { Bigger: false } ? L("Для этого экрана видео и\u00A0так чёткое") : Tired || Limit == Upscale.Off ? Weak : null;
    private static string Weak => L("Устройство не\u00A0успевает\u00A0— улучшение выключено");
    private bool Able { get => Read(field); set => Write(ref field, value); } = true;

    /// <summary>Что работает прямо сейчас</summary>
    public Upscale Now { get => Read(field); private set => Write(ref field, value); }
    public Enhancer.Second? Last { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Строка «Статистики»; null — улучшение выключено</summary>
    public string? Stat {
        get {
            if (!Fits || Choice == Upscale.Off) return null;
            if (Now == Upscale.Off) return Why ?? Upscale.Off.Name();
            if (Last is not { } s) return Now.Sign();
            return Format.Join(" · ", Now.Sign(), $"{s.From.w}×{s.From.h} → {s.To.w}×{s.To.h}", L("%@\u00A0мс", s.Ms.ToString("0.0", Lang.Culture)));
        }
    }

    // Где кадр

    private Upscales.Place? place { get => Read(field); set => Write(ref field, value); }
    private double dots = 1;
    /// <summary>Сюда рисует видеокарта. Стоит точно на месте обычного кадра и поверх него</summary>
    public SwapChainPanel View { get; } = new() { HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, IsHitTestVisible = false, IsTabStop = false, Visibility = Visibility.Collapsed };
    /// <summary>`width`, `height` — место под кадр в точках приложения, `dots` — точек экрана в одной такой</summary>
    public void Fit(double width, double height, double dots, (double, double) video, bool fill) {
        this.dots = dots;
        place = Upscales.Fit(video, (width * dots, height * dots), fill);
        if (place is not { } at) return;
        (View.Width, View.Height, View.Margin) = (at.Width / dots, at.Height / dots, new(at.X / dots, at.Y / dots, 0, 0));
        if (enhancer != null) enhancer.Set(Order(at));
    }
    private Enhancer.Order Order(Upscales.Place at) => new((tuner?.Now ?? Choice).File(Clean), (int)at.Width, (int)at.Height, at.FromX, at.FromY, at.PartX, at.PartY, dots);

    // Работа

    private Enhancer? enhancer;
    private Tuner? tuner;
    /// <summary>На чём остановились на кадре такого размера: следующая серия начинает сразу с этого</summary>
    private static readonly Dictionary<int, Upscale> known = [];
    private bool told;
    private int turn, lost;
    /// <summary>Видеоядро пропадает раз за разом: до конца просмотра видео идёт как есть</summary>
    private bool Tired { get => Read(field); set => Write(ref field, value); }
    private (double width, double height) size;

    /// <summary>Зовёт экран плеера, один раз: дальше всё происходит само</summary>
    public void Follow() {
        // Есть ли чем считать, узнаём заранее: строка настроек скажет об этом сразу
        Effect(() => Fits, yes => { if (yes) Launch(async _ => Able = await Gpu.Able); });
        Effect(() => Fits && Choice != Upscale.Off && Why == null && p.Ready && p.Media != null && place != null, on => { if (on) Begin(); else End(); });
        // Поменяли здесь или на другом устройстве
        Effect(() => (Choice, Clean), _ => Restart(), first: false);
        // Другое видео: прежний кадр не должен висеть, пока открывается новое
        Effect(() => p.Phase is PlayerModel.Stage.Loading, loading => { if (loading) { View.Visibility = Visibility.Collapsed; enhancer?.Again(); } });
        OnGone(Close);
    }
    private void Restart() {
        if (enhancer == null || Choice == Upscale.Off) return;
        Tune();
        if (place is { } at) enhancer.Set(Order(at));
    }
    private int Dots => (int)(size.width * size.height);
    private void Tune() { tuner = new(Choice, known.TryGetValue(Dots, out var k) ? k : null, Limit); Now = tuner.Now; }

    private async void Begin() {
        var own = ++turn;
        // Окно тянут за край или выбор перебирают: ждём, пока успокоится
        await Task.Delay(120);
        if (own != turn || enhancer != null || place is not { } at || p.Media is not { } player) return;
        size = (player.PlaybackSession.NaturalVideoWidth, player.PlaybackSession.NaturalVideoHeight);
        Tune();
        var e = enhancer = new Enhancer(player, Order(at));
        e.Ready += () => {
            player.IsVideoFrameServerEnabled = true;
            // На паузе следующего кадра не будет, а этот уже показан
            if (player.PlaybackSession.PlaybackState != MediaPlaybackState.Playing) e.Take();
        };
        e.Shown += chain => { Hang(chain); View.Visibility = Visibility.Visible; };
        e.Counted += Count;
        e.Broken += why => {
            App.Log(why);
            End();
            // Драйвер обновился или видеоядро перезапустилось: пробуем ещё, но не бесконечно
            if (why is GpuLost && ++lost <= 3) Retry(); else if (why is GpuLost or OutOfMemoryException) { Tired = true; p.Tell(Weak); } else Able = false;
        };
        e.Start();
    }
    private async void Retry() {
        var own = turn;
        await Task.Delay(1000);
        if (own == turn && enhancer == null) Begin();
    }
    /// <summary>Обычный путь возвращается первым, наш кадр уходит вторым: чёрного между ними не видно</summary>
    private async void End() {
        turn++;
        if (enhancer is not { } e) return;
        (enhancer, tuner, Now, Last) = (null, null, Upscale.Off, null);
        if (p.Media is { } player) player.IsVideoFrameServerEnabled = false;
        var own = turn;
        await Task.Delay(View.Visibility == Visibility.Visible ? 250 : 0);
        if (own == turn) { View.Visibility = Visibility.Collapsed; Hang(0); }
        e.Stop();
    }
    /// <summary>Плеер сейчас закроют: после этого к нему никто не обращается</summary>
    public void Close() {
        turn++;
        var e = enhancer;
        enhancer = null;
        Hang(0);
        e?.Stop();
    }

    private void Count(Enhancer.Second s) {
        if (tuner == null || place is not { } at || s.File != tuner.Now.File(Clean)) return;
        Last = s;
        var slow = tuner.Second(s.Ms, s.Frame, s.Missed, Battery);
        if (tuner.Now != Upscale.Off) known[s.From.w * s.From.h] = tuner.Now;
        if (tuner.Now == Now && !slow) return;
        if (slow) Limits = Upscales.Limited(Limits, s.From, tuner.Now, DateTimeOffset.Now);
        if (tuner.Now == Upscale.Off) { p.Tell(Weak); return; }
        Now = tuner.Now;
        if (slow && !told) { told = true; p.Tell(L("Устройство не\u00A0успевает\u00A0— включили «%@»", Now.Name())); }
        enhancer?.Set(Order(at));
    }

    private static bool Battery => GetSystemPowerStatus(out var s) && s.Line == 0;
    private struct Power { public byte Line, Flag, Percent, Saver; public int Left, Full; }
    [DllImport("kernel32.dll")] private static extern bool GetSystemPowerStatus(out Power status);

    /// <summary>Отдаёт панели цепочку кадров; 0 — забирает. В самой WinUI такого метода нет, только в её интерфейсе для Direct3D</summary>
    private unsafe void Hang(nint chain) {
        if (chain == 0 && !hung) return;
        hung = chain != 0;
        using var native = new Com((void*)WinRT.MarshalInspectable<object>.FromManaged(View)).Through(c => c.As(new("63AAD0B8-7C24-40FF-85A8-640D944CC325")));
        if (native != null) Gpu.Check(((delegate* unmanaged<void*, void*, int>)native[3])(native, (void*)chain));
    }
    private bool hung;
}
