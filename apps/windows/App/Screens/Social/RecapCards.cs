using System.Diagnostics;
using System.Numerics;
using Microsoft.UI.Composition;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace DalyCinema.Ui;

/// <summary>Сколько места у рассказа и какие в нём размеры</summary>
sealed record RecapStage(double Width, double Height) {
    /// <summary>Полоски карточек — под кнопками окна, крестик — под полосками</summary>
    public const double Top = Metrics.Cap + 12, Under = Top + 52;
    public bool Wide => Width >= 600;
    /// <summary>Низкое широкое окно: в столбик сюда почти ничего не встаёт</summary>
    public bool Low => Wide && Height < 480;
    /// <summary>По бокам широкого окна стоят стрелки</summary>
    public double Pad => Wide ? 44 : 20;
    public double Bottom => Wide && !Low ? 32 : 20;
    public double Across => Math.Max(0, Width - Pad * 2);
    public double Down => Math.Max(0, Height - Under - Bottom);
    /// <summary>Строка во всю ширину большого окна не читается</summary>
    public double Column => Wide ? Math.Min(Across * 0.72, 900) : Across;
    public double Pick(double narrow, double wide) => Wide ? wide : narrow;
}

static class RecapMotion {
    /// <summary>Мягкое появление по очереди. `still` — всё сразу на месте: окно растянули, а карточка та же</summary>
    public static T Rise<T>(this T e, int turn, bool still) where T : UIElement {
        if (still || Calm) return e;
        var c = ElementCompositionPreview.GetElementVisual(e).Compositor;
        ElementCompositionPreview.SetIsTranslationEnabled(e, true);
        var all = c.CreateAnimationGroup();
        foreach (var (what, from, to) in ((string, float, float)[])[("Opacity", 0, 1), ("Translation.Y", 14, 0)]) {
            var a = c.CreateScalarKeyFrameAnimation();
            a.Target = what; a.InsertKeyFrame(0, from); a.InsertKeyFrame(1, to, Soft(c)); a.Duration = TimeSpan.FromMilliseconds(500);
            a.DelayTime = TimeSpan.FromMilliseconds(80 * turn); a.DelayBehavior = AnimationDelayBehavior.SetInitialValueBeforeDelay;
            all.Add(a);
        }
        ElementCompositionPreview.SetImplicitShowAnimation(e, all);
        return e;
    }
    /// <summary>Полоса вырастает слева направо</summary>
    public static T Unroll<T>(this T e, int turn, bool still) where T : UIElement {
        if (still || Calm) return e;
        var v = ElementCompositionPreview.GetElementVisual(e);
        var a = v.Compositor.CreateVector3KeyFrameAnimation();
        a.InsertKeyFrame(0, new Vector3(0, 1, 1)); a.InsertKeyFrame(1, Vector3.One, Soft(v.Compositor)); a.Duration = TimeSpan.FromMilliseconds(800);
        a.DelayTime = TimeSpan.FromMilliseconds(150 + 80 * turn); a.DelayBehavior = AnimationDelayBehavior.SetInitialValueBeforeDelay;
        v.StartAnimation("Scale", a);
        return e;
    }
    private static CompositionEasingFunction Soft(Compositor c) => c.CreateCubicBezierEasingFunction(new(0, 0), new(0.2f, 1));

    /// <summary>Звать `step` каждый кадр с прошедшими секундами, пока отвечает true. Свёрнутое окно кадров не рисует — и время в нём стоит</summary>
    public static async Task Frames(Func<double, bool> step, CancellationToken ct) {
        ct.ThrowIfCancellationRequested();
        var done = new TaskCompletionSource();
        long was = 0;
        void Frame(object? _, object e) {
            var now = Stopwatch.GetTimestamp();
            // Задержку длиннее десятой секунды человек не видел: она не в счёт
            var passed = was == 0 ? 0 : Math.Min(0.1, Stopwatch.GetElapsedTime(was, now).TotalSeconds);
            was = now;
            if (!step(passed)) done.TrySetResult();
        }
        CompositionTarget.Rendering += Frame;
        using var stop = ct.Register(() => done.TrySetCanceled(ct));
        try { await done.Task; } finally { CompositionTarget.Rendering -= Frame; }
    }
}

/// <summary>Крупное — целиком: кегль меньше, пока самое длинное слово не встанет в строку, а всё вместе — в отведённую высоту</summary>
static class Headline {
    private const double Step = 1.06;
    public static TextBlock Make(string text, double size) => new() {
        Text = text, FontSize = size, FontWeight = Weight.Bold, FontFamily = Weight.Face(Weight.Bold), Foreground = Ink.Text1, TextWrapping = TextWrapping.WrapWholeWords, LineHeight = size * Step, LineStackingStrategy = LineStackingStrategy.BlockLineHeight,
        // У каждой буквы своё поле слева: крупные строки равняются по самим буквам
        CharacterSpacing = -31, OpticalMarginAlignment = OpticalMarginAlignment.TrimSideBearings,
    };
    public static TextBlock Fit(string text, double size, double width, double height, double least = 18) {
        var probe = Make("", size);
        probe.TextWrapping = TextWrapping.NoWrap;
        // По неразрывному пробелу строку не рвут
        var widest = text.Split(' ', '\n').Max(w => { probe.Text = w; probe.Measure(new(double.PositiveInfinity, double.PositiveInfinity)); return probe.DesiredSize.Width; });
        if (widest > width) size *= width / widest * 0.98;
        while (true) {
            var t = Make(text, size);
            t.Measure(new(width, double.PositiveInfinity));
            if (size <= least || t.DesiredSize.Height <= height + 1) return Make(text, size);
            size *= 0.94;
        }
    }
}

/// <summary>Одна карточка в размере `k`. `still` — без появления; `finish` — кнопки последней карточки</summary>
sealed class RecapPage(RecapCard card, RecapStage stage, double k, bool still, Func<UIElement> finish) {
    /// <summary>Прокрутки в рассказе нет: не помещается — всё мельче</summary>
    public static readonly double[] Sizes = [1, 0.88, 0.76, 0.64, 0.54];
    private double Of(double n) => Math.Round(n * k);

    public FrameworkElement View() => card.Look switch {
        RecapLook.Cover => Caption(stage.Pick(116, 190), 0.6),
        RecapLook.List when stage.Low => Aside(52, Lines()),
        RecapLook.List => Column(Of(24), Caption(stage.Pick(38, 56), 0.25), stage.Wide ? Posters() : Rows()),
        RecapLook.Bars when stage.Low => Aside(72, Bars()),
        RecapLook.Bars => Column(Of(28), Caption(stage.Pick(52, 88), 0.4), Bars().Size(Math.Min(stage.Across, 560)).Left()),
        RecapLook.Finale => Finale(),
        _ => Column(Of(28), Caption(RecapCount.Counts(card.Value ?? "") ? stage.Pick(84, 140) : stage.Pick(58, 96), 0.5),
            card.Facts.Count == 0 ? null : Wrapped(Of(32), Of(14), card.Facts.Select(f => Fact(f, 28, 14, true))).Rise(2, still)),
    };
    private Flex Aside(double size, FrameworkElement rest) => Row(32, Caption(size, 0.6, stage.Across * 0.42).Bottom(), rest.Bottom().Grow()).Size(stage.Across);

    /// <summary>Мелко — о чём речь, крупно — ответ, под ним — подробность</summary>
    private Flex Caption(double size, double share, double? width = null) {
        var w = width ?? stage.Column;
        return Column(Of(8), card.Top == null ? null : Txt(card.Top, Of(16), Weight.Medium, Ink.Text2).Rise(0, still),
            card.Value is not { } v ? null : Rolling(() => Headline.Fit(v, size * k, w, stage.Down * share), v, false).Rise(1, still),
            card.Text == null ? null : Txt(card.Text, Of(18), color: Ink.Text2).Rise(2, still)).Size(w).Left();
    }
    /// <summary>Число набегает от нуля; место под ним сразу по итогу, поэтому вокруг ничего не двигается</summary>
    private FrameworkElement Rolling(Func<TextBlock> make, string text, bool bare) {
        var whole = make();
        if (still || Calm || !RecapCount.Counts(text, bare)) return whole;
        var now = make().Mute();
        now.Text = RecapCount.At(text, 0); now.TextWrapping = TextWrapping.NoWrap;
        Launch(async ct => {
            await Task.Delay(100, ct);
            var part = 0.0;
            await RecapMotion.Frames(d => { part = Math.Min(1, part + d / 1.1); now.Text = RecapCount.At(text, 1 - Math.Pow(1 - part, 3)); return part < 1; }, ct);
        });
        return Box(whole.Fade(0), now);
    }
    private Flex Fact(RecapCard.Fact f, double size, double name, bool counted = false) => Column(2, counted ? Rolling(() => Txt(f.Value, Of(size), Weight.Semi, digits: true), f.Value, true) : Txt(f.Value, Of(size), Weight.Semi), Txt(f.Name, Of(name), color: Ink.Text3));

    private Flex Bars() => Column(Of(16), card.Bars.Select((b, i) => {
        var share = Math.Clamp(b.Share, 0, 1);
        // Самая длинная — светлая, остальные тише
        var track = new Grid { Height = 5, CornerRadius = new(2.5), Background = Ink.Fill2, ColumnDefinitions = { new() { Width = new(share, GridUnitType.Star) }, new() { Width = new(1 - share, GridUnitType.Star) } } };
        track.Children.Add(Plate(null, share >= 1 ? Ink.Text1 : Ink.Text4, 2.5).Unroll(i, still));
        return Column(Of(7), Row(12, Txt(b.Name, Of(16), Weight.Medium).Grow(), Txt(b.Note, Of(16), Weight.Medium, Ink.Text2, 1)), track).Rise(i + 2, still);
    }));

    // Тайтлы

    private Flex Rows() => Column(Of(12), card.Items.Select((x, i) => Row(14, Picture(x.Poster, 60, radius: Metrics.Radius).Size(Of(60), Of(90)), Name(x).Grow()).Size(stage.Across).Rise(i + 2, still)));
    /// <summary>Низкое окно: время — справа от названия, иначе пять строк не встают</summary>
    private Flex Lines() => Column(Of(8), card.Items.Select((x, i) => Row(12, Picture(x.Poster, 32, radius: 4).Size(Of(32), Of(48)), Txt(x.Title, Of(15), Weight.Semi, lines: 2).Grow(), string.IsNullOrEmpty(x.Note) ? null : Txt(x.Note, Of(14), color: Ink.Text2, lines: 1)).Rise(i + 2, still)));
    private Flex Posters() {
        const double gap = Metrics.Gap * 1.6;
        var n = Math.Max(5, card.Items.Count);
        var w = Math.Floor(Math.Max(1, Math.Min(Math.Min((stage.Across - gap * (n - 1)) / n, stage.Down * 0.52 / 1.5), 220)) * k);
        return Row(gap, card.Items.Select((x, i) => Column(Of(10), Picture(x.Poster, w, radius: Metrics.Radius).Size(w, w * 1.5), Name(x)).Size(w).Top().Rise(i + 2, still)));
    }
    private Flex Name(RecapCard.Item x) => Column(3, Txt(x.Title, Of(16), Weight.Semi), string.IsNullOrEmpty(x.Note) ? null : Txt(x.Note, Of(14), color: Ink.Text2));

    // Финал

    private Flex Finale() {
        var (count, size) = (card.Items.Count, stage.Pick(48, 76));
        if (!stage.Wide) return Column(Of(22), Caption(size, 0.2), count == 0 ? null : Mosaic(stage.Across * (k == 1 ? 1 : k * 0.94)).Left(), Facts(18, 13).Size(stage.Across), finish().Rise(4, still));
        var gap = stage.Low ? 32 : 56;
        // Постеры — сколько позволит высота, но не больше половины ширины
        var side = count == 0 ? 0 : Math.Min(stage.Across * (stage.Low ? 0.4 : 0.48), stage.Down * 0.94 * (count == 5 ? 1.375 : count == 3 ? 1.015 : 0.667 * count));
        var left = Math.Min(stage.Across - side - (count == 0 ? 0 : gap), 900);
        return Row(gap, Column(Of(28), Caption(size, 0.4, left), Facts(20, 14), finish().Rise(4, still)).Size(left).Bottom(), count == 0 ? null : Mosaic(side).Bottom());
    }
    private Flex Facts(double size, double name) => Column(Of(size * 0.8), card.Facts.Chunk(2).Select(p => Row(Of(size), [.. p.Select(f => Fact(f, size, name).Top().Grow()), p.Length == 1 ? Spring() : null]))).Rise(3, still);
    private Flex Mosaic(double width) => RecapMosaic.Make(card.Items.Count, width, width / 44, (i, w) => Picture(card.Items[i].Poster, w, radius: Metrics.Radius).Size(w, w * 1.5)).Rise(2, still);
}

/// <summary>Главный постер крупно, остальные рядом по два: ни один не обрезан. Два и четыре — ровным рядом</summary>
static class RecapMosaic {
    public static Flex Make(int count, double width, double gap, Func<int, double, FrameworkElement> cell) {
        if (count is not (3 or 5)) { var w = Math.Min((width - gap * (count - 1)) / count, width * 0.6); return Row(gap, Enumerable.Range(0, count).Select(i => cell(i, w))); }
        // Высота большого — две малых и зазор между ними
        var pairs = count / 2;
        var s = (width - gap * (pairs + 2.0 / 3)) / (pairs + 2);
        return Row(gap, [cell(0, s * 2 + gap * 2 / 3).Top(), .. Enumerable.Range(0, pairs).Select(i => Column(gap, cell(i * 2 + 1, s), cell(i * 2 + 2, s)).Top())]);
    }
}

/// <summary>Сначала угадать: вопрос и варианты. После выбора видно, верно ли, и открывается сама карточка</summary>
sealed class RecapQuestion(RecapGuess guess, Func<int?> choice, RecapStage stage, double k, bool still, Action<int> pick) {
    public static readonly double[] Sizes = [1, 0.86, 0.72];
    public static string Verdict(bool right) => right ? L("Угадали") : L("А\u00A0вот и\u00A0нет");

    public FrameworkElement View() {
        var width = stage.Low ? stage.Across * 0.48 : stage.Column;
        TextBlock Line(string text) => Headline.Fit(text, (stage.Low ? 44 : stage.Pick(40, 64)) * k, width, stage.Down * (stage.Low ? 0.9 : 0.45)).Bottom();
        // Ответ встаёт на место вопроса: ничего не прыгает
        var head = Box(Line(guess.Question).Bind(t => t.Opacity = choice() == null ? 1 : 0), Live(() => choice() is { } n ? Line(Verdict(n == guess.Answer)) : null).Bottom()).Size(width).Left().Rise(0, still);
        var options = Column(10, guess.Options.Select((text, i) => Option(text, i).Rise(i + 1, still)));
        // Tab приводит к вариантам, дальше ходят и стрелками
        options.XYFocusKeyboardNavigation = XYFocusKeyboardNavigationMode.Enabled;
        return stage.Low ? Row(32, head.Bottom(), options.Bottom().Grow()).Size(stage.Across) : Column(Math.Round(28 * k), head, options.Size(Math.Min(stage.Across, 560)).Left());
    }
    private Press Option(string text, int n) {
        var (words, sign) = (Txt(text, Math.Round(17 * k), Weight.Semi), Sign(Ic.check, 18));
        return new Press(() => pick(n), Row(12, words.Grow(), sign).Mid()) { Label = text, Lit = Lit.Ring, Radius = 12, MinHeight = Math.Max(48, 58 * k), Padding = Pads(20, Math.Round(12 * k)) }.Bind(p => {
            var now = choice();
            bool? right = now == null ? null : n == guess.Answer;
            p.Busy = now != null;
            p.Fill = right == true ? Ink.Text1 : right == null ? Ink.Fill2 : Ink.Fill1;
            words.Foreground = sign.Color = right == true ? Ink.Night : right == null ? Ink.Text1 : Ink.Text3;
            sign.Icon = right == true ? Ic.check : Ic.close;
            sign.Visibility = right == true || now == n ? Visibility.Visible : Visibility.Collapsed;
        });
    }
}
