namespace DalyCinema.Core.Tests;

public class TrayIconTests {
    private static byte Alpha(byte[] icon, int size, int x, int y) => icon[40 + ((size - 1 - y) * size + x) * 4 + 3];

    [Theory, InlineData(16), InlineData(20), InlineData(32)]
    public void Знак_на_месте_углы_пустые(int size) {
        var i = TrayIcon.Draw(size, 0xF7A43A, true, false);
        Assert.Equal(40 + size * size * 4 + (size + 31) / 32 * 4 * size, i.Length);
        Assert.Equal(0, Alpha(i, size, 0, 0)); Assert.Equal(0, Alpha(i, size, size - 1, size - 1));
        // Луч — в середине слева, цвет — B, G, R
        Assert.Equal(255, Alpha(i, size, size * 45 / 100, size / 2));
        Assert.Equal([0x3A, 0xA4, 0xF7], i[40..43]);
    }
    [Fact]
    public void Без_связи_бледнее_а_беда_видна_формой() {
        var (on, off, trouble) = (TrayIcon.Draw(32, 0, true, false), TrayIcon.Draw(32, 0, false, false), TrayIcon.Draw(32, 0, false, true));
        Assert.True(Alpha(off, 32, 14, 16) is > 100 and < 130);
        Assert.Equal(255, Alpha(trouble, 32, 14, 16));
        // Там, где у объектива пусто, — черта восклицания
        var (x, y) = ((int)((84 - 9) / 85.0 * 32), (int)((30 - 7.5) / 85 * 32));
        Assert.Equal(0, Alpha(on, 32, x, y)); Assert.Equal(255, Alpha(trouble, 32, x, y));
    }
}
