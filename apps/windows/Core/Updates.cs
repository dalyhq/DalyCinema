using System.Globalization;
using System.Reflection;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

namespace DalyCinema.Core;

/// <summary>Файл приложения на сервере. Версию берём из имени: оно подписано, остальное сервер мог написать любое</summary>
public sealed record AppFile(string Platform, string File, long SizeBytes, string? Sha256 = null, string? Signature = null);
public sealed record AppsInfo(Lossy<AppFile> Apps = default);
/// <summary>Когда и у какого сервера спрашивали и что он предложил: точка у «Настроек» переживает перезапуск</summary>
public sealed record UpdateMemo(string Server, Date Asked, AppFile? Found = null);

/// <summary>Версия и номер сборки: 1.10 новее 1.9, 1.1 — то же, что 1.1.0</summary>
public sealed partial record AppRelease(string Version, long Build) {
    public static AppRelease? Of(string version, long build) => Shape.IsMatch(version) ? new(version, build) : null;
    /// <summary>Из имени установщика: DalyCinema-1.2-202612260900.exe</summary>
    public static AppRelease? Named(string file) => Name.Match(file) is { Success: true } m ? new(m.Groups[1].Value, long.Parse(m.Groups[2].Value, CultureInfo.InvariantCulture)) : null;
    public bool Newer(AppRelease than) {
        var (a, b) = (Numbers, than.Numbers);
        for (var i = 0; i < Math.Max(a.Length, b.Length); i++) if (a.ElementAtOrDefault(i).CompareTo(b.ElementAtOrDefault(i)) is not 0 and var c) return c > 0;
        return Build > than.Build;
    }
    private int[] Numbers => [.. Version.Split('.').Select(s => int.Parse(s, CultureInfo.InvariantCulture))];
    [GeneratedRegex(@"^[0-9]{1,9}(?:\.[0-9]{1,9}){0,3}\z")] private static partial Regex Shape { get; }
    [GeneratedRegex(@"^DalyCinema-([0-9]{1,9}(?:\.[0-9]{1,9}){0,3})-([0-9]{1,18})\.exe\z")] private static partial Regex Name { get; }
}

/// <summary>Файл пришёл не тот, который подписан</summary>
public sealed class SpoiledUpdateException(string why) : Exception(why);

/// <summary>
/// Обновление приложения. Сервер бывает и чужим, поэтому верим не ему, а подписи: её ставят при выпуске,
/// открытый ключ вшит в приложение. Без верной подписи файл не запускают — только показывают страницу сервера
/// </summary>
public static class Updates {
    public static TimeSpan Pause => TimeSpan.FromHours(6);
    /// <summary>Открытый ключ выпусков: release-key.pem</summary>
    public static string Key { get; } = Kept();
    private static string Kept() { using var s = typeof(Updates).Assembly.GetManifestResourceStream("release-key.pem")!; using var r = new StreamReader(s); return r.ReadToEnd(); }

    /// <summary>Пора ли спросить: у этого сервера ещё не спрашивали или прошло шесть часов. Часы перевели назад — тоже пора</summary>
    public static bool Due(UpdateMemo? was, string server, Date now) => was?.Server != server || now - was.Asked >= Pause || was.Asked > now;

    /// <summary>Самый новый установщик для Windows из тех, что новее своего; подписанный важнее. null — обновлять нечего</summary>
    public static AppFile? Pick(IEnumerable<AppFile> all, AppRelease mine, string key) {
        AppFile? best = null;
        foreach (var f in all) {
            if (f.Platform != "windows" || AppRelease.Named(f.File) is not { } r || !r.Newer(mine)) continue;
            if (best == null || (Signed(f, key), Signed(best, key)) switch { (true, false) => true, (false, true) => false, _ => r.Newer(AppRelease.Named(best.File)!) }) best = f;
        }
        return best;
    }

    /// <summary>RSA PKCS#1 v1.5 с SHA-256 над «имя\nsha256»: чужой файл не выдать за наш, старый — за новый. `key` — SubjectPublicKeyInfo, PEM или base64</summary>
    public static bool Signed(AppFile f, string key) {
        if (Hash(f) is not { } sum || f.Signature is not { Length: > 0 } sign) return false;
        try {
            using var rsa = RSA.Create();
            if (key.Contains("-----BEGIN")) rsa.ImportFromPem(key); else rsa.ImportSubjectPublicKeyInfo(Convert.FromBase64String(key), out _);
            return rsa.VerifyData(Encoding.UTF8.GetBytes($"{f.File}\n{Convert.ToHexStringLower(sum)}"), Convert.FromBase64String(sign), HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1);
        } catch (Exception e) when (e is CryptographicException or FormatException or ArgumentException) { return false; }
    }
    private static byte[]? Hash(AppFile f) { try { return f.Sha256 is { Length: 64 } s ? Convert.FromHexString(s) : null; } catch (FormatException) { return null; } }

    /// <summary>
    /// Качает установщик в `folder` и проверяет: подпись, новизну и что файл — тот самый. Возвращает его открытым:
    /// пока поток жив, никто не перепишет и не подменит проверенное, поэтому закрывают его, только запустив файл.
    /// `moved` зовут из фоновой нити: сколько уже есть, 0…1
    /// </summary>
    public static async Task<FileStream> Take(Api api, AppFile f, AppRelease mine, string key, string folder, Action<double> moved, CancellationToken ct = default) {
        if (!Signed(f, key)) throw new SpoiledUpdateException("подпись не сошлась");
        if (AppRelease.Named(f.File)?.Newer(mine) != true) throw new SpoiledUpdateException("не новее");
        var to = Path.Combine(folder, f.File);
        await Download(api, f, to + ".part", moved, ct).ConfigureAwait(false);
        FileStream? held = null;
        try {
            File.Move(to + ".part", to, true);
            FileFetch.ForgetMark(to + ".part");
            held = new FileStream(to, FileMode.Open, FileAccess.Read, FileShare.Read);
            if (!CryptographicOperations.FixedTimeEquals(await SHA256.HashDataAsync(held, ct).ConfigureAwait(false), Hash(f))) throw new SpoiledUpdateException("файл не тот, что подписан");
            return held;
        } catch (Exception e) {
            held?.Dispose();
            try { File.Delete(to); } catch (Exception x) when (x is IOException or UnauthorizedAccessException) { }
            if (e is IOException or UnauthorizedAccessException) throw new DiskError(false, e);
            throw;
        }
    }
    /// <summary>Сервер может сам ещё только доставать файл: помолчал или оборвалось — продолжаем с места, но не бесконечно</summary>
    private static async Task Download(Api api, AppFile f, string to, Action<double> moved, CancellationToken ct) {
        var extra = false;
        for (var left = 3; ; left--) try {
            await api.Fetch($"/api/apps/{f.File}", to, (n, _) => {
                // Лишнего не берём: чужой сервер мог бы слать без конца
                if (extra = n > f.SizeBytes) throw new SpoiledUpdateException("файл больше обещанного");
                moved((double)n / f.SizeBytes);
            }, ct).ConfigureAwait(false);
            return;
        } catch (ApiError) when (extra) { throw new SpoiledUpdateException("файл больше обещанного"); } catch (ApiError e) when (e.IsAway && left > 1) { await Task.Delay(1000, ct).ConfigureAwait(false); }
    }
}
