using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Foundation;
using Windows.System;

namespace DalyCinema.Ui;

/// <summary>О какой карточке речь: тайтл сервера или витрины</summary>
sealed record GlanceItem(TitleCard Card, DiscoverItem? Wide = null) {
    public PlayTarget? Target { get; init; }
    /// <summary>Карточка полки «Продолжить»: в меню — «Убрать из «Продолжить»»</summary>
    public ContinueItem? Continue { get; init; }
    /// <summary>«Убрать отсюда»: подборка, свой список</summary>
    public Action? Remove { get; init; }
}

/// <summary>Меню правой кнопки мыши и «Ещё»</summary>
static class GlanceMenu {
    public static void Show(FrameworkElement anchor, GlanceItem item, Point? at = null) { GlanceHover.Close(); Menu(anchor, Items(item), at); }
    public static IReadOnlyList<Item> Items(GlanceItem x) => x.Continue is { } c ? Resume(c) : x.Wide is { } d ? Wide(d, x.Target) : Title(x.Card, x.Target, x.Remove);

    private static Item[] Some(params IEnumerable<Item?> all) => [.. all.OfType<Item>()];
    public static Item PlayItem(string id, PlayTarget? target) => new(target == null ? L("Смотреть") : Format.Play(target), () => { if (target != null) App.Now.Model.Play(target); else App.Now.Model.Play(new PlaybackRequest(id)); }, Ic.play);
    public static Item InfoItem(TitleCard c) { var stack = Here<Stack>(); return new(L("Подробнее"), () => stack.Open(new Route.Title(c.Id, c)), Ic.info); }

    private static IReadOnlyList<Item> Resume(ContinueItem x) {
        var app = App.Now.Model;
        return Some(PlayItem(x.Title.Id, x.Target), Recall.Item(x.Target, x.Title.Title), InfoItem(x.Title),
            new(L("Отметить просмотренным"), () => app.Go(() => app.SetWatched(x.Title.Id, true, episodeId: x.Target.EpisodeId)), Ic.checkCircle),
            new(L("Убрать из «Продолжить»"), () => app.Go(() => app.HideFromContinue(x.Title.Id)), Ic.xCircle));
    }
    private static IReadOnlyList<Item> Title(TitleCard c, PlayTarget? target, Action? remove) {
        var app = App.Now.Model;
        var (listed, liked) = (app.InList(c), app.Liked(c.Id, c.Liked));
        return Some(PlayItem(c.Id, target), Recall.Item(target, c.Title), InfoItem(c),
            new(listed ? L("Убрать из списка") : L("В список"), () => app.Go(() => app.SetInList(c.Id, !listed)), listed ? Ic.minus : Ic.plus),
            new(liked ? L("Больше не нравится") : L("Нравится"), () => app.Go(() => app.ToggleLike(c, null, liked)), liked ? Ic.likeFill : Ic.like),
            new(c.Watched ? L("Снять отметку о просмотре") : L("Отметить просмотренным"), () => app.Go(() => app.SetWatched(c.Id, !c.Watched)), c.Watched ? Ic.checkCircleFill : Ic.checkCircle),
            new(L("В\u00A0подборку…"), () => CollectSheet.Open(c), Ic.addTo),
            new(L("Посоветовать другу…"), () => Friendly.Advise(c), Ic.send),
            remove == null ? null : new(L("Убрать из\u00A0подборки"), remove, Ic.minusCircle));
    }
    private static IReadOnlyList<Item> Wide(DiscoverItem d, PlayTarget? target) {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        var listed = app.InList(d);
        var waits = d.Premiere is { } p ? app.Waiting(app.TitleId(d), p) : (bool?)null;
        Item Reply(string text, string icon, AppModel.Answer a) => new(text, () => app.Go(() => app.Reply(d, a)), icon);
        return Some(d.Available && d.TitleId is { } id ? PlayItem(id, target) : app.Me?.CanFind == true ? new(L("Найти раздачу"), () => stack.Open(d, releases: true), Ic.search) : null,
            new(L("Подробнее"), () => stack.Open(d), Ic.info),
            new(listed ? L("Убрать из списка") : L("В список"), () => app.Go(() => app.ToggleList(d)), listed ? Ic.minus : Ic.plus),
            waits is not { } w ? null : new(w ? L("Не\u00A0сообщать о\u00A0выходе") : L("Сообщить, когда выйдет"), () => app.Go(() => app.ToggleWait(d)), w ? Ic.bellOff : Ic.bell),
            // Почему это здесь — в самом меню: подпись под карточкой осталась бы короткой и чистой
            Item.Line, d.Why is { } why ? new(why) { Head = true } : null,
            Reply(L("Больше такого"), Ic.like, AppModel.Answer.More), Reply(L("Меньше такого"), Ic.dislike, AppModel.Answer.Less), Reply(L("Не показывать"), Ic.eyeOff, AppModel.Answer.Hide));
    }
}

/// <summary>Курсор задержался — карточка разворачивается поверх экрана. В окне она одна; пальцу её не показываем: у него для этого меню</summary>
static class GlanceHover {
    private sealed record Card(FrameworkElement View, FrameworkElement Art, Func<GlanceItem> Item, Owner? Owner);
    private const double Gap = 12;
    private static Canvas? layer;
    private static bool active = true;
    /// <summary>Карточка, на которой курсор; развёрнутая; свёрнутая клавишей — пока с неё не уйдут, сама не откроется</summary>
    private static Card? over, shown, shut;
    private static Border? face;
    private static Owner? life;
    private static CancellationTokenSource? wait, bye;
    private static long scrolled = -1000;
    private static bool Scrolling => Environment.TickCount64 - scrolled < 200;

    public static void Attach(FrameworkElement card, FrameworkElement art, Func<GlanceItem> item) {
        var c = new Card(card, art, item, Owner.Now);
        static bool Mouse(PointerRoutedEventArgs e) => e.Pointer.PointerDeviceType == PointerDeviceType.Mouse;
        card.PointerEntered += (_, e) => { if (Mouse(e)) Enter(c); };
        card.PointerMoved += (_, e) => { if (Mouse(e)) Enter(c); };
        card.PointerExited += (_, _) => Leave(c);
        OnGone(() => { Leave(c); if (shown == c) Close(); });
        if (App.Now.Args["steps"] != null) { all.Add(c); OnGone(() => all.Remove(c)); }
    }
    /// <summary>Для проверок без мыши: развернуть карточку так же, как от задержавшегося курсора</summary>
    private static readonly List<Card> all = [];
    internal static async Task<Border> Try(string name) {
        if (all.Count == 0) throw new InvalidOperationException("нет карточек с предпросмотром");
        var c = all.FirstOrDefault(x => x.View.IsLoaded && x.Item().Card.Title.Contains(name, StringComparison.CurrentCultureIgnoreCase)) ?? throw new InvalidOperationException($"есть только: {string.Join(", ", all.Select(x => x.Item().Card.Title + (x.View.IsLoaded ? "" : " (off)")))}");
        c.View.StartBringIntoView(new() { AnimationDesired = false }); await Task.Delay(800);
        Close(); (active, shut) = (true, null); Enter(c); await Task.Delay(1800);
        return face ?? throw new InvalidOperationException("не развернулась");
    }
    private static async void Enter(Card c) {
        // Карточку под стоящий курсор подвинула прокрутка: человек её не выбирал
        if (over == c || shut == c || Scrolling || !active) return;
        shut = null; over = c;
        Stop(ref wait);
        if (shown == c) return;
        Watch();
        var ct = (wait = new()).Token;
        // Прокрутку тачпадом колесо мыши не выдаёт — выдаёт сама карточка, которая поехала
        Point? at = null;
        void Moved(FrameworkElement _, EffectiveViewportChangedEventArgs e) {
            var p = new Point(e.EffectiveViewport.X, e.EffectiveViewport.Y);
            if (at is { } was && Math.Abs(was.X - p.X) + Math.Abs(was.Y - p.Y) > 2) Rolled();
            at = p;
        }
        c.Art.EffectiveViewportChanged += Moved;
        try {
            await Task.Delay(600, ct);
            while (Scrolling) await Task.Delay(200, ct);
            Open(c);
            while (over == c || shown == c) await Task.Delay(400, ct);
        } catch (OperationCanceledException) { } finally { c.Art.EffectiveViewportChanged -= Moved; }
    }
    private static void Leave(Card c) {
        if (shut == c) shut = null;
        if (over != c) return;
        over = null;
        if (shown != c) Stop(ref wait);
    }
    private static void Stop(ref CancellationTokenSource? s) { s?.Cancel(); s = null; }
    private static void Rolled() { scrolled = Environment.TickCount64; Close(); }
    public static void Close() { Stop(ref wait); over = null; Hide(); }
    private static void Hide() {
        Stop(ref bye);
        shown = null;
        if (face is { } f) { face = null; layer!.Children.Remove(f); life?.Dispose(); life = null; }
    }
    /// <summary>Любая клавиша сворачивает; Esc на этом и останавливается</summary>
    public static bool Pressed(VirtualKey key) {
        var had = shown;
        if (had == null) { Stop(ref wait); return false; }
        Close();
        if (key != VirtualKey.Escape) return false;
        shut = had;
        return true;
    }

    /// <summary>Слой поверх окна: внутри полки развёрнутую карточку обрезала бы прокрутка</summary>
    private static void Watch() {
        if (layer != null || App.Now.Window.Content is not Grid root) return;
        root.Children.Insert(1, layer = new Canvas());
        layer.SizeChanged += (_, e) => { if (e.PreviousSize.Width > 0) Close(); };
        App.Now.Window.Activated += (_, e) => { active = e.WindowActivationState != WindowActivationState.Deactivated; if (!active) Close(); };
        root.AddHandler(UIElement.PointerWheelChangedEvent, new PointerEventHandler((_, _) => Rolled()), true);
        root.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, e) => {
            if (face != null && Within(face, e)) return;
            // Нажали раньше, чем развернулась: человек уже выбрал
            if (shown == null) Stop(ref wait); else Close();
        }), true);
        // Уходит ли курсор, решает место, а не события карточки: у развёрнутой под стоящим курсором их может и не быть
        root.AddHandler(UIElement.PointerMovedEvent, new PointerEventHandler((_, e) => { if (shown is { } s && face != null) { if (Within(face, e) || Within(s.Art, e)) Stop(ref bye); else Bye(); } }), true);
        root.PointerExited += (_, _) => { if (shown != null) Bye(); };
    }
    private static bool Within(FrameworkElement e, PointerRoutedEventArgs a) { var p = a.GetCurrentPoint(e).Position; return p.X >= 0 && p.Y >= 0 && p.X <= e.ActualWidth && p.Y <= e.ActualHeight; }
    /// <summary>Курсор переходит с карточки на развёрнутую: на миг он нигде</summary>
    private static async void Bye() {
        if (bye != null) return;
        var ct = (bye = new()).Token;
        try { await Task.Delay(120, ct); Hide(); } catch (OperationCanceledException) { }
    }

    private static void Open(Card c) {
        if (layer is not { ActualWidth: > 0 } room || !c.Art.IsLoaded || c.Owner?.Gone == true || c.Art.ActualWidth == 0 || App.Now.Sheets.Any || App.Now.Model.Player != null) return;
        Hide();
        shown = c;
        var r = c.Art.TransformToVisual(room).TransformBounds(new Rect(0, 0, c.Art.ActualWidth, c.Art.ActualHeight));
        var w = Math.Round(Math.Min(room.ActualWidth - Gap * 2, Math.Max(360, r.Width * 1.1)));
        life = new Owner(c.Owner);
        var plate = Plate(life.Do(() => Face(c, w)), Ink.Ink2, 10, line: Ink.Line).Size(w).FadeIn(180).FadeOut(120);
        // Без тени: ей нужен Translation, а с ним Windows рисует карточку на месте, но мышь сквозь неё попадает в экран под ней
        plate.IsHitTestVisible = false;
        plate.SizeChanged += (_, _) => {
            Canvas.SetLeft(plate, Math.Clamp(r.X + r.Width / 2 - w / 2, Gap, Math.Max(Gap, room.ActualWidth - Gap - w)));
            Canvas.SetTop(plate, Math.Clamp(r.Y + r.Height / 2 - plate.ActualHeight / 2, Metrics.Cap, Math.Max(Metrics.Cap, room.ActualHeight - Gap - plate.ActualHeight)));
        };
        if (!Calm) plate.Loaded += (_, _) => {
            var v = ElementCompositionPreview.GetElementVisual(plate);
            v.CenterPoint = new((float)w / 2, (float)plate.ActualHeight / 2, 0);
            var grow = v.Compositor.CreateVector3KeyFrameAnimation();
            grow.InsertKeyFrame(0, new(0.94f, 0.94f, 1)); grow.InsertKeyFrame(1, new(1)); grow.Duration = TimeSpan.FromMilliseconds(180);
            v.StartAnimation("Scale", grow);
        };
        room.Children.Add(face = plate);
        // Развернулась под самым нажатием: оно предназначалось карточке, а не кнопке «Смотреть»
        life.Do(() => Launch(async ct => { await Task.Delay(260, ct); plate.IsHitTestVisible = true; }));
    }

    private static UIElement Face(Card c, double w) {
        var (app, stack, item) = (App.Now.Model, Here<Stack>(), c.Item());
        var (d, card) = (item.Wide, item.Card);
        var glance = new State<Glance?>();
        var busy = new State<bool>();
        string? Id() => d != null ? app.TitleId(d) : card.Id;
        PlayTarget? Target() => glance.Value?.Target ?? item.Target;
        bool Listed() => d != null ? app.InList(d) : app.InList(card);
        bool Liked() => app.Liked(Id(), glance.Value?.Card.Liked ?? card.Liked);
        // Старый сервер не ответит — останется то, что известно и без него
        Launch(async ct => { if (Quiet(Id) is { Length: > 0 } id && app.Api is { } api) try { var g = await api.Get<Glance>($"/api/titles/{id}/glance", ct: ct); if (!ct.IsCancellationRequested) glance.Value = g; } catch (ApiError) { } });

        // Нажатие мышью не забирает фокус: карточка исчезнет, и он упал бы неизвестно куда
        static Press Loose(Press p) { p.AllowFocusOnInteraction = false; p.IsTabStop = false; return p; }
        void Info() { Close(); if (d != null) stack.Open(d); else stack.Open(new Route.Title(card.Id, card)); }
        Press Act(Func<string> icon, Func<string> label, Func<bool>? on, Func<Task> run) => Loose(SignButton(icon, label, () => { busy.Value = true; app.Go(async () => { try { await run(); } finally { busy.Value = false; } }); }, on, 18).Bind(p => p.Busy = busy.Value));
        UIElement? Main() {
            // Пока сервер не ответил, судим по карточке
            if ((glance.Value is { } g ? g.Target != null : d?.Available ?? true) && Id() is { } id) {
                var t = Target();
                return Loose(PlayButton(t == null ? L("Смотреть") : Format.Play(t), () => { Close(); if (t != null) app.Play(t); else app.Play(new PlaybackRequest(id)); }, Ic.play, compact: true));
            }
            return d != null && app.Me?.CanFind == true ? Loose(GhostButton(L("Найти раздачу"), () => { Close(); stack.Open(d, releases: true); }, Ic.search, compact: true)) : null;
        }

        var art = Box(Picture(card.Backdrop ?? card.Poster, w), Live(() => glance.Value?.Trailer is { } t && !Calm ? Trailers.View(t.Url) : null),
            Column(10, card.Logo == null ? null : TitleHeading(card, 20, w * 0.55, 56), Live(() => Target() is { PositionMs: > 0 } t ? ProgressLine(t.Progress) : null)).Bottom().Margin(12, 12, 12, 12)).Size(w - 2, Math.Round(w * 9 / 16));
        Press more = null!;
        more = Loose(SignButton(Ic.more, L("Ещё"), () => {
            // Меню живёт у самой карточки: развёрнутая под ним свернулась бы вместе с ним
            var at = more.TransformToVisual(c.View).TransformPoint(new Point(0, more.ActualHeight));
            var full = Quiet(Target) is { } t ? item with { Target = t } : item;
            c.Owner!.Do(() => GlanceMenu.Show(c.View, full, at));
        }, 18));
        return Column(0, Loose(new Press(Info, art) { Label = card.Title, Lit = Lit.None, Radius = 0 }), Column(12,
            Row(4, Live(Main).Grow(), Act(() => Listed() ? Ic.check : Ic.plus, () => Listed() ? L("Убрать из списка") : L("В список"), null, () => d != null ? app.ToggleList(d) : app.SetInList(card.Id, !Quiet(Listed))),
                Act(() => Liked() ? Ic.likeFill : Ic.like, () => Liked() ? L("Больше не нравится") : L("Нравится"), Liked, () => app.ToggleLike(card, d, Quiet(Liked))), more),
            Live(() => {
                var full = glance.Value?.Card ?? card;
                return Column(8, card.Logo != null ? null : Txt(full.Title, 18, Weight.Semi, lines: 2), MetaLine(full, 1),
                    Target() is { PositionMs: > 0 } t ? Txt(Format.Join(" · ", Format.Place(t), Format.Left(t.LeftMs))!.Sentence(), 14, color: Ink.Text2, lines: 1) : null,
                    full.Overview is { } o ? Txt(o, 13, color: Ink.Text3, lines: 3, line: 1.4) : null);
            }),
            Loose(TextButton(L("Подробнее"), Info)).Also(p => p.Label = L("Подробнее")).Also(p => ((Flex)p.Content).Children.Add(Sign(Ic.right, 12).Mid()))).Margin(16, 14, 16, 8));
    }
}
