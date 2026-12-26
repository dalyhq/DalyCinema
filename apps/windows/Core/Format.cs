using System.Globalization;
using System.Text.RegularExpressions;

namespace DalyCinema.Core;

/// <summary>Подписи интерфейса: длительности, склонения, дорожки</summary>
public static partial class Format {
    /// <summary>Во сколько раз мельче становится крупное название. Пороги — как на сайте (`utils/heading.ts`)</summary>
    public static double HeadingScale(string title) => title.Length > 60 ? 0.58 : title.Length > 28 ? 0.78 : 1;

    public const string Nb = "\u00A0";
    /// <summary>Дробная часть: 7,8 по-русски и 7.8 по-английски</summary>
    public static string Comma => Lang.Culture.NumberFormat.NumberDecimalSeparator;

    public static string Count(int n, string one, string few, string many) => Words.Count(n, one, few, many);

    /// <summary>Непустые части через разделитель; null — сказать нечего</summary>
    public static string? Join(string by, params IEnumerable<string?> parts) => string.Join(by, parts.Where(p => !string.IsNullOrEmpty(p))) is { Length: > 0 } s ? s : null;
    /// <summary>Половина — вверх, как на сайте; `Math.Round` округляет к чётному</summary>
    internal static int Round(double x) => (int)Math.Floor(x + 0.5);

    /// <summary>1:34, 1:02:03</summary>
    public static string Clock(int ms) {
        var s = Math.Max(0, ms) / 1000;
        return s >= 3600 ? $"{s / 3600}:{s / 60 % 60:00}:{s % 60:00}" : $"{s / 60}:{s % 60:00}";
    }
    /// <summary>«1 ч 58 мин», «24 мин»</summary>
    public static string Runtime(int ms) {
        var (h, m) = Math.DivRem(Math.Max(1, Round(ms / 60_000.0)), 60);
        return h == 0 ? L("%@\u00A0мин", m) : m == 0 ? L("%@\u00A0ч", h) : L("%@\u00A0ч %@\u00A0мин", h, m);
    }
    public static string Left(int ms) => L("осталось %@", Runtime(ms));

    /// <summary>«только что», «5 минут назад», «вчера»; старше месяца — дата</summary>
    public static string Ago(Date d, Date? now = null) {
        var min = Round(((now ?? Date.UtcNow) - d).TotalMilliseconds / 60_000);
        if (min < 1) return L("только что");
        var (n, unit) = min < 60 ? (min, TimeSpan.FromMinutes(1)) : min < 1440 ? (Round(min / 60.0), TimeSpan.FromHours(1)) : (Round(min / 1440.0), TimeSpan.FromDays(1));
        return (min < 43_200 ? Icu.Ago(Lang.Code, n, unit) : null) ?? Day(DateOnly.FromDateTime(d.LocalDateTime));
    }
    /// <summary>«22 декабря 2026 г.», «December 22», как принято в языке. Без года — тот же порядок</summary>
    public static string Day(DateOnly d, bool year = true) {
        var f = Lang.Culture.DateTimeFormat;
        // Среди длинных образцов первым стоит тот, что с днём недели
        return d.ToString(!year ? f.MonthDayPattern : f.GetAllDateTimePatterns('D').FirstOrDefault(p => !Literal.Replace(p, "").Contains("ddd")) ?? f.LongDatePattern, Lang.Culture);
    }
    [GeneratedRegex("'[^']*'")] private static partial Regex Literal { get; }

    public static string People(int n) => Count(n, "человек", "человека", "человек");
    public static string Titles(int n) => Count(n, "тайтл", "тайтла", "тайтлов");

    /// <summary>1, 2, 3, 5 → «1–3, 5»</summary>
    public static string Ranges(IEnumerable<int> numbers) {
        var o = new List<(int From, int To)>();
        foreach (var n in numbers.Distinct().Order()) if (o.Count > 0 && o[^1].To == n - 1) o[^1] = (o[^1].From, n); else o.Add((n, n));
        return string.Join(", ", o.Select(r => r.From == r.To ? $"{r.From}" : $"{r.From}–{r.To}"));
    }

    /// <summary>Без хвоста нулей: 1.25, 1</summary>
    private static string Short(double x) => x.ToString("0.#####", CultureInfo.InvariantCulture).Replace(".", Comma);
    private static string Fixed(double x, int digits) => x.ToString($"F{digits}", CultureInfo.InvariantCulture).Replace(".", Comma);

    /// <summary>«+150 мс», «−1,2 с», «0»</summary>
    public static string Offset(int ms) {
        if (ms == 0) return "0";
        var (a, sign) = (Math.Abs(ms), Sign(ms));
        return a < 1000 ? L("%@%@\u00A0мс", sign, a) : L("%@%@\u00A0с", sign, Short(a / 1000.0));
    }
    private static string Sign(int n) => n > 0 ? "+" : "−";

    // Заявки и слежение

    public static string? Seasons(IReadOnlyCollection<int> list) => list.Count == 0 ? null : L("Сезоны: %@", Ranges(list));
    /// <summary>«Не хватает 3 серий · искали час назад»</summary>
    public static string Follow(Follow f, Kind kind, Date? now = null) {
        var lacks = kind == Core.Kind.Movie ? (f.Missing > 0 ? L("Фильма ещё нет") : L("Фильм на\u00A0месте"))
            : f.Missing > 0 ? L("Не\u00A0хватает %@", Count(f.Missing, "серии", "серий", "серий")) : L("Всё на\u00A0месте");
        var looked = f.Missing == 0 && kind == Core.Kind.Movie ? null : f.CheckedAt is { } at ? L("искали %@", Ago(at, now)) : L("скоро поищем");
        return Join(" · ", f.Mode == FollowMode.Season ? Seasons(f.Seasons) : null, lacks, looked)!;
    }

    public static string Rating(double r) => Fixed(r, 1);
    public static string Size(long bytes) => bytes / 1e9 is var gb and >= 1 ? $"{Fixed(gb, 1)}{Nb}{L("ГБ")}" : $"{Fixed(bytes / 1e6, 0)}{Nb}{L("МБ")}";
    public static string Speed(double r) => Short(r) + "×";

    // Дорожки

    public static string? Dub(DubType t) => t switch {
        DubType.Original => L("Оригинал"),
        DubType.Dub => L("Дубляж"),
        DubType.Multi => L("Многоголосая"),
        DubType.Two => L("Двухголосая"),
        DubType.Single => L("Одноголосая"),
        DubType.Author => L("Авторская"),
        _ => null,
    };
    public static string Codec(string c) => c.ToLowerInvariant() switch {
        "eac3" => "E-AC-3",
        "ac3" => "AC-3",
        "aac" => "AAC",
        "truehd" => "TrueHD",
        "dts" => "DTS",
        "opus" => "Opus",
        "vorbis" => "Vorbis",
        "hevc" => "HEVC",
        "h264" => "H.264",
        var s => s.StartsWith("pcm", StringComparison.Ordinal) ? "PCM" : s.ToUpperInvariant(),
    };
    public static string Channels(int n) => n switch { 1 => L("моно"), 2 => "2.0", 3 => "2.1", 6 => "5.1", 8 => "7.1", _ => $"{n}.0" };
    /// <summary>Язык словами на языке приложения; null — такого кода нет</summary>
    public static string? Language(string code) => Tongue(code)?.Sentence();
    private static string? Tongue(string code) => Icu.Language(code, Lang.Code) is { } s && s != code ? s : null;
    private static string LanguageOrCode(string code) => Language(code) ?? code.Sentence();
    public static string Country(string code) => code == "SU" ? L("СССР") : Icu.Country(code, Lang.Code) ?? code;
    /// <summary>Язык дорожки словами человека: сервер называет его по-русски</summary>
    public static string Tongue(string? code, string name) => code is null or "und" ? name : LanguageOrCode(code);
    /// <summary>«Jaskier», «Оригинал», «Комментарии режиссёра»</summary>
    public static string AudioName(AudioTrack a) =>
        !string.IsNullOrEmpty(a.Studio) ? a.Studio : a.DubType == DubType.Original ? L("Оригинал") : !string.IsNullOrEmpty(a.Title) ? a.Title : Dub(a.DubType) ?? Tongue(a.Lang, a.LangName);
    /// <summary>«Русский · Многоголосая · E-AC-3 5.1»</summary>
    public static string AudioMeta(AudioTrack a) {
        var name = AudioName(a);
        string? Other(string? s) => s == name ? null : s;
        return Join(" · ", Other(Tongue(a.Lang, a.LangName)), Other(Dub(a.DubType)), $"{Codec(a.Codec)} {Channels(a.Channels)}",
            a.OffsetMs is { } ms and not 0 ? L("сдвиг %@%@\u00A0мс", Sign(ms), Math.Abs(ms)) : null)!;
    }
    public static string SubtitleName(SubtitleTrack s) {
        var lang = Tongue(s.Lang, s.LangName);
        return s.Forced ? L("%@ · надписи", lang) : s.Sdh ? L("%@ · для слабослышащих", lang) : lang;
    }
    public static string SubtitleMeta(SubtitleTrack s) => Join(" · ", s.Title, s.Format == SubtitleFormat.Bitmap ? L("графические, впечатываются в кадр") : s.Format.ToString().ToUpperInvariant())!;
    public static string VersionMeta(Version v) => Join(" · ", Codec(v.Codec), v.Hdr switch { null => null, HDR.Dv => "Dolby Vision", HDR.Hlg => "HLG", _ => "HDR" }, Size(v.SizeBytes))!;
    public static string Quality(Quality q) => q == Core.Quality.Original ? L("Исходное") : $"{q.Raw()}p";

    public static string Marker(MarkerType t) => t switch {
        MarkerType.Recap => L("Пересказ"),
        MarkerType.Opening => L("Опенинг"),
        MarkerType.Ending => L("Эндинг"),
        MarkerType.Preview => L("Анонс"),
        MarkerType.Credits => L("Титры"),
        _ => L("Отметка"),
    };
    public static string Skip(MarkerType t) => t switch {
        MarkerType.Recap => L("Пропустить пересказ"),
        MarkerType.Opening => L("Пропустить опенинг"),
        MarkerType.Ending => L("Пропустить эндинг"),
        MarkerType.Preview => L("Пропустить анонс"),
        MarkerType.Credits => L("Пропустить титры"),
        _ => L("Пропустить"),
    };

    // Раздачи

    /// <summary>«4K · HDR · WEB-DL», «SD · DVDRip»</summary>
    public static string ReleaseQuality(TitleRelease r) => Join(" · ", r.Height is { } h ? (h >= 2000 ? "4K" : $"{h}p") : r.Sd == true ? "SD" : null,
        r.Hdr switch { null => null, "dv" => "Dolby Vision", "hdr10+" => "HDR10+", "hlg" => "HLG", _ => "HDR" }, r.Rip) ?? "";
    /// <summary>«2 сезон, серии 1–12», «сезоны 1–3»; у фильма — ничего</summary>
    public static string? ReleaseScope(TitleRelease r) {
        int[] s = [.. r.Seasons.Order()];
        var seasons = s switch {
            [] => null,
            [var one] => L("%@ сезон", one),
            [var a, .., var b] when b - a == s.Length - 1 => L("сезоны %@–%@", a, b),
            _ => L("сезоны ") + string.Join(", ", s),
        };
        var episodes = r.Episodes is not var (from, to) ? null : s.Length > 1 && from == 1 ? Episodes(to - from + 1) : from == to ? L("%@ серия", from) : L("серии %@–%@", from, to);
        return Join(", ", seasons, episodes);
    }
    public static string? DubKind(string? voice) => voice switch { "dub" => Dub(DubType.Dub), "multi" => Dub(DubType.Multi), "two" => Dub(DubType.Two), "single" => Dub(DubType.Single), "author" => Dub(DubType.Author), _ => null };
    /// <summary>«Дубляж, LostFilm · оригинал · субтитры: русский»; перевод не назван — языки</summary>
    public static string? ReleaseVoices(TitleRelease r) {
        static string? Names(IEnumerable<string> codes) => Join(", ", codes.Select(c => Icu.Language(c, Lang.Code) ?? c));
        return Join(" · ", Join(", ", [DubKind(r.Voice), .. r.Studios]) ?? Names(r.Langs), r.Original == true ? L("оригинал") : null, Names(r.Subs ?? []) is { } subs ? L("субтитры: %@", subs) : null);
    }
    /// <summary>«12,4 ГБ · 84 раздающих · Источник»</summary>
    public static string ReleaseMeta(TitleRelease r) => Join(" · ", r.SizeBytes > 0 ? Size(r.SizeBytes) : null, r.Seeders is { } n ? Count(n, "раздающий", "раздающих", "раздающих") : null, r.Indexer) ?? "";

    /// <summary>«MKV · HEVC · 5,4 Мбит/с · 12 видео»</summary>
    public static string InsideFile(Inside i) => Join(" · ", i.Container, i.Codec?.ToUpperInvariant(), i.Bitrate is { } b ? L("%@\u00A0Мбит/с", (b / 1e6).ToString("#,0.#", Lang.Culture)) : null,
        i.Files is { } n and > 1 ? L("%@\u00A0видео", n) : null) ?? "";
    /// <summary>«Русский: Дубляж, Северные голоса · 5.1 · отдельный файл»</summary>
    public static string InsideSound(Inside.Sound a) {
        var who = Join(", ", a.Voice == "original" ? L("Оригинал") : DubKind(a.Voice), a.Studio ?? a.Name);
        var rest = Join(" · ", who, a.Channels switch { 6 => "5.1", 8 => "7.1", 2 => "2.0", 1 => "1.0", _ => null }, a.Outer == true ? L("отдельный файл") : null);
        var lang = a.Lang == null ? L("Язык не указан") : LanguageOrCode(a.Lang);
        return rest == null ? lang : $"{lang}: {rest}";
    }
    public static string? InsideSubs(Inside i) =>
        i.Subs.Count == 0 ? null : L("Субтитры: ") + string.Join(", ", i.Subs.Select(s => s.Lang == null ? L("язык не указан") : LanguageOrCode(s.Lang)).Distinct()).ToLower(Lang.Culture);

    // Тайтлы

    public static string Kind(Kind k, bool anime) => k == Core.Kind.Movie ? (anime ? L("Аниме-фильм") : L("Фильм")) : anime ? L("Аниме") : L("Сериал");
    public static string Seasons(int n) => Count(n, "сезон", "сезона", "сезонов");
    public static string Episodes(int n) => Count(n, "серия", "серии", "серий");
    public static string Season(Season s) => s.Number == 0 ? s.Name ?? L("Спецвыпуски") : L("%@ сезон", s.Number);

    /// <summary>Под узким постером: год и длина</summary>
    public static string Short(TitleCard t) => Meta(t with { AgeRating = null }, genres: 0);
    public static string Meta(TitleCard t, int genres = 2) => Join(" · ",
        t.Year?.ToString(CultureInfo.InvariantCulture),
        t.Kind == Core.Kind.Movie ? (t.RuntimeMs is { } ms and > 0 ? Runtime(ms) : null) : t.SeasonCount is { } s and > 1 ? Seasons(s) : t.EpisodeCount is { } e and > 0 ? Episodes(e) : null,
        Join(", ", t.Genres.Take(genres)),
        t.AgeRating) ?? "";
    /// <summary>«Продолжить 2×07», «Смотреть», «Смотреть снова»</summary>
    public static string Play(PlayTarget t) {
        var verb = t.State switch { PlayState.Resume => L("Продолжить"), PlayState.Rewatch => L("Смотреть снова"), _ => L("Смотреть") };
        return t.Season is { } s && t.Episode is { } e ? $"{verb} {s}×{e:00}" : verb;
    }
    public static string? Place(PlayTarget t) => t.Season is { } s && t.Episode is { } e ? L("%@ сезон · %@ серия", s, e) : null;
    /// <summary>«7. Поезд без окон»; без названия — «Серия 7»</summary>
    public static string Heading(Episode e) => e.Title == null ? L("Серия %@", e.Number) : $"{e.Number}. {e.Title}";
    public static string Episode(Episode e) => L("%@ сезон, %@ серия", e.Season, e.Number) + (e.Title == null ? "" : $" · {e.Title}");

    /// <summary>Причина с сервера, стоящая отдельной строкой: с большой буквы</summary>
    public static string Sentence(this string s) => s.Length == 0 ? s : char.ToUpper(s[0], CultureInfo.InvariantCulture) + s[1..];
}
