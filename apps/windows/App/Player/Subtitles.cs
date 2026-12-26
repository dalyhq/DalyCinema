using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Microsoft.UI.Xaml.Media;

namespace DalyCinema.Ui;

/// <summary>Реплики поверх кадра. Размер и место — от кадра 16:9, а не от окна: в высоком окне и рядом с панелью вокруг кадра много пустого места</summary>
sealed partial class Subtitles : UserControl {
    /// <summary>Обводка: восемь тёмных копий по кругу. Тени у текста Windows размыты и на снегу не читаются</summary>
    private static readonly (double x, double y)[] around = [.. Enumerable.Range(0, 8).Select(i => (Math.Cos(i * Math.PI / 4), Math.Sin(i * Math.PI / 4)))];

    /// <summary>`lift` — высота видимого управления: реплики поднимаются над шкалой, верхние опускаются под шапку</summary>
    public Subtitles(Func<IReadOnlyList<Cue>> cues, Func<double> lift) {
        var size = new State<(double width, double height)>();
        IsHitTestVisible = IsTabStop = false;
        SizeChanged += (_, e) => size.Value = (e.NewSize.Width, e.NewSize.Height);
        double Height() => Math.Min(size.Value.height, size.Value.width * 9 / 16);
        double Edge() => (size.Value.height - Height()) / 2 + Height() * 0.07;
        // В маленьком окне поверх других буквам можно быть мельче
        double Letter() => Math.Clamp(Height() * 0.05, size.Value.width < 400 ? 9 : 13, 64);
        FrameworkElement Side(bool top) => Live(() => (letter: Math.Round(Letter() * (top ? 0.82 : 1), 1), width: Math.Round(size.Value.width * 0.86), all: cues().Where(c => c.Top == top).ToLossy()), k =>
            k.width <= 0 || k.all.Count == 0 ? null : Column(4, k.all.Select(c => Line(c, k.letter, k.width)))).Center();
        Content = Box(Side(true).Top().Bind(s => s.Margin = new(0, lift() > 0 ? Math.Max(84, Edge()) : Edge(), 0, 0)), Side(false).Bottom().Bind(s => s.Margin = new(0, 0, 0, Math.Max(lift(), Edge()))));
    }
    private static Grid Line(Cue c, double size, double width) {
        TextBlock Copy(Brush ink, double x, double y) {
            var t = Txt("", size, Weight.Semi, ink, middle: true, line: 1.24);
            (t.TextWrapping, t.CharacterSpacing) = (TextWrapping.Wrap, 0);
            t.Inlines.Clear();
            foreach (var r in c.Runs) {
                var run = new Run { Text = r.Text };
                if (r.Italic) run.FontStyle = Windows.UI.Text.FontStyle.Italic;
                if (r.Bold) { run.FontWeight = Weight.Bold; run.FontFamily = Weight.Face(Weight.Bold); }
                t.Inlines.Add(run);
            }
            if (x != 0 || y != 0) t.RenderTransform = new TranslateTransform { X = x, Y = y };
            return t;
        }
        var r = Math.Max(1, size * 0.06);
        return Box([.. around.Select(a => Copy(Ink.Night, a.x * r, a.y * r)), Copy(Ink.Snow, 0, 0)]).Max(width).Center();
    }
}
