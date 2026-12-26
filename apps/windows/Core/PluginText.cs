using System.Text.RegularExpressions;

namespace DalyCinema.Core;

/// <summary>Кусок строки с одним видом. Link — только сайт: http или https</summary>
public sealed record PluginPiece(string Text, bool Bold = false, bool Gone = false, bool Code = false, bool Slant = false, string? Link = null);

/// <summary>Текст и числа блоков плагина до рисования</summary>
public static partial class PluginText {
    // Из разметки — только то, что бывает внутри строки
    [GeneratedRegex(@"\[([^\]\n]+)]\(([^)\s]+)\)|\*\*(.+?)\*\*|~~(.+?)~~|`([^`\n]+)`|(?<![\p{L}\p{N}*])\*([^*\n]+)\*|(?<![\p{L}\p{N}_])_([^_\n]+)_(?![\p{L}\p{N}])")]
    private static partial Regex Mark { get; }

    public static IReadOnlyList<PluginPiece> Pieces(string text) { var all = new List<PluginPiece>(); Read(text, new(""), all); return all; }
    private static void Read(string s, PluginPiece look, List<PluginPiece> all) {
        var at = 0;
        foreach (Match m in Mark.Matches(s)) {
            if (m.Index > at) all.Add(look with { Text = s[at..m.Index] });
            at = m.Index + m.Length;
            string? Part(int n) => m.Groups[n] is { Success: true, Value: { Length: > 0 } v } ? v : null;
            if (Part(1) is { } words) Read(words, Uri.TryCreate(Part(2), UriKind.Absolute, out var u) && u.Scheme is "http" or "https" ? look with { Link = u!.AbsoluteUri } : look, all);
            else if (Part(3) is { } bold) Read(bold, look with { Bold = true }, all);
            else if (Part(4) is { } gone) Read(gone, look with { Gone = true }, all);
            else if (Part(5) is { } code) all.Add(look with { Text = code, Code = true });
            else Read(Part(6) ?? Part(7) ?? "", look with { Slant = true }, all);
        }
        if (at < s.Length) all.Add(look with { Text = s[at..] });
    }

    /// <summary>Круглые отметки оси: 1, 2 или 5 на степень десяти, не больше трёх промежутков</summary>
    public static double Step(double max) {
        if (!(max > 0) || !double.IsFinite(max)) return 1;
        var ten = Math.Pow(10, Math.Floor(Math.Log10(max / 3)));
        foreach (var k in (double[])[1, 2, 5]) if (max / (k * ten) <= 3) return k * ten;
        return 10 * ten;
    }
    public static string Number(double n) => n.ToString("#,0.##", Lang.Culture);
}
