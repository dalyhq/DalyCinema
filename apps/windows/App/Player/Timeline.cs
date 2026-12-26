using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;

namespace DalyCinema.Ui;

/// <summary>Шкала: место, загруженное, отметки, предпросмотр под курсором. Для чтения с экрана — ползунок</summary>
sealed partial class Timeline : UserControl {
    private const double Preview = 176;
    private readonly PlayerModel p;
    private readonly State<int?> scrub;
    private readonly State<double?> hover = new();
    private readonly State<double> width = new(1);

    internal int Shown => scrub.Value ?? p.PositionMs;
    internal int Duration => Math.Max(1, p.DurationMs);
    internal PlayerModel Model => p;
    private double X(double ms) => width.Value * Math.Clamp(ms / Duration, 0, 1);
    private int At(double x) => (int)(Math.Clamp(x / Math.Max(1, width.Value), 0, 1) * Duration);
    private IReadOnlyList<Marker> Marks => p.Session?.Markers ?? [];

    public Timeline(PlayerModel player, State<int?> scrub, Func<bool> wide) {
        (p, this.scrub) = (player, scrub);
        (IsTabStop, UseSystemFocusVisuals, FocusVisualPrimaryBrush, FocusVisualSecondaryBrush) = (true, true, Ink.Text1, Ink.Clear);
        CornerRadius = new(6);
        Content = Column(4, Bar(), Row(12,
            Txt(() => Format.Clock(Shown), 13, color: Ink.Text2, lines: 1, digits: true),
            Txt(() => Playback.Marker(Shown, Marks) is { } m ? Format.Marker(m.Type) : "", 13, color: Ink.Text3, lines: 1).ShowIf(() => !wide()),
            Live(() => wide() ? p.Session?.Id : null, id => id == null ? null : Chapters()),
            Spring(), Txt(() => "−" + Format.Clock(Duration - Shown), 13, color: Ink.Text2, lines: 1, digits: true)));
    }

    /// <summary>Таймкоды отметок: нажатие ведёт к началу</summary>
    private UIElement Chapters() => Row(6, Quiet(() => Marks).Where(m => m.Type != MarkerType.Unknown).Take(6).Select(m => {
        var (time, name) = (Txt(Format.Clock(m.StartMs), 13, digits: true, lines: 1), Txt(Format.Marker(m.Type).ToLower(Lang.Culture), 13, lines: 1));
        return new Press(() => p.Seek(m.StartMs), Row(5, time, name).Mid()) { MinHeight = 28, Radius = 6, Padding = Pads(6, 0), Label = $"{Format.Marker(m.Type)}, {Format.Clock(m.StartMs)}", VerticalAlignment = VerticalAlignment.Center }
            .Bind(_ => { var on = m.StartMs <= Shown && Shown < m.EndMs; time.Foreground = on ? Ink.Amber : Ink.Text3; name.Foreground = on ? Ink.Text1 : Ink.Text3; });
    }));

    private FrameworkElement Bar() {
        static Border Strip(Brush fill) => new() { Background = fill, HorizontalAlignment = HorizontalAlignment.Left };
        var line = Box(new Border { Background = Ink.Fill3 }, Strip(Ink.Fill3).Bind(b => b.Width = X(p.BufferedMs)),
            Live(() => Box(Marks.Select(m => { var b = Strip(Ink.Of(Ink.White(0.34))); b.Width = Math.Max(2, X(m.EndMs) - X(m.StartMs) - 2); b.Margin = new(X(m.StartMs) + 1, 0, 0, 0); return b; }))),
            Strip(Ink.Amber).Bind(b => b.Width = X(Shown))).Mid();
        line.CornerRadius = new(3);
        line.Bind(l => l.Height = scrub.Value != null || hover.Value != null ? 6 : 4);
        var (move, grow) = (new TranslateTransform(), new ScaleTransform { CenterX = 7, CenterY = 7 });
        var thumb = Plate(null, Ink.Amber, 7).Size(14, 14).Left().Mid();
        thumb.RenderTransform = new TransformGroup { Children = { grow, move } };
        thumb.Bind(_ => { move.X = X(Shown) - 7; grow.ScaleX = grow.ScaleY = scrub.Value != null ? 1.25 : hover.Value != null ? 1 : 0.8; });

        // Предпросмотр выше шкалы: холст его не обрезает
        var seen = new Canvas { Height = 0, VerticalAlignment = VerticalAlignment.Top, IsHitTestVisible = false };
        int? Ms() => scrub.Value ?? (hover.Value is { } x ? At(x) : null);
        var over = Column(6, Live(() => p.Session?.Storyboard, b => b == null ? null : new PreviewFrame(p, b, Ms, Preview)),
            PlayerScreen.Over(Txt(() => Ms() is { } ms ? Format.Join("  ", Format.Clock(ms), Playback.Marker(ms, Marks) is { } m ? Format.Marker(m.Type) : null) ?? "" : "", 13, Weight.Semi, lines: 1, digits: true), 1, 4, Pads(8, 3)).Center()).Bottom();
        var box = Box(over).Size(Preview, 260);
        Canvas.SetTop(box, -256);
        seen.Children.Add(box);
        box.Bind(b => { var ms = Ms(); b.Visibility = ms == null || p.DurationMs == 0 ? Visibility.Collapsed : Visibility.Visible; if (ms is { } t) Canvas.SetLeft(b, Math.Clamp(X(t) - Preview / 2, 0, Math.Max(0, width.Value - Preview))); });

        var bar = Box(line, thumb, seen).Size(height: 36);
        bar.Background = Ink.Clear;
        bar.SizeChanged += (_, e) => width.Value = Math.Max(1, e.NewSize.Width);
        double Here(PointerRoutedEventArgs e) => e.GetCurrentPoint(bar).Position.X;
        bar.PointerPressed += (_, e) => {
            if (p.DurationMs == 0 || e.GetCurrentPoint(bar).Properties.IsRightButtonPressed || !bar.CapturePointer(e.Pointer)) return;
            e.Handled = true;
            scrub.Value = At(Here(e));
        };
        bar.PointerMoved += (_, e) => { hover.Value = Here(e); if (scrub.Value != null) scrub.Value = At(Here(e)); };
        bar.PointerReleased += (_, e) => {
            if (scrub.Value is not { } ms) return;
            p.Seek(ms);
            scrub.Value = null;
            bar.ReleasePointerCapture(e.Pointer);
            e.Handled = true;
        };
        // Жест забрала система: место прежнее
        bar.PointerCaptureLost += (_, _) => scrub.Value = null;
        bar.PointerExited += (_, _) => hover.Value = null;
        return bar;
    }

    protected override AutomationPeer OnCreateAutomationPeer() => new Peer(this);
    private sealed partial class Peer(Timeline t) : FrameworkElementAutomationPeer(t), IRangeValueProvider {
        protected override object GetPatternCore(PatternInterface what) => what == PatternInterface.RangeValue ? this : base.GetPatternCore(what);
        protected override AutomationControlType GetAutomationControlTypeCore() => AutomationControlType.Slider;
        protected override string GetClassNameCore() => nameof(Timeline);
        protected override string GetNameCore() => L("Позиция");
        protected override string GetItemStatusCore() => L("%@ из %@", Format.Clock(t.Shown), Format.Clock(t.Duration));
        // Чтение с экрана говорит секунды: миллисекунды никому не нужны
        public double Value => t.Shown / 1000;
        public double Minimum => 0;
        public double Maximum => t.Duration / 1000;
        public double SmallChange => 10;
        public double LargeChange => 60;
        public bool IsReadOnly => t.Model.DurationMs == 0;
        public void SetValue(double seconds) => t.Model.Seek(seconds * 1000);
    }
}

/// <summary>Кадр из спрайта над шкалой. Показать нечего — его нет: пустая рамка поверх видео хуже</summary>
sealed partial class PreviewFrame : UserControl {
    private readonly PlayerModel p;
    private readonly Storyboard board;
    private readonly Dictionary<int, BitmapImage> sheets = [];
    private readonly State<int> came = new();
    private readonly double k;

    public PreviewFrame(PlayerModel player, Storyboard b, Func<int?> at, double width) {
        (p, board, k) = (player, b, width / Math.Max(1, b.Width));
        var height = Math.Round(b.Height * k);
        var image = new Image { Stretch = Stretch.Fill };
        var hole = new Canvas { Width = width, Height = height, Clip = new RectangleGeometry { Rect = new(0, 0, width, height) }, Children = { image } };
        // Пока раздача качается, каждый кадр — свой лист
        var single = b.Columns * b.Rows == 1;
        Content = Box(Plate(hole, Ink.Ink2, 6), new Border { BorderBrush = Ink.Of(Ink.White(0.7)), BorderThickness = new(1.5), CornerRadius = new(6) }).Size(width, height);
        IsHitTestVisible = false;
        this.Bind(x => {
            _ = came.Value;
            if (at() is not { } ms || Playback.TileAt(b, ms) is not { } tile) return;
            // Нужный лист в пути — виден сосед, но приглушённо
            var near = sheets.ContainsKey(tile.Sheet) ? tile.Sheet : single ? Enumerable.Range(1, 3).SelectMany(n => new[] { tile.Sheet - n, tile.Sheet + n }).Cast<int?>().FirstOrDefault(n => sheets.ContainsKey(n!.Value)) : null;
            x.Opacity = near == null ? 0 : 1;
            if (near is not { } shown) return;
            var s = sheets[shown];
            if (image.Source != s) { image.Source = s; image.Width = s.PixelWidth * k; image.Height = s.PixelHeight * k; }
            Canvas.SetLeft(image, -tile.Column * board.Width * k); Canvas.SetTop(image, -tile.Row * board.Height * k);
            image.Opacity = shown == tile.Sheet ? 1 : 0.55;
        });
        Launch(() => at() is { } ms ? Playback.TileAt(b, ms)?.Sheet : null, async (n, ct) => {
            if (n is not { } sheet || sheets.ContainsKey(sheet)) return;
            // Шкалу ведут быстро: спрашиваем только там, где задержались
            if (single) await Task.Delay(60, ct);
            if (await Get(sheet, ct) is { } got && !ct.IsCancellationRequested) { sheets[sheet] = got; came.Value++; }
        });
    }
    private async Task<BitmapImage?> Get(int n, CancellationToken ct) {
        var path = board.Url.Replace("{n}", $"{n}");
        try {
            var data = path.StartsWith("file:", StringComparison.Ordinal) ? await File.ReadAllBytesAsync(new Uri(path).LocalPath, ct) : await p.Api.Data(path, ct);
            var b = new BitmapImage();
            using var s = await StickerStore.Streamed(data);
            await b.SetSourceAsync(s);
            return b;
        } catch (Exception e) when (e is ApiError or IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException) { return null; }
    }
}
