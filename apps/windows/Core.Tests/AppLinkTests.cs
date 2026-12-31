namespace DalyCinema.Core.Tests;

public class AppLinkTests {
    [Fact] public void Places() {
        Assert.Equal(new AppLink.Title("a-1"), AppLink.Parse("dalycinema://title/a-1"));
        Assert.Equal(new AppLink.Play("a"), AppLink.Parse("dalycinema://play/a"));
        Assert.Equal(new AppLink.Play("a", "e_2", 754_000), AppLink.Parse("DalyCinema://play/a?episode=e_2&t=754&server=https%3A%2F%2Fcinema.example"));
        Assert.Equal(new AppLink.Play("a", At: 0), AppLink.Parse("dalycinema://play/a?t=0"));
        foreach (var s in new[] { "dalycinema://title/a/b", "dalycinema://title/..%2Fme", "dalycinema://title", "dalycinema://play/a?episode=..%2Fx", "https://title/a", "dalycinema://watch/a?room=b" }) Assert.Null(AppLink.Parse(s));
        foreach (var t in new[] { "-5", "1.5", "x", "", "99999999999999999999" }) Assert.Equal(new AppLink.Play("a"), AppLink.Parse($"dalycinema://play/a?t={t}"));
    }
    [Fact] public void Server() {
        var mine = new Uri("https://cinema.example");
        foreach (var s in new[] { "", "?server=https%3A%2F%2Fcinema.example", "?server=https://CINEMA.example/", "?server=http%3A%2F%2Fcinema.example:80" }) Assert.False(AppLink.Elsewhere("dalycinema://title/a" + s, mine), s);
        foreach (var s in new[] { "?server=https%3A%2F%2Fother.example", "?server=https%3A%2F%2Fcinema.example%3A8500", "?server=", "?server=cinema.example" }) Assert.True(AppLink.Elsewhere("dalycinema://title/a" + s, mine), s);
    }
}
