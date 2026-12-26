using DalyCinema.Core;

namespace DalyCinema.Core.Tests;

public class PluginTextTests {
    [Fact] public void ReadsInlineMarks() {
        Assert.Equal([new("Смотрели "), new("вместе", Bold: true), new(" и "), new("дома", Slant: true), new(". имя_файла_здесь")], PluginText.Pieces("Смотрели **вместе** и *дома*. имя_файла_здесь"));
        Assert.Equal([new("сайт", Link: "https://kino.example/a")], PluginText.Pieces("[сайт](https://kino.example/a)"));
        // Ссылка не на сайт — просто слова
        Assert.Equal([new("звонок")], PluginText.Pieces("[звонок](tel:123)"));
        Assert.Equal([new("a**b", Code: true)], PluginText.Pieces("`a**b`"));
        Assert.Equal([new("было", Bold: true, Gone: true)], PluginText.Pieces("**~~было~~**"));
        Assert.Empty(PluginText.Pieces(""));
    }
    [Theory, InlineData(0, 1), InlineData(3, 1), InlineData(7, 5), InlineData(5, 2), InlineData(231, 100), InlineData(0.9, 0.5), InlineData(double.NaN, 1)]
    public void AxisStaysRound(double max, double step) => Assert.Equal(step, PluginText.Step(max), 9);

    /// <summary>`GET /api/recap/years` — голый список чисел</summary>
    [Fact] public void ReadsYears() => Assert.Equal([2025, 2026], Wire.Read<Lossy<int>>("[2025,2026]"));
}
