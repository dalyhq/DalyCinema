namespace DalyCinema.Core;

/// <summary>
/// Значок у часов — знак «Проектор» из design/brand/glyph.svg, нарисованный точно под размер в точках: готовая картинка в 16 точек расплылась бы.
/// Не на связи — бледный, нужен человек — вместо объектива восклицание.
/// </summary>
public static class TrayIcon {
    /// <summary>Тот самый кусок .ico, который ждёт CreateIconFromResourceEx: заголовок, точки BGRA снизу вверх, пустая маска</summary>
    public static byte[] Draw(int size, uint rgb, bool alive, bool trouble) {
        var mask = (size + 31) / 32 * 4 * size;
        var o = new byte[40 + size * size * 4 + mask];
        void Put(int at, int v) => BitConverter.TryWriteBytes(o.AsSpan(at), v);
        Put(0, 40); Put(4, size); Put(8, size * 2); Put(12, 1 | 32 << 16); Put(20, size * size * 4);
        for (var y = 0; y < size; y++) for (var x = 0; x < size; x++) {
            var at = 40 + ((size - 1 - y) * size + x) * 4;
            var a = Cover((x + 0.5) / size, (y + 0.5) / size, size, trouble) * (alive || trouble ? 1 : 0.45);
            (o[at], o[at + 1], o[at + 2], o[at + 3]) = ((byte)rgb, (byte)(rgb >> 8), (byte)(rgb >> 16), (byte)Math.Round(a * 255));
        }
        return o;
    }
    /// <summary>Насколько точка закрыта знаком, 0…1. Поля у знака убраны: у часов каждая точка на счету</summary>
    private static double Cover(double u, double v, int size, bool trouble) {
        const double from = 9, side = 85;
        var (x, y) = (from + u * side, 50 + (v - 0.5) * side);
        var far = Math.Min(Line(x, y, 19, 25, 75) - 5.25, Triangle(x, y) - 4);
        far = Math.Min(far, trouble ? Math.Min(Line(x, y, 84, 27, 55) - 5.25, double.Hypot(x - 84, y - 73) - 6) : double.Hypot(x - 82, y - 50) - 7.5);
        return Math.Clamp(0.5 - far * size / side, 0, 1);
    }
    private static double Line(double x, double y, double at, double top, double bottom) => double.Hypot(x - at, y - Math.Clamp(y, top, bottom));
    /// <summary>Расстояние до луча M35 31L35 69L66 50Z, внутри — отрицательное</summary>
    private static double Triangle(double x, double y) {
        ReadOnlySpan<(double x, double y)> p = [(35, 31), (66, 50), (35, 69)];
        var (far, inside) = (double.MaxValue, true);
        for (var i = 0; i < 3; i++) {
            var (a, b) = (p[i], p[(i + 1) % 3]);
            var (dx, dy, px, py) = (b.x - a.x, b.y - a.y, x - a.x, y - a.y);
            var t = Math.Clamp((px * dx + py * dy) / (dx * dx + dy * dy), 0, 1);
            far = Math.Min(far, double.Hypot(px - dx * t, py - dy * t));
            inside &= dx * py - dy * px >= 0;
        }
        return inside ? -far : far;
    }
}
