namespace DalyCinema.Core.Tests;

/// <summary>Те же случаи, что в apps/web/tests/cookies.test.ts: сайт и приложение обязаны понимать выгрузку одинаково</summary>
public class CookiesTests {
    private static readonly Date now = At("2026-12-23T00:00:00Z"), later = At("2027-06-01T00:00:00Z");
    private static readonly long soon = later.ToUnixTimeSeconds();
    private static CookieTaken Take(string text, params string[] hosts) => Cookies.Take(Cookies.Read(text), hosts.Length > 0 ? hosts : ["films.example"], now);
    private static string Line(string text, params string[] hosts) { try { return Take(text, hosts).Line; } catch (CookieError e) { return e.Problem.Raw(); } }
    private static string From(string domain, string name = "sid", string value = "1", long? expires = null) => $"{domain}\tTRUE\t/\tTRUE\t{expires ?? soon}\t{name}\t{value}";

    private static readonly string file = string.Join('\n',
        "# Netscape HTTP Cookie File", "# http://curl.haxx.se/rfc/cookie_spec.html", "",
        $".films.example\tTRUE\t/\tTRUE\t{soon}\tsid\tabc=1",
        $"#HttpOnly_.films.example\tTRUE\t/forum/\tTRUE\t{soon}\tsession\t0-42-x",
        ".films.example\tTRUE\t/\tFALSE\t0\tlang\tru",
        $".bank.example\tTRUE\t/\tTRUE\t{soon}\tmoney\tsecret");

    [Fact] public void CookiesTxt() {
        Assert.Equal(new CookieTaken("sid=abc=1; session=0-42-x; lang=ru", ["sid", "session", "lang"], "films.example", later, 0), Take(file));
        Assert.Equal("sid=abc=1; session=0-42-x; lang=ru", Line("\uFEFF" + file.Replace("\n", "\r\n")));
        Assert.Equal("sid=abc=1; session=0-42-x; lang=ru", Line(file.Replace("\t", "   ")));
    }
    [Fact] public void Json() {
        Assert.Equal("sid=a", Line($$"""[{"domain":".films.example","name":"sid","value":"a","path":"/","expirationDate":{{soon}}.5,"httpOnly":true},{"domain":"bank.example","name":"x","value":"y"}]"""));
        Assert.Equal("sid=b", Line($$"""[{"Host raw":"https://.films.example/","Name raw":"sid","Path raw":"/","Content raw":"b","Expires raw":"{{soon}}"}]"""));
        Assert.Equal("sid=c", Line("""{"cookies":[{"name":"sid","value":"c","domain":"www.films.example","path":"/","expires":-1}],"origins":[]}"""));
        Assert.Equal("sid=d; lang=ru", Line("""{"sid":"d","lang":"ru"}"""));
    }
    [Fact] public void Tables() {
        Assert.Equal("sid=a; lang=ru", Line("sid\ta\t.films.example\t/\t2027-06-01T00:00:00.000Z\t4\t✓\nlang\tru\tfilms.example\t/\tSession\t6"));
        Assert.Equal("sid=a,b", Line("Domain,Name,Value,Expires\nfilms.example,sid,\"a,b\",2027-06-01"));
        Assert.Equal("sid=a\"b", Line("name;value;domain\nsid;\"a\"\"b\";films.example"));
        Assert.Equal("alien", Line("Name\tValue\tDomain\nsid\ta\tother.example"));
    }
    [Fact] public void Headers() {
        Assert.Equal("sid=a; lang=ru", Line("Cookie: sid=a; lang=ru"));
        Assert.Equal("sid=a=b; lang=ru", Line("sid=a=b;lang=ru;"));
        Assert.Equal("sid=a", Line("Set-Cookie: sid=a; Domain=.films.example; Path=/; HttpOnly\nset-cookie: old=1; Domain=films.example; Expires=Thu, 01 Jan 2026 00:00:00 GMT"));
        Assert.Equal("stale", Line("Set-Cookie: old=1; Domain=films.example; Expires=Thu, 01-Jan-2026 00:00:00 GMT"));
    }
    [Fact] public void OnlyThisSite() {
        foreach (var d in new[] { "evilfilms.example", "films.example.evil.example", "example", "a.films.example" }) Assert.Equal("alien", Line(From(d)));
        Assert.Equal("sid=1", Line(From(".films.example"), "www.films.example"));
        Assert.Equal("sid=1", Line(From("a.films.example"), "*.films.example"));
        Assert.Equal("sid=1", Line(From("localhost"), "localhost:8080"));
        var both = string.Join('\n', From("films.example", "sid", "a"), From("films.example", "b"), From("mirror.example", "sid", "z"));
        Assert.Equal("sid=a; b=1", Line(both, "mirror.example", "films.example"));
    }
    [Fact] public void Terms() {
        Assert.Equal("stale", Line(From("films.example", expires: 1000)));
        var t = Take(From("films.example", "old", expires: 1000) + "\n" + From("films.example"));
        Assert.True(t.Names == ["sid"] && t.Expired == 1);
        Assert.Equal("sid=near", Line(From("www.films.example", "sid", "near") + "\n" + From(".films.example", "sid", "far")));
        // Срок «навсегда» дальше календаря
        Assert.Equal("sid=1", Line(From("films.example", expires: 99_999_999_999_999_999)));
    }
    [Fact] public void NotCookies() {
        foreach (var x in new[] { "", "просто текст", "[]", """{"a":1}""", "<html></html>" }) Assert.Equal("none", Line(x));
        Assert.Equal("none", Line("""[{"name":"a\r\nX: 1","value":"1"},{"name":"b","value":"1\r\nX: 1"}]"""));
    }
    [Fact] public void ValuesStayOutOfLogs() {
        Assert.DoesNotContain("abc", $"{Take(file)} {string.Join(' ', Cookies.Read(file))}");
    }
}
