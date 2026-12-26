using static DalyCinema.Core.Flow;

namespace DalyCinema.Core.Tests;

public class LiveTests {
    private sealed class Clock : Model {
        public int Time { get => Read(field); set => Write(ref field, value); }
        public string Name { get => Read(field); set => Write(ref field, value); } = "а";
    }
    private static Owner Screen(Action build) => new(null, build);

    [Fact]
    public void Следит_только_за_прочитанным() {
        var c = new Clock(); var seen = new List<int>();
        using var o = Screen(() => Effect(() => seen.Add(c.Time)));
        c.Name = "б"; Pulse.Flush();
        c.Time = 5; c.Time = 6; Pulse.Flush();
        c.Time = 6; Pulse.Flush();
        Assert.Equal([0, 6], seen);
    }
    [Fact]
    public void Внешняя_часть_перестроилась_вложенная_не_работает_дважды() {
        var c = new Clock(); var log = new List<string>();
        using var o = Screen(() => Effect(() => { log.Add($"вне {c.Time}"); Effect(() => log.Add($"внутри {c.Time}")); }));
        c.Time = 1; Pulse.Flush();
        Assert.Equal(["вне 0", "внутри 0", "вне 1", "внутри 1"], log);
    }
    [Fact]
    public void Ушедшее_не_откликается_и_убирает_за_собой() {
        var c = new Clock(); var n = 0; var gone = 0;
        var o = Screen(() => Effect(() => { _ = c.Time; n++; OnGone(() => gone++); }));
        c.Time = 1; Pulse.Flush();
        Assert.Equal((2, 1), (n, gone));
        o.Dispose(); c.Time = 2; Pulse.Flush();
        Assert.Equal((2, 2), (n, gone));
    }
    [Fact]
    public void Ключ_прежний_работа_живёт() {
        var c = new Clock(); var stops = 0; var starts = 0;
        using var o = Screen(() => Launch(() => c.Time > 10, (_, ct) => { starts++; ct.Register(() => stops++); return Task.CompletedTask; }));
        c.Time = 5; Pulse.Flush();
        Assert.Equal((1, 0), (starts, stops));
        c.Time = 11; Pulse.Flush();
        Assert.Equal((2, 1), (starts, stops));
    }
    [Fact]
    public void Данное_снаружи_находит_и_нажатие() {
        Owner? button = null;
        using var o = Screen(() => With("наружное", () => { button = Owner.Now; return 0; }));
        Assert.Null(Maybe<string>());
        Assert.Equal("наружное", button!.Do(() => Here<string>()));
    }
    [Fact]
    public void Посчитанное_сообщает_только_о_другом() {
        var c = new Clock(); var n = 0;
        using var o = Screen(() => { var even = Memo(() => c.Time % 2 == 0); Effect(() => { _ = even.Value; n++; }); });
        c.Time = 2; Pulse.Flush();
        c.Time = 3; Pulse.Flush();
        Assert.Equal(2, n);
    }
    [Fact]
    public void Список_и_словарь() {
        var l = new LiveList<int>(); var m = new LiveMap<string, bool?>(); var n = 0;
        using var o = Screen(() => Effect(() => { _ = l.Count; _ = m["а"]; n++; }));
        l.Set([1, 2]); m["а"] = true; Pulse.Flush();
        l.Set([1, 2]); m["а"] = true; l.Remove(7); Pulse.Flush();
        Assert.Equal(2, n);
        m["а"] = null; Pulse.Flush();
        Assert.Equal((3, 0), (n, m.Count));
    }
    [Fact]
    public void Круг_обрывается_ошибкой() {
        var c = new Clock();
        using var o = Screen(() => Effect(() => { if (c.Time > 0) c.Time++; }));
        c.Time = 1;
        Assert.Throws<InvalidOperationException>(Pulse.Flush);
    }
}
