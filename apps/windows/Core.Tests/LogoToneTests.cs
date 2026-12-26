namespace DalyCinema.Core.Tests;

public class LogoToneTests {
    private static byte[] Px(params (byte tone, byte alpha)[] all) => [.. all.SelectMany(p => new[] { p.tone, p.tone, p.tone, p.alpha })];

    [Fact]
    public void Чёрный_знак_становится_белым_а_белый_остаётся() {
        foreach (var tone in (byte[])[0, 255]) {
            var px = Px((tone, 255), (0, 0), (0, 0));
            LogoTone.Lighten(px);
            Assert.Equal(Px((255, 255), (0, 0), (0, 0)), px);
        }
    }
    [Fact]
    public void Буквы_внутри_эмблемы_остаются_видны() {
        var px = Px((0, 255), (255, 255), (0, 0));
        LogoTone.Lighten(px);
        Assert.Equal(255, px[0]);
        Assert.InRange(px[4], 110, 120);
    }
    [Fact]
    public void У_непрозрачной_картинки_фон_уходит() {
        var px = Px((255, 255), (255, 255), (0, 255));
        LogoTone.Lighten(px);
        Assert.Equal(Px((0, 0), (0, 0), (255, 255)), px);
    }
}
