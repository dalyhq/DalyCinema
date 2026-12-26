using System.Net;
using System.Net.Http.Headers;

namespace DalyCinema.Core;

/// <summary>Не записалось на само устройство. `Full` — кончилось место</summary>
public sealed class DiskError(bool full, Exception cause) : Exception(cause.Message, cause) { public bool Full => full; }

public static class FileFetch {
    /// <summary>Метка файла на сервере, чью половину мы держим: рядом с ней и лежит</summary>
    private static string Mark(string of) => of + ".mark";
    /// <summary>Файл собран: метка больше не нужна</summary>
    public static void ForgetMark(string file) => File.Delete(Mark(file));

    /// <summary>
    /// Большой файл прямо на диск. Прерванное продолжается с места, если на сервере всё тот же файл, иначе начинается сначала.
    /// `moved` зовут из фоновой нити: сколько уже есть и сколько всего (0 — неизвестно)
    /// </summary>
    public static async Task Fetch(this Api api, string path, string to, Action<long, long> moved, CancellationToken ct = default) {
        var known = Mark(to);
        var have = File.Exists(known) && File.Exists(to) ? new FileInfo(to).Length : 0;
        using var r = api.Request("GET", path);
        r.Headers.Accept.Clear();
        r.Headers.Accept.Add(new("*/*"));
        // Сжатый ответ не продолжить с места: просим как есть
        r.Headers.AcceptEncoding.Add(new("identity"));
        if (have > 0) { r.Headers.Range = new RangeHeaderValue(have, null); r.Headers.TryAddWithoutValidation("If-Range", File.ReadAllText(known)); }
        using var watch = CancellationTokenSource.CreateLinkedTokenSource(ct);
        watch.CancelAfter(Api.Patient);
        try {
            using var a = await api.Files.SendAsync(r, HttpCompletionOption.ResponseHeadersRead, watch.Token).ConfigureAwait(false);
            var range = a.Content.Headers.ContentRange;
            if (a.StatusCode == HttpStatusCode.RequestedRangeNotSatisfiable) {
                // Всё уже здесь: прошлый раз прервался на последнем шаге
                if (have > 0 && range is { HasRange: false } && range.Length == have) { moved(have, have); return; }
                File.Delete(known);
                throw new ApiError.Offline(L("Не удалось связаться с сервером"));
            }
            if (!a.IsSuccessStatusCode) throw ApiError.Refusal((int)a.StatusCode, path, await a.Content.ReadAsByteArrayAsync(watch.Token).ConfigureAwait(false));
            var more = a.StatusCode == HttpStatusCode.PartialContent;
            if (more && range?.From != have) { File.Delete(known); throw new ApiError.BadResponse(); }
            var n = more ? have : 0;
            var all = a.Content.Headers.ContentLength is { } left ? n + left : 0;
            var file = Disk(() => {
                if (!more) File.Delete(known);
                return new FileStream(to, more ? FileMode.Append : FileMode.Create, FileAccess.Write, FileShare.Read, 0);
            });
            try {
                // Слабая метка для докачки не годится
                var tag = a.Headers.ETag is { IsWeak: false } e ? e.ToString() : a.Content.Headers.LastModified?.ToString("R");
                if (!more && tag != null) Disk(() => { File.WriteAllText(known, tag); return 0; });
                using var from = await a.Content.ReadAsStreamAsync(watch.Token).ConfigureAwait(false);
                var part = new byte[1 << 17];
                while (true) {
                    watch.CancelAfter(Api.Patient);
                    var k = await from.ReadAsync(part, watch.Token).ConfigureAwait(false);
                    if (k == 0) break;
                    Disk(() => { file.Write(part, 0, k); return 0; });
                    moved(n += k, all);
                }
                Disk(() => { file.Flush(true); return 0; });
            } finally { file.Dispose(); }
        } catch (Exception e) when (e is not (ApiError or DiskError)) { throw ApiError.Lost(e, ct); }
    }
    private static T Disk<T>(Func<T> work) {
        // ERROR_DISK_FULL и ERROR_HANDLE_DISK_FULL, а на Mac — ENOSPC
        try { return work(); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { throw new DiskError((e.HResult & 0xFFFF) is 112 or 39 || e.HResult == 28, e); }
    }
}
