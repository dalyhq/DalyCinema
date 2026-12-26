using System.Security.Cryptography;
using System.Text;

namespace DalyCinema.Core.Tests;

/// <summary>Обновление: что новее, чему верить, когда спрашивать</summary>
public sealed class UpdatesTests : IDisposable {
    private readonly RSA rsa = RSA.Create(2048), other = RSA.Create(2048);
    private readonly DirectoryInfo folder = Directory.CreateTempSubdirectory("dalycinema");
    private readonly byte[] setup = [.. Enumerable.Range(0, 300_000).Select(i => (byte)(i * 7 + i / 251))];
    private static readonly AppRelease mine = new("1.1", 202612241830);
    private string Key => rsa.ExportSubjectPublicKeyInfoPem();
    public void Dispose() { rsa.Dispose(); other.Dispose(); folder.Delete(true); }

    private AppFile Release(string file = "DalyCinema-1.2-202612260900.exe", byte[]? data = null, RSA? by = null) {
        var sum = Convert.ToHexStringLower(SHA256.HashData(data ?? setup));
        return new("windows", file, (data ?? setup).Length, sum, Sign($"{file}\n{sum}", by));
    }
    private string Sign(string what, RSA? by = null) => Convert.ToBase64String((by ?? rsa).SignData(Encoding.UTF8.GetBytes(what), HashAlgorithmName.SHA256, RSASignaturePadding.Pkcs1));

    [Theory]
    [InlineData("1.10", 1, "1.9", 9, true), InlineData("1.9", 9, "1.10", 1, false), InlineData("2", 1, "1.99.99", 1, true)]
    [InlineData("1.1", 2, "1.1.0", 1, true), InlineData("1.1.0", 1, "1.1", 1, false), InlineData("1.1", 1, "1.1.0", 1, false), InlineData("1.1.1", 0, "1.1", 5, true)]
    // Номер сборки — число, а не строка
    [InlineData("1.1", 999999999999999999, "1.1", 202612241830, true), InlineData("1.1", 9, "1.1", 10, false)]
    public void Newer(string a, long x, string b, long y, bool newer) => Assert.Equal(newer, AppRelease.Of(a, x)!.Newer(AppRelease.Of(b, y)!));

    [Fact] public void ReadsNameOnlyOfInstaller() {
        Assert.Equal(new("1.10", 202612260900), AppRelease.Named("DalyCinema-1.10-202612260900.exe"));
        string[] bad = ["DalyCinema-1.2.exe", "DalyCinema-1.2-1.dmg", "DalyCinema-Quest-1.2-1.exe", "../DalyCinema-1.2-1.exe", "DalyCinema-1.2-1.exe\n", "DalyCinema-1.2-1.exe.exe", "DalyCinema-1.2-1234567890123456789.exe",
            "DalyCinema-1.2-1.exe?x", "DalyCinema-1..2-1.exe", "DalyCinema-١.2-1.exe", "dalycinema-1.2-1.exe", "DalyCinema-1.2.3.4.5-1.exe", ""];
        Assert.All(bad, f => Assert.Null(AppRelease.Named(f)));
        Assert.Null(AppRelease.Of("", 1)); Assert.Null(AppRelease.Of("1.2-beta", 1));
    }

    [Fact] public void ReadsAnswerOfOldAndNewServer() {
        var old = Read<AppsInfo>("""{"apps":[{"platform":"windows","version":"1.2","build":"202612260900","sizeBytes":5,"file":"DalyCinema-1.2-202612260900.exe","publishedAt":"2026-12-26T09:00:00Z","minOs":"10"},{"platform":"новая"}],"appStore":null}""");
        Assert.Equal([new("windows", "DalyCinema-1.2-202612260900.exe", 5)], old.Apps);
        var now = Read<AppsInfo>("""{"apps":[{"platform":"windows","sizeBytes":5,"file":"a","sha256":"00","signature":null}],"appStore":null}""");
        Assert.Equal([new("windows", "a", 5, "00")], now.Apps);
        var memo = new UpdateMemo("http://a/", At("2026-12-26T09:00:00Z"), Release());
        Assert.Equal(memo, Read<UpdateMemo>(Encoding.UTF8.GetString(Wire.Write(memo))));
    }

    [Fact] public void PicksNewestAndPrefersSigned() {
        AppFile? Pick(params AppFile[] all) => Updates.Pick(all, mine, Key);
        Assert.Null(Pick());
        // Своё же, старое и чужая система
        Assert.Null(Pick(Release("DalyCinema-1.1-202612241830.exe"), Release("DalyCinema-1.0-202712241830.exe"), Release() with { Platform = "macos" }));
        var (two, three) = (Release(), Release("DalyCinema-1.10-1.exe"));
        Assert.Equal(three, Pick(two, three)); Assert.Equal(three, Pick(three, two));
        var bare = Release("DalyCinema-9.0-1.exe") with { Signature = null };
        Assert.Equal(two, Pick(bare, two)); Assert.Equal(two, Pick(two, bare));
        Assert.Equal(bare, Pick(bare));
        Assert.Equal("DalyCinema-1.1-202612241831.exe", Pick(Release("DalyCinema-1.1-202612241831.exe"))?.File);
    }

    [Fact] public void TrustsOnlyOwnSignature() {
        var good = Release();
        Assert.True(Updates.Signed(good, Key));
        Assert.True(Updates.Signed(good, Convert.ToBase64String(rsa.ExportSubjectPublicKeyInfo())));
        // Сумма заглавными — та же сумма: подписана она строчными
        Assert.True(Updates.Signed(good with { Sha256 = good.Sha256!.ToUpperInvariant() }, Key));
        // Старому файлу новое имя не приделать
        Assert.False(Updates.Signed(good with { File = "DalyCinema-1.3-202612260900.exe" }, Key));
        Assert.False(Updates.Signed(good with { Sha256 = new string('0', 64) }, Key));
        Assert.False(Updates.Signed(Release(by: other), Key));
        Assert.False(Updates.Signed(good with { Signature = Sign($"{good.File}\n{good.Sha256}\n") }, Key));
        Assert.All(new[] { null, "", "не base64", "AAAA" }, s => Assert.False(Updates.Signed(good with { Signature = s }, Key)));
        Assert.All(new[] { null, "", "00", new string('z', 64) }, s => Assert.False(Updates.Signed(good with { Sha256 = s }, Key)));
        Assert.All(new[] { "", "мусор", "-----BEGIN PUBLIC KEY-----\nAAAA\n-----END PUBLIC KEY-----" }, k => Assert.False(Updates.Signed(good, k)));
    }
    /// <summary>Вшитый ключ читается: с испорченным приложение молча перестало бы обновляться</summary>
    [Fact] public void OwnKeyIsKey() {
        using var k = RSA.Create();
        k.ImportFromPem(Updates.Key);
        Assert.True(k.KeySize >= 2048);
        Assert.DoesNotContain("PRIVATE", Updates.Key);
    }

    [Fact] public void AsksOncePerSixHours() {
        var now = At("2026-12-26T12:00:00Z");
        Assert.True(Updates.Due(null, "http://a/", now));
        var was = new UpdateMemo("http://a/", now);
        Assert.False(Updates.Due(was, "http://a/", now.AddHours(5.9)));
        Assert.True(Updates.Due(was, "http://a/", now.AddHours(6)));
        Assert.True(Updates.Due(was, "http://b/", now));
        Assert.True(Updates.Due(was, "http://a/", now.AddDays(-1)));
    }

    // Скачивание

    private Task<FileStream> Take(Server server, AppFile f, Action<double>? moved = null) => Updates.Take(new Api(server.Base, "t"), f, mine, Key, folder.FullName, moved ?? (_ => { }));
    private Server Giving(byte[] data) => new(async x => { x.Response.ContentLength64 = data.Length; await x.Response.OutputStream.WriteAsync(data); x.Response.Close(); });

    [Fact] public async Task TakesAndHolds() {
        using var server = Giving(setup);
        var last = 0d;
        using (var held = await Take(server, Release(), p => last = p)) {
            Assert.Equal(["GET /api/apps/DalyCinema-1.2-202612260900.exe"], server.Asked);
            Assert.Equal(1, last);
            Assert.Equal(["DalyCinema-1.2-202612260900.exe"], folder.GetFiles().Select(f => f.Name));
            Assert.Equal(setup, File.ReadAllBytes(held.Name));
            // Пока держим, переписать проверенное нельзя; удалить не даёт только Windows
            Assert.ThrowsAny<IOException>(() => File.OpenWrite(held.Name).Dispose());
            if (OperatingSystem.IsWindows()) { Assert.ThrowsAny<IOException>(() => File.Delete(held.Name)); Assert.ThrowsAny<IOException>(() => File.Move(held.Name, held.Name + "2")); Assert.ThrowsAny<IOException>(() => Directory.Move(folder.FullName, folder.FullName + "2")); }
        }
    }
    [Fact] public async Task RefusesSpoiled() {
        var evil = (byte[])setup.Clone(); evil[^1] ^= 1;
        using (var server = Giving(evil)) await Assert.ThrowsAsync<SpoiledUpdateException>(() => Take(server, Release()));
        using (var server = Giving([.. setup, 0])) await Assert.ThrowsAsync<SpoiledUpdateException>(() => Take(server, Release()));
        using (var server = Giving(setup[..^1])) await Assert.ThrowsAsync<SpoiledUpdateException>(() => Take(server, Release()));
        Assert.DoesNotContain(folder.GetFiles(), f => f.Extension == ".exe");
    }
    [Fact] public async Task DoesNotEvenDownloadUntrusted() {
        using var server = Giving(setup);
        await Assert.ThrowsAsync<SpoiledUpdateException>(() => Take(server, Release() with { Signature = null }));
        await Assert.ThrowsAsync<SpoiledUpdateException>(() => Take(server, Release(by: other)));
        // Подпись наша, но файл старый: назад не откатываемся
        await Assert.ThrowsAsync<SpoiledUpdateException>(() => Take(server, Release("DalyCinema-1.0-202712241830.exe")));
        await Assert.ThrowsAsync<SpoiledUpdateException>(() => Take(server, Release("DalyCinema-1.1-202612241830.exe")));
        Assert.Empty(server.Asked);
    }
    [Fact] public async Task ContinuesAfterBreak() {
        var n = 0;
        using var server = new Server(async x => {
            x.Response.Headers["ETag"] = "\"one\"";
            if (n++ == 0) { x.Response.ContentLength64 = setup.Length; await x.Response.OutputStream.WriteAsync(setup.AsMemory(0, 100_000)); await Task.Delay(100); x.Response.Abort(); return; }
            var from = int.Parse(x.Request.Headers["Range"]![6..^1]);
            (x.Response.StatusCode, x.Response.ContentLength64) = (206, setup.Length - from);
            x.Response.Headers["Content-Range"] = $"bytes {from}-{setup.Length - 1}/{setup.Length}";
            await x.Response.OutputStream.WriteAsync(setup.AsMemory(from)); x.Response.Close();
        });
        using var held = await Take(server, Release());
        Assert.Equal(2, n);
    }
    [Fact] public async Task MissingFileIsAnswerOfServer() {
        using var server = new Server(x => x.Json("""{"error":{"code":"not_found","message":"нет"}}""", 404));
        Assert.True((await Assert.ThrowsAsync<ApiError.Server>(() => Take(server, Release()))).IsNotFound);
        Assert.Single(server.Asked);
    }
}
