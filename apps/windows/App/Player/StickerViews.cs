using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Media.Playback;
using Windows.Storage.Pickers;

namespace DalyCinema.Ui;

static class StickerFace {
    /// <summary>Плоские цвета под смайликами: те же, что на сайте</summary>
    public static Brush Paint(string? name) => Ink.Hex(name switch { "red" => 0xC93B32u, "orange" => 0xD8701F, "yellow" => 0xC99A16, "green" => 0x3F8F48, "teal" => 0x1F8B85, "purple" => 0x7A4FC4, "pink" => 0xC64A87, _ => 0x346FCE });
    /// <summary>Значок звука: смайлик на цветном круге</summary>
    public static FrameworkElement Icon(string? icon, string? color) => new Viewbox { Child = Plate(Txt(icon ?? Sticker.Icons[0], 26, lines: 1).Center().Mid(), Paint(color), 24).Size(48, 48), Stretch = Stretch.Uniform }.Mute();

    public static FrameworkElement Screen(MediaPlayer film) {
        var screen = new MediaPlayerElement { AreTransportControlsEnabled = false, Stretch = Stretch.Uniform, IsHitTestVisible = false, IsTabStop = false };
        screen.SetMediaPlayer(film);
        OnGone(() => screen.SetMediaPlayer(null));
        return screen.Mute();
    }
    /// <summary>`film` — видео клипа; без него вместо видео немая картинка</summary>
    public static FrameworkElement Make(Sticker s, Api api, bool small = false, MediaPlayer? film = null) {
        if (film != null) return Screen(film);
        if (s.ImageUrl == null) return new Viewbox { Child = Txt(s.Id, 48, lines: 1), Stretch = Stretch.Uniform }.Mute();
        var image = new Image { Stretch = Stretch.Uniform };
        Launch(async ct => { if (await StickerStore.Data(s, api, small) is { } data && !ct.IsCancellationRequested) await StickerStore.Show(image, data, small ? 160 : 512, ct); });
        return image.Mute();
    }
}

/// <summary>Мемы на кадре. Пока один из них в руке, виден предпросмотр: куда ткнули, туда у всех и прилетит. Колесо — размер, с Shift — поворот</summary>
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
                if (s.Sticker.ClipUrl == null && Remembered.Loud.On) _ = StickerStore.Play(s.Sticker.SoundUrl, p.Volume, p.Api);
            }
        });
        Content = Box(wall, Live(() => t.Hand, s => s == null ? null : Aim(s)));
    }

    /// <summary>Имя — под последним стикером каждого: рядом они бы слиплись</summary>
    private FrameworkElement View(StickerThrow s) {
        var film = StickerStore.Film(s.Id);
        var face = StickerFace.Make(s.Sticker, p.Api, film: film);
        if (film != null) { Effect(() => Remembered.Loud.On ? p.Volume : 0, v => film.Volume = v * 0.8); film.Play(); }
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

    /// <summary>Мем едет за курсором и клеится там, где нажали; с клавиатуры — посередине</summary>
    private UIElement Aim(Sticker s) {
        Windows.Foundation.Point? down = null;
        var spin = new RotateTransform();
        var ghost = StickerFace.Make(s, p.Api).Fade(0.75);
        (ghost.RenderTransformOrigin, ghost.RenderTransform) = (new(0.5, 0.5), spin);
        var air = new Canvas { IsHitTestVisible = false, Children = { ghost } };
        ghost.Bind(g => {
            var b = Place;
            var (w, h) = (t.HandSize * b.Width, t.HandSize * b.Width / s.Aspect);
            g.Size(w, h);
            spin.Angle = t.Turn ?? 0;
            g.Visibility = t.Sent ? Visibility.Collapsed : Visibility.Visible;
            Canvas.SetLeft(g, b.X + t.Spot.X * b.Width - w / 2); Canvas.SetTop(g, b.Y + t.Spot.Y * b.Height - h / 2);
        });
        bool Move(Windows.Foundation.Point c) { if (Core.Picture.Hit(c.X, c.Y, Quiet(() => Place)) is not { } x) return false; if (Quiet(() => t.Spot) != x) t.Spot = x; return true; }
        var catcher = new Press(() => {
            if (down is not { } d) t.Spot = new(0.5, 0.5); else if (!Move(d)) return;
            down = null;
            t.Hurl();
        }) { Lit = Lit.None, Radius = 0, Label = L("Приклеить посередине: %@", s.Name) };
        catcher.AddHandler(PointerPressedEvent, new PointerEventHandler((_, e) => down = e.GetCurrentPoint(this).Position), true);
        catcher.AddHandler(PointerCanceledEvent, new PointerEventHandler((_, _) => down = null), true);
        catcher.PointerMoved += (_, e) => { var c = e.GetCurrentPoint(this).Position; if (down != null) down = c; Move(c); };
        catcher.PointerWheelChanged += (_, e) => {
            var by = e.GetCurrentPoint(this).Properties.MouseWheelDelta;
            if (e.KeyModifiers.HasFlag(Windows.System.VirtualKeyModifiers.Shift)) t.Turn = (Quiet(() => t.Turn) ?? 0) - Math.Sign(by) * 5;
            else t.HandSize = Quiet(() => t.HandSize) * (by > 0 ? 1.08 : 1 / 1.08);
            e.Handled = true;
        };
        return Box(catcher, air);
    }
}

/// <summary>Чем кидаться: мемы со звуком, картинки, эмодзи, клипы и гифки. Первое нажатие — мем в руке и слышен только себе; дальше ткнуть в кадр или нажать ещё раз</summary>
sealed class StickerTray {
    private static readonly Sticker plus = new("+", "");
    private readonly Together t;
    private readonly AppModel app = App.Now.Model;
    private readonly LiveList<Sticker> own = new();
    private readonly State<bool> busy = new();
    private readonly State<string?> trouble = new();
    private readonly GifSearch gifs = new();
    private readonly State<SoundDraft?> draft = new();
    /// <summary>Готовые звуки: их кладут и на другие картинки</summary>
    private IEnumerable<Sticker> Voices => own.Where(s => s.SoundUrl != null);

    public static FrameworkElement Make(Together t) => new StickerTray(t).View();
    private StickerTray(Together t) => this.t = t;

    private FrameworkElement View() {
        Launch(ct => gifs.Allow(app.Api, ct));
        Launch(() => (gifs.Asked, gifs.Access != null), (k, ct) => gifs.Look(ct));
        Launch(async ct => { try { if (app.Api is { } api) own.Set(await api.Get<Lossy<Sticker>>("/api/stickers", ct: ct)); } catch (ApiError) { } });
        OnGone(() => { t.Hand = null; Drop(); StickerStore.Unhear(); });
        Effect(() => t.Hand?.Id, id => { if (Quiet(() => draft.Value) is { To: { } to } && to.Id != id) Drop(); });
        var g = new Grid { RowSpacing = 8, RowDefinitions = { new() { Height = GridLength.Auto }, new() { Height = GridLength.Auto }, new() { Height = new(1, GridUnitType.Star) }, new() { Height = GridLength.Auto } } };
        FrameworkElement[] all = [
            Row(4, Txt(() => trouble.Value ?? (t.Hand == null ? L("Выберите мем") : L("Ткните в\u00A0кадр, куда приклеить, или нажмите мем ещё раз")), 13, color: Ink.Text2).Grow(), Spin(16).ShowIf(() => busy.Value),
                Live(() => t.Hand is { } s && (s.Mine || s.Voiceable) && draft.Value == null ? s : null, s => s == null ? null : Own(s)), SignButton(Ic.keyboard, L("Вернуться к\u00A0чату"), () => t.TrayOpen = false)),
            Live(() => (gifs.Access != null, draft.Value == null), k => k.Item2 ? Kinds(k.Item1) : null),
            Live(() => (Draft: draft.Value, Search: gifs.Kind != null), k => k.Draft is { } d ? Form(d) : k.Search ? Found()
                : Scroll(Lazy.Grid<Sticker, string>(() => [plus, .. own, .. Sticker.Drawings, .. Sticker.Emoji], s => s.Id, s => s == plus ? Add() : Tile(s), 64, 1, 0, 8, 8))),
            // Под сеткой: сверху он сдвинул бы плитки, и второе нажатие попало бы мимо
            Row(10, Sign(Ic.sticker, 14, Ink.Text3), PlayerScreen.Slim(Sticker.Smallest, Sticker.Biggest, () => t.HandSize, v => t.HandSize = v, L("Размер мема")).Grow(), Sign(Ic.sticker, 24, Ink.Text3),
                // К прямому углу прилипает: ровно мышью не попасть
                Sign(Ic.refresh, 18, Ink.Text3).Margin(left: 6), PlayerScreen.Slim(-180, 180, () => t.Turn ?? 0, a => { var n = Math.Round(a / 90) * 90; t.Turn = Math.Abs(a - n) < 5 ? n : a; }, L("Поворот")).Grow()).ShowIf(() => t.Hand != null && draft.Value == null),
        ];
        for (var i = 0; i < all.Length; i++) { Grid.SetRow(all[i], i); g.Children.Add(all[i]); }
        return g;
    }

    /// <summary>Свои мемы, а с ключом службы — клипы, гифки и гифки без фона</summary>
    private FrameworkElement Kinds(bool search) {
        List<(GifKind? kind, string name)> all = [(null, L("Мемы"))];
        if (search) all.AddRange([(GifKind.Clips, L("Клипы")), (GifKind.Gifs, L("Гифки")), (GifKind.Stickers, L("Без\u00A0фона"))]);
        return Wrapped(16, 0, all.Select(k => {
            var (word, mark) = (Txt(k.name, 14, Weight.Medium, lines: 1).Mid(), Plate(null, Ink.Amber, 1).Size(height: 2).Bottom());
            return new Press(() => { gifs.Kind = k.kind; t.Hand = null; StickerStore.Unhear(); }, Box(word, mark)) { Lit = Lit.None, Radius = 4, Height = 38, Label = k.name, VerticalAlignment = VerticalAlignment.Center }
                .Bind(x => { var on = gifs.Kind == k.kind; word.Foreground = on ? Ink.Text1 : Ink.Text2; mark.Opacity = on ? 1 : 0; AutomationProperties.SetItemStatus(x, on ? L("Выбрано") : ""); });
        }));
    }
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

    /// <summary>Первое нажатие слышно только себе, второе — летит всем туда, где предпросмотр</summary>
    private void Tap(Sticker s) {
        trouble.Value = null;
        StickerStore.Unhear();
        if (t.Hand?.Id == s.Id) { t.Hurl(); return; }
        t.Hand = s;
        if (s.Loud) _ = StickerStore.Hear(s, app.Api!);
    }
    private static UIElement? Mark(Sticker s) => s.SoundIcon != null ? StickerFace.Icon(s.SoundIcon, s.SoundColor).Size(24, 24).Right().Bottom().Margin(right: 2, bottom: 2)
        : !s.Loud || s.Gif != null ? null : Sign(s.ClipUrl == null ? Ic.speaker : Ic.play, 12, Ink.Text2).Right().Bottom().Margin(right: 4, bottom: 4);
    // На гифку в руке звук уже могли положить
    private UIElement Tile(Sticker s) => new Press(() => Tap(s), Box(StickerFace.Make(s, app.Api!, small: true).Also(f => f.Margin = new(s.Gif == null ? 8 : 2)), s.Gif == null ? Mark(s) : Live(() => t.Hand is { } h && h.Id == s.Id ? h : null, h => h == null ? null : Mark(h)))) {
        Label = s.By is { } by && !s.Mine ? $"{s.Name}, {by}" : s.Name,
    }.Tip(s.Name).Bind(x => { var on = t.Hand?.Id == s.Id; x.Fill = on ? Ink.Fill2 : Ink.Fill1; x.BorderBrush = Ink.Amber; x.BorderThickness = new(on ? 2 : 0); AutomationProperties.SetItemStatus(x, on ? L("Выбрано") : ""); });
    private UIElement Add() => new Press(() => Pick([".png", ".jpg", ".jpeg", ".webp", ".gif", ".mp4", ".mov", ".m4v", ".webm"], async (api, data, name, kind) => {
        var film = kind switch { ".mp4" or ".m4v" => "video/mp4", ".mov" => "video/quicktime", ".webm" => "video/webm", _ => null };
        if (film != null && await SoundCut.Open(data, film) is { } cut) {
            if (cut.Spare) { Drop(); draft.Value = new(null, cut, data, name); return; }
            cut.Dispose();
        }
        Put(await api.Upload<Sticker>("/api/stickers", data, [("name", name)]));
    }), Column(4, Sign(Ic.plus, 20, Ink.Text2).Center(), Txt(L("Свой мем"), 11, color: Ink.Text2, lines: 1, middle: true)).Mid()) { Fill = Ink.Fill1, Label = L("Свой мем") }.When(() => !busy.Value);

    /// <summary>Выбрать файл звука; `to` — картинка, на которую он ляжет</summary>
    private void Voice(Sticker to) => Pick([".mp3", ".m4a", ".aac", ".ogg", ".opus", ".wav", ".flac", ".mp4", ".mov"], async (_, data, _, _) => {
        // Чего не разобрал проигрыватель, то ещё может разобрать сервер
        var cut = await SoundCut.Open(data);
        Drop();
        draft.Value = new(to, cut, data, to.Name, Sticker.Colors[(Voices.Count() * 3 + 5) % Sticker.Colors.Count]);
    });
    private void Borrow(Sticker s, Sticker x) {
        if (s.Gif != null) t.Hand = s.Voiced(x);
        else Act(async api => Put(await api.Upload<Sticker>($"/api/stickers/{s.Id}/sound", [], [("like", x.Id), ("name", s.Name)])));
        _ = StickerStore.Hear(x, app.Api!);
    }

    /// <summary>Мем в руке: звук и удаление</summary>
    private UIElement Own(Sticker s) {
        Press b = null!;
        IEnumerable<Item> Items() {
            if (s is { Voiceable: true, SoundUrl: null }) {
                var ready = Voices.Select(x => new Item($"{x.SoundIcon ?? Sticker.Icons[0]} {x.Name}", () => Borrow(s, x))).ToList();
                // Гифку службы у себя хранить нельзя, поэтому на неё ложится только готовый звук
                Action add = s.Gif == null ? () => Voice(s) : () => trouble.Value = L("Сначала добавьте звук к\u00A0любой картинке на\u00A0вкладке «Мемы»");
                if (s.Gif == null) ready.Insert(0, new Item(L("Из файлов"), add, Ic.folder));
                yield return new Item(L("Добавить звук"), add, Ic.music) { Inside = ready.Count > (s.Gif == null ? 1 : 0) ? [.. ready] : null };
            } else if (s.Voiceable) {
                yield return new Item(L("Послушать"), () => _ = StickerStore.Hear(s, app.Api!), Ic.play);
                if (s.Gif == null) {
                    yield return new Item(L("Значок"), () => draft.Value = new(s), Ic.smile);
                    yield return new Item(L("Заменить звук"), () => Voice(s), Ic.music);
                }
                yield return new Item(L("Убрать звук"), () => { if (s.Gif != null) t.Hand = s.Voiced(null); else Act(async api => Put(await api.Send<Sticker>("DELETE", $"/api/stickers/{s.Id}/sound"))); }, Ic.mute);
            }
            if (s.Mine) yield return new Item(L("Удалить мем"), () => Act(async api => { await api.Call("DELETE", $"/api/stickers/{s.Id}"); own.RemoveAll(x => x.Id == s.Id); t.Hand = null; }), Ic.trash) { Danger = true };
        }
        return b = SignButton(Ic.more, L("Мем: %@", s.Name), () => Menu(b, [.. Items()], end: true));
    }
    private void Drop() { Quiet(() => draft.Value)?.Cut?.Dispose(); draft.Value = null; }

    /// <summary>Какой кусок взять: шесть секунд звука или десять видео. У звука ещё и значок. Подвинул — сразу услышал</summary>
    private FrameworkElement Form(SoundDraft d) {
        string Clock(double s) => Format.Clock((int)(s * 1000));
        // Встроенный рисунок со звуком и видео — новые мемы, им нужно имя
        var (film, fresh) = (d.To == null, d.To?.Mine != true);
        var (name, icon, color) = (new State<string>(d.To?.Name ?? d.Name), new State<string>(d.To?.SoundIcon ?? Sticker.Icons[0]), new State<string>(d.To?.SoundColor ?? d.Color));
        var words = new Dictionary<string, string> { ["red"] = L("Красный"), ["orange"] = L("Оранжевый"), ["yellow"] = L("Жёлтый"), ["green"] = L("Зелёный"), ["teal"] = L("Бирюзовый"), ["blue"] = L("Синий"), ["purple"] = L("Фиолетовый"), ["pink"] = L("Розовый") };
        var g = new Grid { RowSpacing = 8, RowDefinitions = { new() { Height = new(1, GridUnitType.Star) }, new() { Height = GridLength.Auto } } };
        g.Children.Add(Scroll(Column(8,
            film && d.Cut is { } shown ? StickerFace.Screen(shown.Player).Size(height: 150) : null,
            d.Cut is { Spare: true } c ? Column(4,
                Row(8, Txt(L("Выберите до\u00A0%@\u00A0секунд", c.Long), 13, color: Ink.Text2, lines: 1).Grow(), Txt(() => $"{Clock(c.From.Value)} – {Clock(c.From.Value + c.Long)}", 13)),
                PlayerScreen.Slim(0, c.Whole - c.Long, () => c.From.Value, c.Move, L("Выберите до\u00A0%@\u00A0секунд", c.Long))) : null,
            film ? Field(name, L("Название"), limit: 40) : null,
            film ? null : Row(12, Live(() => StickerFace.Icon(icon.Value, color.Value).Size(44, 44)), fresh ? Field(name, L("Название"), limit: 40).Grow() : null),
            film ? null : Wrapped(0, 0, Sticker.Colors.Select(x => new Press(() => color.Value = x, Plate(null, StickerFace.Paint(x), 12).Size(24, 24).Center().Mid()) { Lit = Lit.None, Radius = 18, Width = 36, Height = 36, Label = words[x] }.Tip(words[x])
                .Bind(p => { var on = color.Value == x; p.BorderBrush = Ink.Text1; p.BorderThickness = new(on ? 2 : 0); AutomationProperties.SetItemStatus(p, on ? L("Выбрано") : ""); }))),
            film ? null : Wrapped(2, 2, Sticker.Icons.Select(x => new Press(() => icon.Value = x, Txt(x, 22, lines: 1).Center().Mid()) { Radius = 8, Width = 40, Height = 40, Label = x }
                .Bind(p => { var on = icon.Value == x; p.Fill = on ? Ink.Fill2 : null; AutomationProperties.SetItemStatus(p, on ? L("Выбрано") : ""); }))))));
        var foot = Row(4, d.Cut is { } cut ? Live(() => cut.Playing.Value, on => TextButton(on ? L("Остановить") : L("Послушать"), on ? cut.Hush : cut.Hear, quiet: true)) : null, TextButton(L("Отмена"), Drop, quiet: true).Grow(),
            TextButton(L("Сохранить"), () => Act(async api => {
                d.Cut?.Hush();
                var (n, i, k) = (name.Value, icon.Value, color.Value);
                (string, object?)[] look = [("name", n), ("icon", i), ("color", k), ("from", (int)((d.Cut?.From.Value ?? 0) * 1000))];
                if (d.Data is not { } data) Put(await api.Send<Sticker>("PATCH", $"/api/stickers/{d.To!.Id}", Wire.Body(("name", n), ("icon", i), ("color", k))));
                else if (d.To is { } to) Put(await api.Upload<Sticker>($"/api/stickers/{to.Id}/sound", data, look));
                else Put(await api.Upload<Sticker>("/api/stickers", data, look));
                Drop();
            })).When(() => !busy.Value));
        Grid.SetRow(foot, 1); g.Children.Add(foot);
        return g;
    }
    /// <summary>Новый — вперёд, прежний — на своё место; и сразу в руку</summary>
    private void Put(Sticker s) {
        if (own.Any(x => x.Id == s.Id)) own.Set(own.Select(x => x.Id == s.Id ? s : x)); else own.Insert(0, s);
        t.Hand = s;
    }
    private void Pick(string[] kinds, Func<Api, byte[], string, string, Task> then) => Act(async api => {
        var picker = new FileOpenPicker { SuggestedStartLocation = PickerLocationId.PicturesLibrary, ViewMode = PickerViewMode.Thumbnail };
        // Без окна-хозяина такое окно в обычном приложении не открывается
        WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Now.Window));
        foreach (var k in kinds) picker.FileTypeFilter.Add(k);
        if (await picker.PickSingleFileAsync() is not { } file) return;
        if (new FileInfo(file.Path).Length > Sticker.Heaviest) { trouble.Value = L("Видео\u00A0— не\u00A0больше 50\u00A0МБ"); return; }
        var name = file.DisplayName;
        await then(api, await File.ReadAllBytesAsync(file.Path), name.Length > 40 ? name[..40] : name, file.FileType.ToLowerInvariant());
    });
    private async void Act(Func<Api, Task> work) {
        if (app.Api is not { } api || busy.Value) return;
        (busy.Value, trouble.Value) = (true, null);
        // Плеер закрывает весь экран, поэтому об ошибке говорим здесь же
        try { await work(api); } catch (OperationCanceledException) { } catch (Exception e) { if (e is not ApiError) App.Log(e); trouble.Value = e is IOException or UnauthorizedAccessException ? L("Файл не\u00A0открылся") : e.Words(); }
        busy.Value = false;
    }
}
