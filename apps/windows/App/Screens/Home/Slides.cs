using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;

namespace DalyCinema.Ui;

/// <summary>Большой кадр сверху: витрина главной, сага, страница тайтла</summary>
static class Slides {
    /// <summary>
    /// Кадр во всю ширину с названием поверх: витрина, франшиза, страница тайтла. `content` — под названием.
    /// Не помещается — растёт кадр, а под шапку текст не заезжает. `size` — кегль названия, `inner` — не шире этого
    /// </summary>
    public static UIElement Hero(TitleCard card, Func<double> height, UIElement content, double size = 60, double inner = 640) {
        var space = Here<Space>();
        // Кадр обрезан с боков, а размер ему нужен по высоте. Окно ещё могут развернуть: мельче обычного не просим
        var picture = Picture(card.Backdrop ?? card.Poster, Quiet(() => Math.Max(1280, Math.Max(space.Width, height() * 16 / 9))), false, Ink.Night);
        // Кнопки шапки читаются и на светлом кадре
        var shade = new Border { Height = 140, VerticalAlignment = VerticalAlignment.Top, IsHitTestVisible = false, Background = new LinearGradientBrush { StartPoint = new(0, 0), EndPoint = new(0, 1), GradientStops = { new() { Color = Ink.Black(0.55) }, new() { Color = Ink.Black(0), Offset = 1 } } } };
        var title = Live(() => (space.Compact, low: height() < 460, wide: space.Compact ? Math.Round(space.Width / 40) * 40 : 0), k =>
            TitleHeading(card, k.Compact || k.low ? Math.Min(size, 38) : size, k.Compact ? k.wide * 0.68 : k.low ? 320 : 480, k.Compact ? 96 : k.low ? 84 : 150));
        return Box(picture, Live(() => (space.Compact, space.Width < 1040), k => Scrim(side: !k.Compact, close: k.Item2)), shade, Column(12, title, content).Max(inner).Left().Bottom().Bind(c => { c.Margin = new(space.Pad, Metrics.Top + 8, space.Pad, 12); }))
            .Bind(g => g.MinHeight = height());
    }

    /// <summary>Витрина: листается стрелками, пальцем и сама, пока её не тронули и на неё смотрят</summary>
    public static UIElement Billboard(IReadOnlyList<Slide> slides) {
        var (app, space, place) = (App.Now.Model, Here<Space>(), Here<Place>());
        var at = new State<int>();
        var (picked, held, seen) = (new State<bool>(), new State<bool>(), new State<bool>(true));
        double Height() => space.Compact ? Math.Min(space.Height * 0.66, space.Width * 1.5) : Math.Min(space.Height, Math.Max(460, space.Height * 0.74));
        void Go(int n) => at.Value = (n + slides.Count) % slides.Count;
        void Pick(int way) { picked.Value = true; Go(at.Value + way); }

        // Кадров до шести: все сразу, чтобы следующий не мигнул чёрным
        var all = Box(slides.Select((s, i) => Hero(s.Card, Height, Column(12, SlideText(s), SlideActions(s).Bind(a => a.Margin = new(0, 8, 0, space.Compact && slides.Count > 1 ? 24 : 0)))).FadeIn(500).FadeOut(500).ShowIf(() => at.Value == i)));
        Launch(() => (at.Value, slides.Count > 1 && !picked.Value && !held.Value && seen.Value && !Calm && place.Shown && app.Player == null && App.Now.Window.Front), async (k, ct) => {
            if (!k.Item2) return;
            await Task.Delay(9000, ct);
            Go(k.Value + 1);
        });
        Press Arrow(string icon, string label, int way) => SignButton(icon, label, () => Pick(way), 18, 44, Ink.Text2);
        var g = Box(all, slides.Count < 2 ? null : Live(() => space.Compact ? Dots(slides.Count, () => at.Value).Center().Bottom().Margin(bottom: 8)
            : Row(4, Arrow(Ic.left, L("Предыдущий кадр"), -1), Dots(slides.Count, () => at.Value), Arrow(Ic.right, L("Следующий кадр"), 1)).Right().Bottom().Margin(right: space.Pad, bottom: 13)));
        // Фокус внутри кадра: уехавший кадр унёс бы его с собой
        g.GotFocus += (_, _) => held.Value = true;
        g.LostFocus += (_, _) => held.Value = false;
        g.EffectiveViewportChanged += (_, e) => { var v = e.EffectiveViewport; if (v.Height > 0 && g.ActualHeight > 0) seen.Value = Math.Min(v.Bottom, g.ActualHeight) - Math.Max(v.Top, 0) > g.ActualHeight / 2; };
        if (slides.Count > 1) {
            g.ManipulationMode = ManipulationModes.TranslateX | ManipulationModes.System;
            g.ManipulationCompleted += (_, e) => { if (Math.Abs(e.Cumulative.Translation.X) > 60) Pick(e.Cumulative.Translation.X < 0 ? 1 : -1); };
        }
        return g;
    }
    private static Flex Dots(int count, Func<int> now) => Row(7, Enumerable.Range(0, count).Select(i => Plate(null, null, 3).Size(6, 6).Bind(d => { var on = now() == i; d.Width = on ? 16 : 6; d.Background = Ink.Of(Ink.White(on ? 0.9 : 0.3)); }))).Mute();

    /// <summary>Под названием: почему это здесь, сведения и сколько осталось</summary>
    public static Flex SlideText(Slide slide) {
        var c = slide.Card;
        return Column(12, c.Reason is { } why ? Txt(why, 16, lines: 2) : slide is Slide.Wide && c.Overview is { } about ? Txt(about, 15, color: Ink.Text2, lines: 2, line: 1.45) : null, MetaLine(c),
            slide is Slide.Mine { Spot.Target: { State: PlayState.Resume } t } ? Row(12, ProgressLine(t.Progress).Size(120, 3), Txt(Format.Left(t.LeftMs), 13, color: Ink.Text2, lines: 1)) : null);
    }

    /// <summary>Кнопки кадра: одно главное действие, остальные тихие. В узком окне главная во всю ширину, рядом только значки</summary>
    public static Grid SlideActions(Slide slide, params UIElement?[] more) {
        var (app, stack, space) = (App.Now.Model, Here<Stack>(), Here<Space>());
        var busy = new State<bool>();
        bool Listed() => slide is Slide.Wide w ? app.InList(w.Item) : app.InList(slide.Card);
        void Info() { if (slide is Slide.Wide w) stack.Open(w.Item); else stack.Open(new Route.Title(slide.Card.Id, slide.Card)); }
        (string text, string icon, Action run)? main = slide switch {
            Slide.Mine m => (Format.Play(m.Spot.Target), Ic.play, () => app.Play(m.Spot.Target)),
            Slide.Wide { Item: { Available: true, TitleId: { } id } } => (L("Смотреть"), Ic.play, () => app.Play(new PlaybackRequest(id))),
            Slide.Wide w when app.Me?.CanFind == true => (L("Найти раздачу"), Ic.search, () => stack.Open(w.Item, releases: true)),
            _ => null,
        };
        var (text, icon, run) = main ?? (L("Подробнее"), Ic.info, Info);
        // Тайтл из витрины сначала заводится, это несколько секунд
        var list = SignButton(() => Listed() ? Ic.check : Ic.plus, () => Listed() ? L("В списке") : L("В список"), () => {
            var on = !Listed();
            busy.Value = true;
            app.Go(async () => { try { if (slide is Slide.Wide w) await app.ToggleList(w.Item); else await app.SetInList(slide.Card.Id, on); } finally { busy.Value = false; } });
        }, null, 20, 46, Ink.Fill2).Wait(() => busy.Value);
        var (play, about, sign) = (PlayButton(text, run, icon), main == null ? null : GhostButton(L("Подробнее"), Info, Ic.info), main == null ? null : SignButton(Ic.info, L("Подробнее"), Info, 20, 46, fill: Ink.Fill2));
        about?.ShowIf(() => !space.Compact); sign?.ShowIf(() => space.Compact);
        play.Bind(p => { p.Grow(space.Compact ? 1 : 0); p.HorizontalAlignment = space.Compact ? HorizontalAlignment.Stretch : HorizontalAlignment.Left; });
        return Box(Row(10, [play, about, sign, list, .. more]).Bind(r => { r.HorizontalAlignment = space.Compact ? HorizontalAlignment.Stretch : HorizontalAlignment.Left; r.InvalidateMeasure(); }));
    }
}
