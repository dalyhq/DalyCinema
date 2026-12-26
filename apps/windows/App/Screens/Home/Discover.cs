using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;

namespace DalyCinema.Ui;

static class Discover {
    /// <summary>Карточка витрины: тайтла может ещё не быть на сервере. `telling` — подпись говорит, почему посоветовали</summary>
    public static Press Card(DiscoverItem item, double? width = Metrics.Poster, bool still = false, bool telling = false) {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        var dub = item.Dub?.Shown(app.Me?.Features);
        // Подпись одна: где важна причина, там причина
        var told = telling ? item.Reason : null;
        var sub = item.Premiere?.When() ?? Format.Join(" · ", Format.Kind(item.Kind, item.Anime), item.Year?.ToString());
        var label = $"{item.Title}, {sub}{(item.Available ? L(", есть на сервере") : "")}{(dub == null ? "" : $", {dub.Label}")}{(item.Why is { } why ? $". {why}" : "")}";
        var glance = new GlanceItem(TitleCard.From(item), item);
        return MediaCard(still ? item.BackdropUrl ?? item.PosterUrl : item.PosterUrl ?? item.BackdropUrl, width, still ? 16.0 / 9 : 2.0 / 3, item.Title, told ?? (dub == null ? sub : item.Year?.ToString()), () => stack.Open(item), label, told == null ? dub : null, null,
            () => glance, (e, at) => GlanceMenu.Show(e, glance, at), WaitBell(item) ?? (item.Available ? CornerMark(Ic.playCircle) : null));
    }
    /// <summary>Колокольчик «Сообщить, когда выйдет» в углу карточки; null — фильм уже вышел</summary>
    public static UIElement? WaitBell(DiscoverItem item) {
        if (item.Premiere is not { } p) return null;
        var app = App.Now.Model;
        var busy = new State<bool>();
        var sign = Sign(Ic.bell, 13, Ink.Snow).Center().Mid();
        var face = Plate(sign, Ink.Of(Ink.Black(0.6)), 11).Size(22, 22).Right().Top().Margin(top: 7, right: 7);
        // Размером со значок «есть на сервере», а нажимается вся площадка. С клавиатуры то же самое — в меню карточки: лишняя остановка на каждой карточке мешала бы
        return new Press(() => { busy.Value = true; app.Go(async () => { try { await app.ToggleWait(item); } finally { busy.Value = false; } }); }, face) {
            Lit = Lit.None, Radius = 0, Width = 44, Height = 44, IsTabStop = false, HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top, Label = L("Сообщить, когда выйдет «%@»", item.Title),
        }.Bind(b => {
            var on = app.Waiting(app.TitleId(item), p);
            sign.Icon = on ? Ic.bellFill : Ic.bell; sign.Color = on ? Ink.Amber : Ink.Snow;
            b.Busy = busy.Value; face.Opacity = busy.Value ? 0.5 : 1;
            b.Tip(on ? L("Сообщим, когда выйдет") : L("Сообщить, когда выйдет"));
            AutomationProperties.SetItemStatus(b, on ? L("Выбрано") : "");
        });
    }

    /// <summary>Витрина раздела; старый сервер её не знает и показывает только своё</summary>
    public static async Task<Explore> Fetch(Api api, Scope scope, CancellationToken ct) {
        try { return await api.Get<Explore>("/api/explore", [("section", scope.Raw())], ct: ct); } catch (ApiError e) when (e.IsNotFound) { return new Explore(); }
    }

    /// <summary>Студия: логотип одним светлым тоном на тихой подложке; картинки нет — имя</summary>
    public static Press Brand(Brand brand, Scope scope) {
        var stack = Here<Stack>();
        var plate = Plate(null, Ink.Ink2, Metrics.Radius, new(26, 21, 26, 21)).Size(176, 88);
        void Name() => plate.Child = Txt(brand.Name, 14, Weight.Semi, lines: 2, middle: true).Center().Mid();
        if (App.Now.Model.Api?.Image(brand.LogoUrl, 320) is { } url) Launch(async ct => {
            var logo = await Logos.Get(url);
            if (ct.IsCancellationRequested) return;
            if (logo == null) Name(); else plate.Child = new Image { Source = logo, Stretch = Stretch.Uniform }.FadeIn();
        }); else Name();
        return new Press(() => stack.Open(new Route.Explore(brand.Id, brand.Name, scope)), plate) { Lit = Lit.Ring, Radius = Metrics.Radius, Label = brand.Name, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top };
    }
    private static class Logos {
        private static readonly Dictionary<string, WriteableBitmap> ready = [];
        public static async Task<WriteableBitmap?> Get(string url) {
            if (ready.TryGetValue(url, out var known)) return known;
            if (await Pictures.Data(url) is not { } data) return null;
            try {
                using var s = new InMemoryRandomAccessStream();
                using (var w = new DataWriter(s.GetOutputStreamAt(0))) { w.WriteBytes(data); await w.StoreAsync(); }
                var d = await BitmapDecoder.CreateAsync(s);
                var px = (await d.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Straight, new BitmapTransform(), ExifOrientationMode.IgnoreExifOrientation, ColorManagementMode.DoNotColorManage)).DetachPixelData();
                await Task.Run(() => LogoTone.Lighten(px));
                var b = new WriteableBitmap((int)d.PixelWidth, (int)d.PixelHeight);
                using (var to = b.PixelBuffer.AsStream()) to.Write(px);
                b.Invalidate();
                return ready[url] = b;
            } catch (Exception e) when (e is not OperationCanceledException) { return null; /* не картинка или незнакомый вид */ }
        }
    }
}
