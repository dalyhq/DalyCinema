using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Hosting;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Foundation;
using Windows.System;

namespace DalyCinema.Ui;

/// <summary>
/// «Итоги года» карточками во всё окно. Листаются сами, нажатием (слева — назад), стрелками ← и →; держать или пробел — пауза, Esc — закрыть
/// </summary>
static class RecapScreen {
    public static void Open(RecapAsk ask) => People.Apart(() => { App.Now.Sheets.Open(s => new RecapTelling(ask, s).View); });
}

sealed class RecapTelling {
    /// <summary>Столько карточка на экране, если её не держат, секунд</summary>
    private const double Pace = 7;
    private static AppModel app => App.Now.Model;

    private readonly Sheet sheet;
    private readonly Loader<Recap> loader;
    private readonly State<RecapStory?> story = new();
    private readonly State<RecapStage?> stage = new();
    private readonly State<bool> stopped, touching = new();
    /// <summary>Без анимаций и с чтением с экрана листает только сам человек</summary>
    private readonly bool manual = Calm || AutomationPeer.ListenerExists(AutomationEvents.LiveRegionChanged);
    private readonly Grid place = new();
    private readonly Canvas under = new() { IsHitTestVisible = false };
    private readonly List<ScaleTransform> strips = [];
    /// <summary>Сколько прошло у карточки, 0…1. Не State: полоска двигается каждый кадр, и строить заново тут нечего</summary>
    private double part;
    private (int, bool)? shown;
    private Task<byte[]?>? picture;
    /// <summary>Держит картинки следующей карточки в памяти, пока до них не дошло</summary>
    private readonly List<BitmapImage> warm = [];
    /// <summary>Фокус живёт здесь, а не на кнопках: тогда пробел — пауза</summary>
    public UserControl View { get; } = new() { IsTabStop = true, UseSystemFocusVisuals = false, HorizontalContentAlignment = HorizontalAlignment.Stretch, VerticalContentAlignment = VerticalAlignment.Stretch };

    private RecapStory? Now => story.Value;
    private bool Asked => Now?.Guess != null;

    public RecapTelling(RecapAsk ask, Sheet sheet) {
        this.sheet = sheet;
        stopped = new(ask.Hold);
        loader = Loader.Of(async (api, ct) => {
            // Итогов за этот год нет — это не сбой, повторять незачем
            try { return await api.Get<Recap>($"/api/recap/{ask.Year}", [("tz", Zone)], ct: ct); } catch (ApiError e) when (e.IsNotFound) { return new Recap(ask.Year, ""); }
        });
        Effect(() => loader.Value, r => { if (r != null && Now == null) story.Value = RecapStory.Of(r.Cards, ask.Card); });
        Build();
        Effect(() => (Now?.At, Asked, stage.Value), _ => Page());
        Effect(() => Now?.Last == true, last => {
            if (!last) return;
            app.Go(() => app.SeenRecap(ask.Year));
            // Рисуется заранее: к нажатию картинка обычно уже есть
            if (loader.Value?.Finale is { } card) picture ??= RecapPicture.Make(card, under);
        });
        Launch(() => (Now?.At, Asked, Going: Now != null && !manual && !stopped.Value && !touching.Value && !Asked && App.Now.Window.Front), async (k, ct) => {
            if (!k.Going) return;
            await RecapMotion.Frames(d => { part = Math.Min(1, part + d / Pace); Paint(); return part < 1; }, ct);
            Next();
        });
        // Верно ли — видно сразу, сам ответ — чуть погодя
        Launch(() => (Now?.At, Asked, Now?.Choice), async (k, ct) => { if (!k.Asked || k.Choice == null) return; await Task.Delay(manual ? 3000 : 1500, ct); Next(); });
        Launch(() => Now?.At, (_, ct) => Warm(ct));
    }
    /// <summary>Сервер знает пояса по именам IANA, а у Windows они свои</summary>
    private static string Zone => TimeZoneInfo.Local is { HasIanaId: false } z && TimeZoneInfo.TryConvertWindowsIdToIanaId(z.Id, out var id) ? id : TimeZoneInfo.Local.Id;

    /// <summary>Следующая карточка должна открыться уже с картинками</summary>
    private async Task Warm(CancellationToken ct) {
        if (Now is not { Last: false } s || app.Api is not { } api) return;
        var c = s.Cards[s.At + 1];
        IEnumerable<(string? path, double wide)> all = [(c.Art, stage.Value?.Width ?? 1280), .. c.Items.Select(x => (x.Poster, 200.0))];
        var got = await Task.WhenAll(all.Select(x => x.path != null && api.Image(x.path, Pictures.Step(x.wide * Dots)) is { } url ? Pictures.Get(url, ct) : Task.FromResult<BitmapImage?>(null)));
        warm.Clear();
        warm.AddRange(got.OfType<BitmapImage>());
    }

    private void Turn(RecapStory? next) { if (next == null) return; part = 0; story.Value = next; }
    private void Next() => Turn(Now?.Next());
    private void Back() => Turn(Now?.Back());

    // Окно

    private void Build() {
        // Кадр ответа на вопрос отвечает раньше самого ответа
        var art = Live(() => (Art: Asked ? null : Now?.Card.Art, Wide: stage.Value?.Wide ?? true, Low: stage.Value?.Low ?? false), k => k.Art == null ? null : Box(
            Picture(k.Art, stage.Value?.Width ?? 1280, symbol: false, fill: Ink.Night), Scrim(k.Wide), Plate(null, Ink.Of(Ink.Black(k.Low ? 0.45 : 0.18))),
            // Полоски и крестик видны и на светлом небе
            Scrim(false).Size(height: 180).Top().Fade(0.6).Also(g => g.RenderTransform = new ScaleTransform { ScaleY = -1, CenterY = 90 })).FadeIn(300).FadeOut(300));
        var touch = Box(art, place);
        touch.Background = Ink.Night;
        Touch(touch);
        // Новая карточка читается сама: место одно, меняются слова
        var words = Txt("", 12, lines: 1).Fade(0).Size(1, 1).Left().Top();
        words.IsHitTestVisible = false;
        AutomationProperties.SetLiveSetting(words, AutomationLiveSetting.Polite);
        Effect(() => {
            words.Text = Now is not { } s ? "" : s.Guess is { } g ? s.Choice is { } n ? RecapQuestion.Verdict(n == g.Answer) : g.Question : Format.Join(". ", s.Card.Top, s.Card.Value, s.Card.Text) ?? "";
            if (words.Text.Length > 0 && AutomationPeer.ListenerExists(AutomationEvents.LiveRegionChanged)) FrameworkElementAutomationPeer.CreatePeerForElement(words)?.RaiseAutomationEvent(AutomationEvents.LiveRegionChanged);
        });
        var bar = Column(6, Live(() => Now?.Cards.Count ?? 0, Strips), SignButton(Ic.close, L("Закрыть"), sheet.Close).Right().Margin(right: -10)).Top();
        View.Content = Box(under, touch, words,
            Live(() => Now != null, on => on ? null : Loadable(loader, _ => MessageView(Ic.films, L("Итоги года"), L("За\u00A0этот год рассказывать пока не\u00A0о\u00A0чем."))).Center().Mid()),
            Live(() => Now != null, on => on ? Box(Arrow(Ic.left, L("Назад"), Back).Left().ShowIf(() => Now?.At > 0), Arrow(Ic.right, L("Дальше"), Next).Right().ShowIf(() => Now?.Last == false)) : null),
            bar.Bind(c => { var p = stage.Value?.Pad ?? 20; c.Margin = new(p, RecapStage.Top, p, 0); }));
        AutomationProperties.SetName(View, L("Итоги года")); AutomationProperties.SetIsDialog(View, true);
        View.SizeChanged += (_, e) => stage.Value = new(e.NewSize.Width, e.NewSize.Height);
        View.Loaded += (_, _) => View.Focus(FocusState.Programmatic);
        View.PreviewKeyDown += (_, e) => e.Handled = Pressed(e.Key);
    }
    /// <summary>Мышь по стрелке фокуса не забирает: пробел остаётся паузой</summary>
    private static Press Arrow(string icon, string label, Action run) => SignButton(icon, label, run, 20, 44, Ink.Text2).Also(p => { p.Height = 88; p.Radius = 10; p.AllowFocusOnInteraction = false; });

    /// <summary>Полоски карточек вверху: прошедшие полные, у нынешней идёт время</summary>
    private UIElement? Strips(int count) {
        strips.Clear();
        if (count == 0) return null;
        var row = Row(4, Enumerable.Range(0, count).Select(_ => {
            var k = new ScaleTransform { ScaleX = 0 };
            strips.Add(k);
            return Box(Plate(null, Ink.Of(Ink.White(0.24)), 1.5), Plate(null, Ink.Amber, 1.5).Also(p => p.RenderTransform = k)).Size(height: 3).Grow();
        }));
        row.IsHitTestVisible = false;
        Effect(() => { _ = (Now, Asked); Paint(); });
        return row;
    }
    private void Paint() { if (story.Value is not { } s) return; for (var i = 0; i < strips.Count; i++) strips[i].ScaleX = i < s.At || i == s.At && manual && s.Guess == null ? 1 : i == s.At ? part : 0; }

    /// <summary>Нажатие листает: слева — назад, иначе — дальше. Держат — время стоит. Кнопки свои нажатия забирают сами</summary>
    private void Touch(Grid g) {
        Point from = default; long since = 0;
        g.PointerPressed += (_, e) => {
            var p = e.GetCurrentPoint(g);
            if (Now == null || !p.Properties.IsLeftButtonPressed) return;
            (from, since) = (p.Position, Environment.TickCount64);
            touching.Value = g.CapturePointer(e.Pointer);
            View.Focus(FocusState.Programmatic);
        };
        g.PointerReleased += (_, e) => {
            if (!touching.Value) return;
            touching.Value = false;
            g.ReleasePointerCapture(e.Pointer);
            var to = e.GetCurrentPoint(g).Position;
            var (dx, dy) = (to.X - from.X, to.Y - from.Y);
            if (Math.Abs(dx) > 50 && Math.Abs(dx) > Math.Abs(dy)) { if (dx < 0) Next(); else Back(); }
            else if (Environment.TickCount64 - since < 350 && Math.Abs(dx) < 12 && Math.Abs(dy) < 12) { if (from.X < g.ActualWidth / 3) Back(); else Next(); }
        };
        g.PointerCanceled += (_, _) => touching.Value = false;
        g.PointerCaptureLost += (_, _) => touching.Value = false;
    }
    private bool Pressed(VirtualKey key) {
        if (Now == null) return false;
        var here = ReferenceEquals(Focused, View);
        switch (key) {
            case VirtualKey.Left: Back(); return true;
            case VirtualKey.Right: Next(); return true;
            case VirtualKey.Space when here: stopped.Value = !stopped.Value; return true;
            case VirtualKey.Enter when here: Next(); return true;
            // С рассказа вниз — к вариантам ответа или к кнопкам последней карточки
            case VirtualKey.Down when here && FocusManager.FindFirstFocusableElement(place) is Control c: c.Focus(FocusState.Keyboard); return true;
            default: return false;
        }
    }
    private object? Focused => View.XamlRoot is { } root ? FocusManager.GetFocusedElement(root) : null;

    // Карточка

    private void Page() {
        // Уходящее уносит фокус с собой, а с ним и клавиши
        if (Focused is null || Focused is DependencyObject f && Sheets.Inside(f, place)) View.Focus(FocusState.Programmatic);
        var still = Now is { } n && shown == (n.At, Asked);
        // Окно растягивают: прежняя карточка уходит сразу, иначе слова двоились бы
        if (still) foreach (var x in place.Children) ElementCompositionPreview.SetImplicitHideAnimation(x, null);
        place.Children.Clear();
        if (Now is not { } s || stage.Value is not { Across: > 0, Down: > 0 } room) return;
        shown = (s.At, Asked);
        place.Margin = new(room.Pad, RecapStage.Under, room.Pad, room.Bottom);
        if (s.Guess is { } g) Fit(room, RecapQuestion.Sizes, k => new RecapQuestion(g, () => Now?.Choice, room, k, still, i => { if (Now is { } x) story.Value = x.Pick(i); }).View());
        else Fit(room, RecapPage.Sizes, k => new RecapPage(s.Card, room, k, still, Finish).View());
    }
    /// <summary>Первый размер, которому хватает высоты. Меряется уже в окне: вне его у кнопок нет вида, а значит, и размера</summary>
    private void Fit(RecapStage room, double[] sizes, Func<double, FrameworkElement> make) {
        foreach (var k in sizes) {
            var o = new Owner(Owner.Now);
            var e = o.Do(() => make(k)).Left().Bottom();
            place.Children.Add(e);
            e.Measure(new(room.Across, double.PositiveInfinity));
            var over = e.DesiredSize.Height - room.Down;
            if (over > 0.5 && k != sizes[^1]) { place.Children.Remove(e); o.Dispose(); continue; }
            // Мельче некуда: лишнее уходит вверх, а кнопки внизу остаются
            if (over > 0) e.Margin = new(0, -over, 0, 0);
            e.FadeOut(160);
            return;
        }
    }

    /// <summary>Чем закончить: забрать картинку и пойти выбирать кино</summary>
    private Wrap Finish() {
        var (saving, copying, season) = (new Turn(), new Turn(), loader.Value?.Season);
        async Task With(string failed, Func<RecapCard, byte[], Task<string?>> work) {
            if (loader.Value?.Finale is not { } card) return;
            // Не вышло нарисовать заранее — пробуем ещё раз
            var png = await (picture ??= RecapPicture.Make(card, under)) ?? await (picture = RecapPicture.Make(card, under));
            if ((png == null ? failed : await work(card, png)) is { } said) app.Say(said);
        }
        return Wrapped(10, 10,
            PlayButton(L("Сохранить картинку"), () => saving.Go(() => With(L("Не удалось сохранить файл"), async (c, png) => await RecapPicture.Save(c, png) switch { true => L("Сохранено"), false => L("Не удалось сохранить файл"), _ => null })), Ic.download).Wait(() => saving.Busy),
            GhostButton(L("Скопировать"), () => copying.Go(() => With(L("Не удалось скопировать"), async (_, png) => await RecapPicture.Copy(png) ? L("Картинка скопирована") : L("Не удалось скопировать"))), Ic.copy).Wait(() => copying.Busy),
            season == null ? null : GhostButton(season, () => { sheet.Close(); app.Jump = new Route.Explore("season", season, Scope.All); }));
    }
}
