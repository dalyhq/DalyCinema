namespace DalyCinema.Core;

/// <summary>
/// Логотип студии одним светлым тоном: приходят и чёрные, и цветные, и белые. Самое тёмное в нём становится белым, остальное тем серее, чем сильнее отличается.
/// Закрасить всё одним цветом нельзя: эмблема с буквами внутри стала бы сплошным пятном. У непрозрачной картинки фон убирается.
/// </summary>
public static class LogoTone {
    /// <summary>`px` — BGRA без умножения на прозрачность; на выходе — с умножением, как ждёт WriteableBitmap</summary>
    public static void Lighten(Span<byte> px) {
        /* Яркость без учёта прозрачности, 0…1 */
        static float Light(ReadOnlySpan<byte> p) => (0.3f * p[2] + 0.59f * p[1] + 0.11f * p[0]) / 255;
        float dark = 1, top = 0; var solid = 0;
        for (var i = 0; i + 3 < px.Length; i += 4) if (px[i + 3] > 200) { var l = Light(px[i..]); solid++; dark = Math.Min(dark, l); top = Math.Max(top, l); }
        float? plate = px.Length >= 4 && solid > px.Length / 4 * 9 / 10 ? Light(px) : null;
        var range = Math.Max(0.5f, top - dark);
        for (var i = 0; i + 3 < px.Length; i += 4) {
            var (a, l) = (px[i + 3], Light(px[i..]));
            var (alpha, tone) = plate is { } p ? (a * Math.Min(1, Math.Abs(l - p) / range), 1f) : (a, 1 - 0.55f * Math.Clamp((l - dark) / range, 0, 1));
            px[i] = px[i + 1] = px[i + 2] = (byte)(alpha * tone);
            px[i + 3] = (byte)alpha;
        }
    }
}
