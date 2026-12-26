using System.Text.RegularExpressions;

namespace DalyCinema.Core;

/// <summary>Решения плеера без самого плеера: отметки, автопропуск, следующая серия, спрайты превью</summary>
public static class Playback {
    /// <summary>Сомнительные отметки сами не пропускаются</summary>
    public const double AutoConfidence = 0.8;
    public const int CountdownMs = 10_000;
    /// <summary>Сколько кнопка «Пропустить» видна без управления</summary>
    public const int FreshMs = 6_000;

    public static Marker? Marker(int ms, IEnumerable<Marker> markers) => markers.FirstOrDefault(m => m.StartMs <= ms && ms < m.EndMs && m.Type != MarkerType.Unknown);

    public static SkipMode Mode(MarkerType type, SkipSettings s) => type switch {
        MarkerType.Recap => s.Recap,
        MarkerType.Opening => s.Opening,
        MarkerType.Ending => s.Ending,
        MarkerType.Credits => s.Credits,
        _ => SkipMode.Ask,
    };

    /// <summary>null — предлагать нечего</summary>
    public abstract record Offer {
        public sealed record Skip(Marker Marker) : Offer;
        public sealed record AutoSkip(Marker Marker) : Offer;
        public sealed record Next(int FromMs) : Offer;
    }

    /// <summary>Что предложить в этот момент</summary>
    public static Offer? OfferAt(int ms, IReadOnlyList<Marker> markers, SkipSettings skip, int durationMs, bool hasNext) {
        if (hasNext && TailStart(markers, durationMs) is { } tail && ms >= tail) return new Offer.Next(tail);
        if (Marker(ms, markers) is not { } m) return null;
        // Конец фильма или последней серии: пропускать титры некуда
        if (durationMs - m.EndMs < 2_000 && m.Type is not (MarkerType.Opening or MarkerType.Recap)) return null;
        return Mode(m.Type, skip) switch {
            SkipMode.Never => null,
            SkipMode.Auto when m.Verified || m.Confidence >= AutoConfidence => new Offer.AutoSkip(m),
            _ => new Offer.Skip(m),
        };
    }

    /// <summary>
    /// Откуда до конца серии идут только титры и анонс. Сцена после титров «хвостом» не считается:
    /// там предлагаем пропустить эндинг, а не уйти на следующую серию. Без отметок — последние 15 с
    /// </summary>
    public static int? TailStart(IEnumerable<Marker> markers, int durationMs) {
        if (durationMs <= 60_000) return null;
        Marker[] tail = [.. markers.Where(m => m.Type is MarkerType.Ending or MarkerType.Credits or MarkerType.Preview).OrderByDescending(m => m.StartMs)];
        var from = tail.Aggregate(durationMs, (from, m) => from - m.EndMs <= 15_000 ? Math.Min(from, m.StartMs) : from);
        return from < durationMs ? from : tail.Length == 0 ? durationMs - 15_000 : null;
    }

    public readonly record struct Tile(int Sheet, int Column, int Row);
    /// <summary>Плитка спрайта для момента: номер листа и место в нём</summary>
    public static Tile? TileAt(Storyboard s, int ms) {
        var per = s.Columns * s.Rows;
        if (per <= 0 || s.IntervalMs <= 0 || s.Count <= 0) return null;
        var i = Math.Clamp(ms / s.IntervalMs, 0, s.Count - 1);
        return new(i / per, i % per % s.Columns, i % per / s.Columns);
    }

    /// <summary>Дорожка плеера для дорожки сервера: по имени (NAME = id), иначе по порядку</summary>
    public static int? AudioIndex(string id, IReadOnlyList<AudioTrack> tracks, IReadOnlyList<string> options) {
        for (var i = 0; i < options.Count; i++) if (options[i] == id) return i;
        for (var i = 0; i < tracks.Count; i++) if (tracks[i].Id == id && options.Count == tracks.Count) return i;
        return null;
    }
}

/// <summary>Подменяет в master.m3u8 служебные NAME на подписи: системное меню показывает их человеку</summary>
public static partial class MasterPlaylist {
    [GeneratedRegex("URI=\"([^\"]+)\"")] private static partial Regex Link { get; }
    public static string Rewrite(string text, Uri @base, IReadOnlyDictionary<string, string> names) => string.Join('\n', text.Split('\n').Select(raw => {
        string Full(string s) => Uri.TryCreate(@base, s, out var u) ? u.AbsoluteUri : s;
        if (!raw.StartsWith('#')) return string.IsNullOrWhiteSpace(raw) ? raw : Full(raw);
        var line = names.Aggregate(raw, (l, n) => l.Replace($"NAME=\"{n.Key}\"", $"NAME=\"{n.Value.Replace('"', '\'')}\""));
        return Link.Match(line) is { Success: true } m ? line.Replace(m.Value, $"URI=\"{Full(m.Groups[1].Value)}\"") : line;
    }));
}
