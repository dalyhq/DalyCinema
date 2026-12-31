using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Foundation;
using Windows.Graphics.Imaging;
using Windows.Storage;
using Windows.Storage.Streams;

namespace DalyCinema.Ui;

/// <summary>Настройки → Аккаунт → «Сообщить о проблеме». Старый сервер и гость такого не умеют — строки нет</summary>
static class ProblemScreen {
    public static UIElement Make() {
        var app = App.Now.Model;
        var turn = new Turn();
        var text = new State<string>("");
        var shot = new State<Shot?>(null);
        void Send() {
            var stack = Here<Stack>();
            turn.Go(async () => {
                if (app.Api is not { } api) return;
                await api.Call("POST", "/api/problems", new Letter(text.Value.Trim(), About.Version, About.System, Steps.Place, Steps.All, shot.Value?.Data).Body());
                app.Say(L("Спасибо, сообщение отправлено"));
                stack.Back();
            });
        }
        void Attach() => app.Go(async () => {
            if (await Files.Pick(".png", ".jpg", ".jpeg", ".webp", ".bmp") is not { } f) return;
            if (await Shot.Of(f) is { } s) shot.Value = s; else app.Say(L("Не получилось открыть картинку"));
        });
        return Screen(L("Сообщить о\u00A0проблеме"), () => Column(18,
            Field(text, L("Что случилось"), L("Что вы\u00A0делали и\u00A0что пошло не\u00A0так"), limit: 2000, lines: 6, focus: true),
            Live(() => shot.Value is { } s
                ? Row(14, new Border { Width = s.Width, Height = s.Height, CornerRadius = new(8), Background = new ImageBrush { ImageSource = s.Small, Stretch = Stretch.UniformToFill } }, TextButton(L("Убрать"), () => shot.Value = null, quiet: true))
                : TextButton(L("Приложить снимок экрана"), Attach, Ic.image)),
            Txt(app.Me is { Problems: "developers", Settings.ShareProblems: not false }
                ? L("Сообщение увидят администратор и\u00A0разработчики. Версия и\u00A0последние шаги добавятся сами. Имена, адреса и\u00A0названия фильмов мы\u00A0вырезаем, но\u00A0лучше их\u00A0не\u00A0писать.")
                : L("Сообщение увидит администратор сервера."), 13, Weight.Normal, Ink.Text3),
            Live(() => shot.Value != null, on => on ? Txt(L("Снимок уйдёт как есть: проверьте, что на\u00A0нём нет лишнего."), 13, color: Ink.Text3) : null),
            PlayButton(L("Отправить"), Send).Left().When(() => !turn.Busy && text.Value.Trim().Length > 0)), column: Metrics.Column);
    }

    /// <summary>Снимок: base64 и он же маленькой картинкой</summary>
    private sealed record Shot(string Data, BitmapImage Small, double Width, double Height) {
        /// <summary>Небольшой JPEG без сведений о съёмке; null — не картинка</summary>
        public static async Task<Shot?> Of(StorageFile f) {
            try {
                using var from = await f.OpenReadAsync();
                var d = await BitmapDecoder.CreateAsync(from);
                var k = Math.Min(1, 1600.0 / Math.Max(d.PixelWidth, d.PixelHeight));
                var (w, h) = (Math.Max(1, (uint)(d.PixelWidth * k)), Math.Max(1, (uint)(d.PixelHeight * k)));
                var fit = new BitmapTransform { ScaledWidth = w, ScaledHeight = h, InterpolationMode = BitmapInterpolationMode.Fant };
                var px = await d.GetPixelDataAsync(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, fit, ExifOrientationMode.RespectExifOrientation, ColorManagementMode.ColorManageToSRgb);
                // Размер задают до поворота, а картинка приходит уже повёрнутой
                if (d.OrientedPixelWidth != d.PixelWidth) (w, h) = (h, w);
                using var to = new InMemoryRandomAccessStream();
                var e = await BitmapEncoder.CreateAsync(BitmapEncoder.JpegEncoderId, to, new BitmapPropertySet { { "ImageQuality", new BitmapTypedValue(0.85f, PropertyType.Single) } });
                e.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Ignore, w, h, 96, 96, px.DetachPixelData());
                await e.FlushAsync();
                var data = new byte[to.Size];
                to.Seek(0);
                await to.ReadAsync(data.AsBuffer(), (uint)data.Length, InputStreamOptions.None);
                return await Seen(data, w, h);
            } catch (Exception e) when (e is not OperationCanceledException) { return null; }
        }
        private static async Task<Shot> Seen(byte[] data, uint w, uint h) {
            var k = Math.Min(1, Math.Min(160.0 / w, 120.0 / h));
            var small = new BitmapImage { DecodePixelType = DecodePixelType.Logical, DecodePixelWidth = Math.Max(1, (int)Math.Ceiling(w * k)) };
            using var s = new InMemoryRandomAccessStream();
            await s.WriteAsync(data.AsBuffer());
            s.Seek(0);
            await small.SetSourceAsync(s);
            return new(Convert.ToBase64String(data), small, w * k, h * k);
        }
    }
}
