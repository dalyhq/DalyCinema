using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics.Imaging;
using Windows.Storage;
using Windows.Storage.Pickers;
using Windows.Storage.Streams;

namespace DalyCinema.Ui;

/// <summary>Вертикальная картинка 1080 × 1920: под истории и переписку</summary>
static class RecapPicture {
    private const double W = 1080, H = 1920, Side = 88, Across = W - Side * 2;

    /// <summary>
    /// PNG итогов; null — нарисовать не вышло. Рисует само окно, и только то, что в нём есть, поэтому картинка на миг встаёт в `under` —
    /// под чёрную подложку рассказа, где её не видно
    /// </summary>
    public static async Task<byte[]?> Make(RecapCard card, Canvas under) {
        var api = App.Now.Model.Api;
        // Снимок берёт то, что уже загружено: постеры — вперёд
        var posters = await Task.WhenAll(card.Items.Take(3).Select(x => api?.Image(x.Poster, 640) is { } url ? Pictures.Get(url, default) : Task.FromResult<BitmapImage?>(null)));
        var sheet = Sheet(card, posters);
        var here = new TaskCompletionSource();
        sheet.Loaded += (_, _) => here.TrySetResult();
        under.Children.Add(sheet);
        try {
            // Рассказ могли закрыть раньше, чем картинка встала на место
            if (await Task.WhenAny(here.Task, Task.Delay(2000)) != here.Task) return null;
            sheet.UpdateLayout();
            await Task.Delay(120);
            var r = new RenderTargetBitmap();
            await r.RenderAsync(sheet);
            if (r.PixelWidth == 0) return null;
            var px = (await r.GetPixelsAsync()).ToArray();
            using var s = new InMemoryRandomAccessStream();
            var e = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, s);
            e.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied, (uint)r.PixelWidth, (uint)r.PixelHeight, 96, 96, px);
            // На экране с крупным масштабом снимок выходит больше
            (e.BitmapTransform.ScaledWidth, e.BitmapTransform.ScaledHeight, e.BitmapTransform.InterpolationMode) = ((uint)W, (uint)H, BitmapInterpolationMode.Fant);
            await e.FlushAsync();
            var all = new byte[s.Size];
            using var read = new DataReader(s.GetInputStreamAt(0));
            await read.LoadAsync((uint)s.Size);
            read.ReadBytes(all);
            return all;
        } catch (Exception e) when (e is COMException or ArgumentException or InvalidOperationException) { App.Log(e); return null; } finally { under.Children.Remove(sheet); }
    }

    /// <summary>Раскладка — как у сайта (`utils/recap.ts`): итог, главный постер и два рядом, факты, знак</summary>
    private static Grid Sheet(RecapCard card, BitmapImage?[] posters) {
        FrameworkElement Cell(int i, double w) => (posters[i] is { } b
            ? Plate(null, new ImageBrush { ImageSource = b, Stretch = Stretch.UniformToFill }, 14)
            : Plate(Glyph(w / 3, Ink.Fill2).Center().Mid(), Ink.Ink3, 14)).Size(w, w * 1.5);
        var words = Column(0,
            card.Top == null ? null : Txt(card.Top, 36, Weight.Medium, Ink.Text3).Margin(bottom: 16),
            card.Value == null ? null : Headline.Fit(card.Value, 150, Across, 330, 40).Margin(bottom: 52),
            posters.Length == 0 ? null : RecapMosaic.Make(posters.Length, Across, Across / 44, Cell).Left().Margin(bottom: 64),
            Column(35, card.Facts.Chunk(2).Select(p => Row(44, [.. p.Select(f => Column(4, Txt(f.Value, 44, Weight.Semi), Txt(f.Name, 30, color: Ink.Text3)).Top().Grow()), p.Length == 1 ? Spring() : null]))));
        var g = Box(words.Top().Margin(Side, 120, Side), Logo(38).Left().Bottom().Margin(Side, bottom: 90)).Size(W, H);
        g.Background = Ink.Night;
        return g;
    }

    /// <summary>null — человек передумал</summary>
    public static async Task<bool?> Save(RecapCard card, byte[] png) {
        // Как есть название в имя файла не годится: в нём бывают двоеточия и кавычки
        var name = string.Concat($"DalyCinema — {card.Value}".Select(c => Path.GetInvalidFileNameChars().Contains(c) ? ' ' : c)).Trim(' ', '—');
        try {
            var p = new FileSavePicker { SuggestedStartLocation = PickerLocationId.PicturesLibrary, SuggestedFileName = name };
            p.FileTypeChoices.Add("PNG", new List<string> { ".png" });
            WinRT.Interop.InitializeWithWindow.Initialize(p, WinRT.Interop.WindowNative.GetWindowHandle(App.Now.Window));
            if (await p.PickSaveFileAsync() is not { } file) return null;
            await FileIO.WriteBytesAsync(file, png);
            return true;
        } catch (Exception e) when (e is COMException or IOException or UnauthorizedAccessException) { return false; }
    }
    public static async Task<bool> Copy(byte[] png) {
        // Поток отдаётся буферу обмена: закрывать его самим нельзя
        var s = new InMemoryRandomAccessStream();
        using (var w = new DataWriter(s.GetOutputStreamAt(0))) { w.WriteBytes(png); await w.StoreAsync(); }
        return People.Copy(d => d.SetBitmap(RandomAccessStreamReference.CreateFromStream(s)));
    }
}
