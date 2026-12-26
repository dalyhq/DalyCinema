namespace DalyCinema.Core.Tests;

public class NotifyTests {
    private static Me Me(NotifySettings? notify = null, bool requests = true) {
        var me = Read<Me>($$$"""{"id":"u","name":"М","roles":["viewer"],"settings":{},"features":{"downloads":true,"requests":{{{(requests ? "true" : "false")}}}}}""");
        return me with { Settings = me.Settings with { Notify = notify } };
    }
    private static Notice Notice(string id, NoticeKind kind = NoticeKind.Episode, string at = "2026-12-20T10:00:00Z", bool read = false) => new(id, kind, "Т", "", "/title/t", At(at), Read: read);
    private static readonly Date noon = At("2026-12-20T12:00:00Z");

    /// <summary>Пояс человека, а не устройства; концы одинаковые — тихих часов нет</summary>
    [Fact] public void QuietHours() {
        static bool Quiet(string s, QuietHours q) => q.Covers(At($"2026-12-20T{s}:00Z"));
        // Токио впереди на девять часов
        var night = new QuietHours("23:00", "08:00", Zone: "Asia/Tokyo");
        Assert.Equal([false, true, true, false], new[] { "13:59", "14:00", "22:59", "23:00" }.Select(s => Quiet(s, night)));
        var byOffset = new QuietHours("13:00", "15:00", Zone: "нет такого", Offset: 60);
        Assert.Equal([false, true, false], new[] { "11:59", "12:30", "14:00" }.Select(s => Quiet(s, byOffset)));
        Assert.False(Quiet("10:00", new("10:00", "10:00", Zone: "UTC")));
    }
    [Fact] public void FreshOnly() {
        var old = Notice("a");
        Notice[] all = [Notice("c", at: "2026-12-20T11:00:00Z"), old, Notice("b", read: true), Notice("d", NoticeKind.Request), Notice("e", NoticeKind.Friend)];
        IEnumerable<string> Ids(Me me, params string[] shown) => Notify.Fresh(all, me, shown.ToHashSet(), noon).Select(n => n.Id);
        Assert.Equal(["a", "d", "e", "c"], Ids(Me()));
        // Уже показанное не повторяем, а дополненное сервером — новость
        Assert.Equal(["d", "e", "c"], Ids(Me(), old.Trace));
        Assert.Equal(["a", "d", "e", "c"], Ids(Me(), (old with { At = noon }).Trace));
        // Выключенное человеком и модуль, которого нет
        Assert.Equal(["a", "c"], Ids(Me(new(Off: ["friend"]), requests: false)));
        Assert.Empty(Ids(Me(new(Quiet: new("11:00", "13:00", Zone: "UTC")))));
    }
    [Fact] public void NotAllAtOnce() {
        var all = Enumerable.Range(0, 21).Select(n => Notice($"n{n}", at: $"2026-12-20T10:{n:00}:00Z"));
        Assert.Equal(Enumerable.Range(13, 8).Select(n => $"n{n}"), Notify.Fresh(all, Me(), new HashSet<string>(), noon).Select(n => n.Id));
    }
}
