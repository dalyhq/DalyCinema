using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Storage.Pickers;

namespace DalyCinema.Ui;

static class StickerFace {
    /// <summary>`side` — точек по большей стороне: по ней разбираются кадры</summary>
    public static FrameworkElement Make(Sticker s, Api api, bool small = false) {
        if (s.ImageUrl == null) return new Viewbox { Child = Txt(s.Id, 48, lines: 1), Stretch = Stretch.Uniform }.Mute();
        var image = new Image { Stretch = Stretch.Uniform };
        Launch(async ct => { if (await StickerStore.Data(s, api, small) is { } data && !ct.IsCancellationRequested) await StickerStore.Show(image, data, small ? 160 : 512, ct); });
        return image.Mute();
    }
}

/// <summary>Стикеры на кадре. Пока один из них в руке, слой ловит нажатия: куда ткнули, туда у всех и прилетит</summary>
sealed partial class StickerLayer : UserControl {
    private readonly PlayerModel p;
    private readonly Together t;
    private readonly State<(double width, double height)> size = new();
    private readonly Canvas wall = new() { IsHitTestVisible = false };
    private readonly Dictionary<string, Owner> stuck = [];
    private readonly Dictionary<string, UIElement> views = [];
    private Core.Picture.Box Place => Core.Picture.Place(size.Value.width, size.Value.height, p.Aspect, p.Filled);

    public StickerLayer(PlayerModel player, Together together) {
        (p, t) = (player, together);
        IsTabStop = false;
        SizeChanged += (_, e) => { size.Value = (e.NewSize.Width, e.NewSize.Height); Clip = new RectangleGeometry { Rect = new(0, 0, e.NewSize.Width, e.NewSize.Height) }; };
        var outer = Owner.Now;
        Effect(() => {
            var now = t.Stuck.ToList();
            foreach (var id in stuck.Keys.Where(k => now.All(s => s.Id != k)).ToList()) { stuck[id].Dispose(); wall.Children.Remove(views[id]); stuck.Remove(id); views.Remove(id); }
            foreach (var s in now) if (!stuck.ContainsKey(s.Id)) {
                var o = new Owner(outer);
                stuck[s.Id] = o;
                wall.Children.Add(views[s.Id] = o.Do(() => View(s)));
                if (Remembered.Loud.On) _ = StickerStore.Play(s.Sticker.SoundUrl, p.Volume, p.Api);
            }
        });
        Content = Box(wall, Live(() => t.Hand, s => s == null ? null : Aim(s)));
    }

    /// <summary>Имя — под последним стикером каждого: рядом они бы слиплись</summary>
    private FrameworkElement View(StickerThrow s) {
        var face = StickerFace.Make(s.Sticker, p.Api);
        (face.RenderTransformOrigin, face.RenderTransform) = (new(0.5, 0.5), new RotateTransform { Angle = s.Tilt });
        var name = PlayerScreen.Over(Txt(s.Name, 12, Weight.Medium, lines: 1), 0.55, 6, Pads(6, 1)).Center().Top().ShowIf(() => t.Stuck.LastOrDefault(x => x.By == s.By)?.Id == s.Id);
        // Имя шире маленького стикера: холст его не обрежет
        var box = new Canvas { Children = { face, name } };
        name.SizeChanged += (_, _) => Lay();
        void Lay() {
            var b = Quiet(() => Place);
            var (w, h) = (s.Size * b.Width, s.Size * b.Width / s.Sticker.Aspect);
            face.Size(w, h);
            Canvas.SetLeft(box, b.X + s.X * b.Width - w / 2); Canvas.SetTop(box, b.Y + s.Y * b.Height - h / 2);
            Canvas.SetLeft(name, (w - name.ActualWidth) / 2); Canvas.SetTop(name, h + 2);
        }
        Effect(() => Place, _ => Lay());
        return box.FadeIn(140).FadeOut(160);
    }

    /// <summary>Стикер едет за курсором и клеится там, где нажали; с клавиатуры — посередине</summary>
    private UIElement Aim(Sticker s) {
        var at = new State<Windows.Foundation.Point?>();
        Windows.Foundation.Point? down = null;
        var ghost = StickerFace.Make(s, p.Api).Fade(0.7);
        var air = new Canvas { IsHitTestVisible = false, Children = { ghost } };
        ghost.Bind(g => {
            var b = Place;
            var (w, h) = (t.HandSize * b.Width, t.HandSize * b.Width / s.Aspect);
            g.Size(w, h);
            var here = at.Value is { } c && Core.Picture.Hit(c.X, c.Y, b) != null ? at.Value : null;
            g.Visibility = here == null ? Visibility.Collapsed : Visibility.Visible;
            if (here is { } x) { Canvas.SetLeft(g, x.X - w / 2); Canvas.SetTop(g, x.Y - h / 2); }
        });
        var catcher = new Press(() => {
            var where = down is { } d ? Core.Picture.Hit(d.X, d.Y, Quiet(() => Place)) : new Core.Picture.Point(0.5, 0.5);
            down = null;
            if (where is { } x) t.Hurl(x.X, x.Y);
        }) { Lit = Lit.None, Radius = 0, Label = L("Приклеить посередине: %@", s.Name) };
        catcher.AddHandler(PointerPressedEvent, new PointerEventHandler((_, e) => down = e.GetCurrentPoint(this).Position), true);
        catcher.AddHandler(PointerCanceledEvent, new PointerEventHandler((_, _) => down = null), true);
        catcher.PointerMoved += (_, e) => at.Value = e.Pointer.PointerDeviceType == Microsoft.UI.Input.PointerDeviceType.Touch ? null : e.GetCurrentPoint(this).Position;
        catcher.PointerExited += (_, _) => at.Value = null;
        return Box(catcher, air);
    }
}

/// <summary>Чем кидаться: свои мемы и мемы друзей, примерка, эмодзи, гифки. Выбрать и ткнуть в кадр</summary>
sealed class StickerTray {
    private static readonly Sticker plus = new("+", "");
    private readonly Together t;
    private readonly AppModel app = App.Now.Model;
    private readonly LiveList<Sticker> own = new();
    private readonly State<bool> busy = new();
    private readonly State<string?> trouble = new();
    private readonly GifSearch gifs = new();
    private readonly State<SoundCut?> cut = new();

    public static FrameworkElement Make(Together t) => new StickerTray(t).View();
    private StickerTray(Together t) => this.t = t;

    private FrameworkElement View() {
        Launch(ct => gifs.Allow(app.Api, ct));
        Launch(() => (gifs.Asked, gifs.Access != null), (k, ct) => gifs.Look(ct));
        Launch(async ct => { try { if (app.Api is { } api) own.Set(await api.Get<Lossy<Sticker>>("/api/stickers", ct: ct)); } catch (ApiError) { } });
        OnGone(() => { t.Hand = null; Drop(); });
        Effect(() => t.Hand?.Id, id => { if (Quiet(() => cut.Value) is { } c && c.Sticker.Id != id) Drop(); });
        var g = new Grid { RowSpacing = 8, RowDefinitions = { new() { Height = GridLength.Auto }, new() { Height = GridLength.Auto }, new() { Height = GridLength.Auto }, new() { Height = GridLength.Auto }, new() { Height = new(1, GridUnitType.Star) } } };
        FrameworkElement[] all = [
            Row(4, Txt(() => trouble.Value ?? (t.Hand == null ? L("Выберите стикер и\u00A0ткните в\u00A0кадр") : L("Теперь ткните в\u00A0кадр")), 13, color: Ink.Text2).Grow(), Spin(16).ShowIf(() => busy.Value),
                Live(() => t.Hand is { Mine: true } s ? s : null, s => s == null ? null : Own(s)), SignButton(Ic.keyboard, L("Вернуться к\u00A0чату"), () => t.TrayOpen = false)),
            Kinds().ShowIf(() => gifs.Access != null),
            Row(10, Sign(Ic.sticker, 14, Ink.Text3), PlayerScreen.Slim(Sticker.Smallest, Sticker.Biggest, () => t.HandSize, v => t.HandSize = v, L("Размер стикера")).Grow(), Sign(Ic.sticker, 24, Ink.Text3)).ShowIf(() => t.Hand != null && cut.Value == null),
            Live(() => cut.Value, c => c == null ? null : Cutter(c)),
            Live(() => gifs.Kind != null, search => search ? Found() : Scroll(Lazy.Grid<Sticker, string>(() => [plus, .. own, .. Sticker.Drawings, .. Sticker.Emoji], s => s.Id, s => s == plus ? Add() : Tile(s), 64, 1, 0, 8, 8))),
        ];
        for (var i = 0; i < all.Length; i++) { Grid.SetRow(all[i], i); g.Children.Add(all[i]); }
        return g;
    }

    /// <summary>Свои стикеры, гифки и гифки без фона</summary>
    private FrameworkElement Kinds() => Row(18, new (GifKind? kind, string name)[] { (null, L("Стикеры")), (GifKind.Gifs, L("Гифки")), (GifKind.Stickers, L("Без\u00A0фона")) }.Select(k => {
        var (word, mark) = (Txt(k.name, 14, Weight.Medium, lines: 1).Mid(), Plate(null, Ink.Amber, 1).Size(height: 2).Bottom());
        return new Press(() => { gifs.Kind = k.kind; t.Hand = null; }, Box(word, mark)) { Lit = Lit.None, Radius = 4, Height = 38, Label = k.name, VerticalAlignment = VerticalAlignment.Center }
            .Bind(x => { var on = gifs.Kind == k.kind; word.Foreground = on ? Ink.Text1 : Ink.Text2; mark.Opacity = on ? 1 : 0; AutomationProperties.SetItemStatus(x, on ? L("Выбрано") : ""); });
    }));
    private FrameworkElement Found() {
        var g = new Grid { RowSpacing = 8, RowDefinitions = { new() { Height = GridLength.Auto }, new() { Height = new(1, GridUnitType.Star) } } };
        var list = Scroll(Column(0, Lazy.Grid(() => gifs.Found, s => s.Id, Tile, 96, 96.0 / 76, 0, 8, 8, () => _ = gifs.More()),
            Live(() => gifs.Trouble is { } why ? Column(6, Txt(why, 13, color: Ink.Text2, middle: true), TextButton(L("Повторить"), () => _ = gifs.More()).Center()).Margin(top: 12)
                : gifs.Busy ? Spin(22).Center().Margin(top: 16, bottom: 16) : gifs.Found.Count == 0 ? Txt(L("Ничего не нашлось"), 13, color: Ink.Text3, middle: true).Margin(top: 16) : null)));
        Grid.SetRow(list, 1);
        // Подпись поля — условие службы: её не переводим
        g.Children.Add(Field(gifs.Q, "Search KLIPY", plain: true)); g.Children.Add(list);
        return g;
    }

    private UIElement Tile(Sticker s) => new Press(() => { trouble.Value = null; t.Hand = t.Hand?.Id == s.Id ? null : s; }, Box(StickerFace.Make(s, app.Api!, small: true).Also(f => f.Margin = new(s.Gif == null ? 8 : 2)), s.SoundUrl == null ? null : Sign(Ic.speaker, 12, Ink.Text2).Right().Bottom().Margin(right: 4, bottom: 4))) {
        Label = s.By is { } by && !s.Mine ? $"{s.Name}, {by}" : s.Name,
    }.Tip(s.Name).Bind(x => { var on = t.Hand?.Id == s.Id; x.Fill = on ? Ink.Fill2 : Ink.Fill1; x.BorderBrush = Ink.Amber; x.BorderThickness = new(on ? 2 : 0); AutomationProperties.SetItemStatus(x, on ? L("Выбрано") : ""); });
    private UIElement Add() => new Press(() => Pick([".png", ".jpg", ".jpeg", ".webp", ".gif"], async (api, data, name) => {
        var s = await api.Upload<Sticker>("/api/stickers", data, [("name", name)]);
        own.Insert(0, s);
        t.Hand = s;
    }), Column(4, Sign(Ic.plus, 20, Ink.Text2).Center(), Txt(L("Свой мем"), 11, color: Ink.Text2, lines: 1, middle: true)).Mid()) { Fill = Ink.Fill1, Label = L("Свой мем") }.When(() => !busy.Value);

    /// <summary>Свой мем в руке: звук и удаление</summary>
    private UIElement Own(Sticker s) {
        Press b = null!;
        void Voice() => Pick([".mp3", ".m4a", ".aac", ".ogg", ".opus", ".wav", ".flac", ".mp4"], async (api, data, _) => {
            // Чего не разобрал проигрыватель, то ещё может разобрать сервер
            if (await SoundCut.Open(s, data) is { } c) { Drop(); cut.Value = c; } else Changed(await api.Upload<Sticker>($"/api/stickers/{s.Id}/sound", data));
        });
        return b = SignButton(Ic.more, L("Мем: %@", s.Name), () => Menu(b, [
            .. s.SoundUrl == null ? new[] { new Item(L("Добавить звук"), Voice, Ic.music) } : [
                new Item(L("Послушать"), () => _ = StickerStore.Play(s.SoundUrl, 1, app.Api!), Ic.play),
                new Item(L("Заменить звук"), Voice, Ic.music),
                new Item(L("Убрать звук"), () => Act(async api => Changed(await api.Send<Sticker>("DELETE", $"/api/stickers/{s.Id}/sound"))), Ic.mute)],
            new Item(L("Удалить стикер"), () => Act(async api => { await api.Call("DELETE", $"/api/stickers/{s.Id}"); own.RemoveAll(x => x.Id == s.Id); t.Hand = null; }), Ic.trash) { Danger = true },
        ], end: true));
    }
    private void Drop() { Quiet(() => cut.Value)?.Dispose(); cut.Value = null; }

    /// <summary>Какие шесть секунд взять: подвинул — сразу услышал</summary>
    private FrameworkElement Cutter(SoundCut c) {
        string Clock(double s) => Format.Clock((int)(s * 1000));
        return Column(4,
            Row(8, Txt(L("Выберите до\u00A06\u00A0секунд"), 13, color: Ink.Text2, lines: 1).Grow(), Txt(() => $"{Clock(c.From.Value)} – {Clock(c.From.Value + SoundCut.Long)}", 13)),
            PlayerScreen.Slim(0, c.Whole - SoundCut.Long, () => c.From.Value, c.Move, L("Выберите до\u00A06\u00A0секунд")),
            Row(4, Live(() => c.Playing.Value, on => TextButton(on ? L("Остановить") : L("Послушать"), on ? c.Hush : c.Hear, quiet: true)), TextButton(L("Отмена"), Drop, quiet: true).Grow(),
                TextButton(L("Сохранить"), () => Act(async api => {
                    c.Hush();
                    Changed(await api.Upload<Sticker>($"/api/stickers/{c.Sticker.Id}/sound", c.Data, [("from", (int)(c.From.Value * 1000))]));
                    Drop();
                })).When(() => !busy.Value)));
    }
    private void Changed(Sticker s) {
        own.Set(own.Select(x => x.Id == s.Id ? s : x));
        if (t.Hand?.Id == s.Id) t.Hand = s;
    }
    private void Pick(string[] kinds, Func<Api, byte[], string, Task> then) => Act(async api => {
        var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.PicturesLibrary, ViewMode = PickerViewMode.Thumbnail };
        // Без окна-хозяина такое окно в обычном приложении не открывается
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Now.Window));
        foreach (var k in kinds) picker.FileTypeFilter.Add(k);
        if (await picker.PickSingleFileAsync() is not { } file) return;
        var data = await File.ReadAllBytesAsync(file.Path);
        await then(api, data, file.DisplayName);
    });
    private async void Act(Func<Api, Task> work) {
        if (app.Api is not { } api || busy.Value) return;
        (busy.Value, trouble.Value) = (true, null);
        // Плеер закрывает весь экран, поэтому об ошибке говорим здесь же
        try { await work(api); } catch (OperationCanceledException) { } catch (Exception e) { if (e is not ApiError) App.Log(e); trouble.Value = e is IOException or UnauthorizedAccessException ? L("Файл не\u00A0открылся") : e.Words(); }
        busy.Value = false;
    }
}
