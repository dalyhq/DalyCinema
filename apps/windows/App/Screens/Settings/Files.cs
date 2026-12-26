using Microsoft.UI.Xaml;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.Storage.Pickers;

namespace DalyCinema.Ui;

/// <summary>Файл с компьютера и на компьютер: окном Windows или перетаскиванием</summary>
static class Files {
    private static T Owned<T>(T picker) where T : notnull { WinRT.Interop.InitializeWithWindow.Initialize(picker, WinRT.Interop.WindowNative.GetWindowHandle(App.Now.Window)); return picker; }

    /// <summary>null — человек передумал. Окно выбора бывает запрещено политикой компьютера: тогда — DiskError</summary>
    public static async Task<StorageFile?> Pick(params string[] types) {
        try {
            var p = Owned(new FileOpenPicker { SuggestedStartLocation = PickerLocationId.Downloads });
            foreach (var t in types) p.FileTypeFilter.Add(t);
            return await p.PickSingleFileAsync();
        } catch (Exception e) when (e is not OperationCanceledException) { App.Log(e); throw new DiskError(false, new IOException(L("Не\u00A0получилось"))); }
    }
    /// <summary>null — больше `limit` или не прочитался</summary>
    public static async Task<byte[]?> Read(StorageFile f, long limit) {
        try {
            if ((await f.GetBasicPropertiesAsync()).Size > (ulong)limit) return null;
            using var s = await f.OpenStreamForReadAsync();
            using var to = new MemoryStream();
            await s.CopyToAsync(to);
            return to.ToArray();
        } catch (Exception e) when (e is not OperationCanceledException) { return null; }
    }
    /// <summary>Куда сохранить; null — человек передумал</summary>
    public static async Task<StorageFile?> Place(string name, string kind, string ext) {
        try {
            var p = Owned(new FileSavePicker { SuggestedStartLocation = PickerLocationId.Downloads, SuggestedFileName = name });
            p.FileTypeChoices.Add(kind, [ext]);
            return await p.PickSaveFileAsync();
        } catch (Exception e) when (e is not OperationCanceledException) { App.Log(e); throw new DiskError(false, new IOException(L("Не\u00A0получилось"))); }
    }
    /// <summary>Файл можно бросить прямо сюда; `caption` — слово у курсора, пока его держат</summary>
    public static T Drops<T>(this T e, Action<StorageFile> take, string caption) where T : UIElement {
        var owner = Owner.Now!;
        e.AllowDrop = true;
        e.DragOver += (_, a) => {
            if (!a.DataView.Contains(StandardDataFormats.StorageItems)) return;
            a.Handled = true; a.AcceptedOperation = DataPackageOperation.Copy;
            a.DragUIOverride.Caption = caption;
        };
        e.Drop += async (_, a) => {
            if (!a.DataView.Contains(StandardDataFormats.StorageItems)) return;
            a.Handled = true;
            // Папку прочитать нельзя, а из нескольких файлов берём первый
            try { if ((await a.DataView.GetStorageItemsAsync()).OfType<StorageFile>().FirstOrDefault() is { } f) owner.Do(() => take(f)); } catch (Exception x) { App.Log(x); }
        };
        return e;
    }
}
