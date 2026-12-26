using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;

namespace DalyCinema.Core;

/// <summary>Реплика субтитров: текст с курсивом и полужирным, место на кадре. `Top` — песни и надписи сверху</summary>
public sealed record Cue(int StartMs, int EndMs, Lossy<Cue.Run> Runs, bool Top = false) {
    public sealed record Run(string Text, bool Italic = false, bool Bold = false);
    public string Text => string.Concat(Runs.Select(r => r.Text));
}

/// <summary>Разбор WebVTT. Чужие и битые блоки пропускаются, остальные реплики живут</summary>
public static partial class Vtt {
    private static IReadOnlyList<Cue> Sorted(IEnumerable<Cue> cues) => [.. cues.OrderBy(c => c.StartMs).ThenBy(c => c.EndMs)];
    [GeneratedRegex(@"[\s\p{Z}]+")] private static partial Regex Gap { get; }

    public static IReadOnlyList<Cue> Parse(string source) {
        var lines = source.Replace("\r\n", "\n").Replace('\r', '\n').Replace("\uFEFF", "").Split('\n');
        var cues = new List<Cue>();
        for (var i = 0; i < lines.Length;) {
            var line = lines[i++];
            var arrow = line.IndexOf("-->", StringComparison.Ordinal);
            if (arrow < 0 || Time(line[..arrow]) is not { } start) continue;
            string[] rest = [.. Gap.Split(line[(arrow + 3)..]).Where(s => s.Length > 0)];
            if (rest.Length == 0 || Time(rest[0]) is not { } end) continue;
            var from = i;
            while (i < lines.Length && !string.IsNullOrWhiteSpace(lines[i])) i++;
            if (end <= start) continue;
            var runs = Markup(string.Join('\n', lines[from..i]));
            if (runs.Any(r => !string.IsNullOrWhiteSpace(r.Text))) cues.Add(new(start, end, runs, IsTop(rest[1..])));
        }
        return Sorted(cues);
    }

    /// <summary>Куски субтитров захватывают немного прошлого: повторы на стыке выбрасываются</summary>
    public static IReadOnlyList<Cue> Merge(IReadOnlyList<Cue> a, IReadOnlyList<Cue> b) { var known = a.ToHashSet(); return Sorted(a.Concat(b.Where(c => !known.Contains(c)))); }

    /// <summary>Реплики, видимые в этот момент. Список отсортирован по началу</summary>
    public static IReadOnlyList<Cue> Active(IReadOnlyList<Cue> cues, int ms) {
        var (lo, hi) = (0, cues.Count);
        while (lo < hi) { var m = (lo + hi) / 2; if (cues[m].StartMs <= ms) lo = m + 1; else hi = m; }
        var o = new List<Cue>();
        for (var i = Math.Max(0, lo - 64); i < lo; i++) if (cues[i].EndMs > ms) o.Add(cues[i]);
        return o;
    }

    public static int? Time(string s) {
        var parts = s.Trim().Replace(',', '.').Split(':', StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length is not (2 or 3) || Number(parts[^1]) is not { } sec) return null;
        long minutes = 0;
        foreach (var p in parts[..^1]) if (Whole(p) is { } n) minutes = minutes * 60 + n; else return null;
        return minutes * 60_000 + Math.Floor(sec * 1000 + 0.5) is var ms and >= int.MinValue and <= int.MaxValue ? (int)ms : null;
    }
    private static double? Number(string s) => double.TryParse(s, NumberStyles.Float, CultureInfo.InvariantCulture, out var n) && double.IsFinite(n) ? n : null;
    private static int? Whole(string s) => int.TryParse(s, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out var n) ? n : null;

    private static bool IsTop(string[] settings) {
        foreach (var s in settings.Where(s => s.StartsWith("line:", StringComparison.Ordinal))) {
            var v = s[5..].Split(',', StringSplitOptions.RemoveEmptyEntries).FirstOrDefault() ?? "";
            if (v.EndsWith('%')) return (Number(v[..^1]) ?? 100) < 50;
            if (Whole(v) is { } line) return line is >= 0 and <= 7;
        }
        return false;
    }

    public static Lossy<Cue.Run> Markup(string s) {
        var runs = new List<Cue.Run>();
        var buffer = new StringBuilder();
        var (italic, bold) = (0, 0);
        void Flush() {
            if (buffer.Length > 0) runs.Add(new(Entities(buffer.ToString()), italic > 0, bold > 0));
            buffer.Clear();
        }
        for (var i = 0; i < s.Length;) {
            var close = s[i] == '<' ? s.IndexOf('>', i) : -1;
            if (close < 0) { buffer.Append(s[i++]); continue; }
            switch (s[(i + 1)..close].ToLowerInvariant().Split(['.', ' '], StringSplitOptions.RemoveEmptyEntries).FirstOrDefault()) {
                case "i": Flush(); italic++; break;
                case "/i": Flush(); italic = Math.Max(0, italic - 1); break;
                case "b": Flush(); bold++; break;
                case "/b": Flush(); bold = Math.Max(0, bold - 1); break;
            }
            i = close + 1;
        }
        Flush();
        return runs;
    }

    // Амперсанд — последним: иначе «&amp;lt;» раскрылось бы дважды
    private static readonly (string, string)[] names = [("&lt;", "<"), ("&gt;", ">"), ("&nbsp;", "\u00A0"), ("&lrm;", "\u200E"), ("&rlm;", "\u200F"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")];
    private static string Entities(string s) => s.Contains('&') ? names.Aggregate(s, (t, n) => t.Replace(n.Item1, n.Item2)) : s;
}
