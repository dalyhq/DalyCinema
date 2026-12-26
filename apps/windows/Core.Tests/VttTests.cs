namespace DalyCinema.Core.Tests;

public class VttTests {
    [Fact] public void ParsesCuesSettingsAndMarkup() {
        var cues = Vtt.Parse(string.Join("\r\n", "\uFEFFWEBVTT", "", "STYLE", "::cue { color: red }", "", "NOTE просто заметка", "", "1", "00:01.500 --> 00:03.000",
            "Мио <i>помнит</i> всех &amp; <b.loud>всё</b>", "", "01:00:00.000 --> 01:00:02.250 line:5% align:center", "Песня", "в две строки", "", "мусор --> 00:10.000", "нет времени"));
        Assert.Equal(2, cues.Count);
        Assert.True(cues[0] is { StartMs: 1500, EndMs: 3000, Top: false });
        Assert.Equal("Мио помнит всех & всё", cues[0].Text);
        Assert.Equal("помнит", cues[0].Runs.First(r => r.Italic).Text);
        Assert.Equal("всё", cues[0].Runs.First(r => r.Bold).Text);
        Assert.Equal(new Cue(3_600_000, 3_602_250, [new("Песня\nв две строки")], Top: true), cues[1]);
    }
    [Fact] public void ActiveCuesOverlap() {
        Cue[] c = [new(0, 5000, []), new(1000, 2000, []), new(6000, 7000, [])];
        Assert.Equal([2, 1, 0], new[] { 1500, 2000, 5500 }.Select(ms => Vtt.Active(c, ms).Count));
        Assert.Empty(Vtt.Active([], 0));
    }
    [Fact] public void PartsOverlapWithoutRepeats() {
        static Cue Cue(int from, string text) => new(from, from + 1000, [new(text)]);
        Cue[] a = [Cue(0, "раз"), Cue(9000, "два")], b = [Cue(9000, "два"), Cue(9000, "вывеска"), Cue(12_000, "три")];
        Assert.Equal(["раз", "два", "вывеска", "три"], Vtt.Merge(b, a).Select(c => c.Text));
        Assert.Equal(4, Vtt.Merge(a, b).Count);
    }
    [Fact] public void SkipsEmptyAndBackwards() => Assert.Empty(Vtt.Parse("WEBVTT\n\n00:05.000 --> 00:04.000\nназад\n\n00:06.000 --> 00:07.000\n<i></i>\n"));
    [Fact] public void TimeAndPlace() {
        Assert.Equal([62_345, 3_723_000, null, null, null], new[] { "01:02,345", " 1:02:03 ", "5", "а:01", "0:NaN" }.Select(Vtt.Time));
        Assert.Equal([true, false, true, false, false], new[] { "10%,start", "90%", "0", "-1", "" }.Select(line => Vtt.Parse($"0:01.000 --> 0:02.000 line:{line}\nа")[0].Top));
    }
}
