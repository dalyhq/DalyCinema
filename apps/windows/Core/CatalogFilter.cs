using System.Text;

namespace DalyCinema.Core;

public enum CatalogSource { All, Server }
public sealed record YearSpan(int? From = null, int? To = null);

/// <summary>
/// Отбор каталога — «всего кино» или своего сервера. Текстом это параметры запроса, те же, что у сайта: так он и лежит в своей полке.
/// Правка — `with { … }` или `Toggle…`: они возвращают новый отбор.
/// </summary>
public sealed record CatalogFilter(
    CatalogSource Source,
    Lossy<string> Genres = default,
    Lossy<string> Without = default,
    Lossy<string> Countries = default,
    // Язык озвучки: его знает только свой сервер
    Lossy<string> Langs = default,
    YearSpan? Years = null,
    string? MinRating = null,
    // «от-до» в минутах, край бывает пустым
    string? Length = null,
    string? Status = null,
    string? Kind = null,
    bool Unseen = false,
    bool Dubbed = false,
    string? Sort = null,
    string? Order = null,
    // Условия полки с сайта, которых в приложении не выбрать: их видно, и правка полки их не теряет
    IReadOnlyDictionary<string, string>? Other = null) {
    private static readonly Dictionary<string, string> none = [];
    public IReadOnlyDictionary<string, string> Other { get; init; } = Other ?? none;

    // Одно и то же у двух каталогов зовётся по-разному
    private static string CountryKey(CatalogSource s) => s == CatalogSource.All ? "country" : "countries";
    private static string UnseenKey(CatalogSource s) => s == CatalogSource.All ? "unseen" : "unplayed";

    public IReadOnlyDictionary<string, string> Params {
        get {
            var o = new Dictionary<string, string>(Other);
            void Set(string k, string? v) { if (!string.IsNullOrEmpty(v)) o[k] = v; }
            static string List(Lossy<string> l) => string.Join(',', l);
            Set("genres", List(Genres)); Set("withoutGenres", List(Without)); Set(CountryKey(Source), List(Countries)); Set("audioLang", List(Langs));
            Set("yearFrom", $"{Years?.From}"); Set("yearTo", $"{Years?.To}");
            if (Length?.Split('-') is [var a, var b]) { Set("minutesFrom", a); Set("minutesTo", b); }
            Set("minRating", MinRating); Set("status", Status); Set("kind", Kind); Set("sort", Sort); Set("order", Order);
            if (Unseen) o[UnseenKey(Source)] = "true";
            if (Dubbed) o["dubbed"] = "true";
            return o;
        }
    }
    /// <summary>Параметры для `api.Get`. old — сервер без своих полок: он знает один жанр и один год</summary>
    public (string, object?)[] Query(bool old = false) {
        var o = Params.Select(p => (p.Key, (object?)p.Value));
        if (old && Genres is [var genre, ..]) o = o.Append(("genre", genre));
        if (old && Years is { } y) o = o.Append(("year", y.From == y.To ? $"{y.From}" : $"{y.From ?? 1880}-{y.To ?? 2100}"));
        return [.. o];
    }
    public string Text => TextOf(Params);
    // Порядок параметров в `Other` не важен
    public bool Equals(CatalogFilter? f) => f != null && Source == f.Source && Text == f.Text;
    public override int GetHashCode() => HashCode.Combine(Source, Text);

    /// <summary>Без порядка: он не отбирает</summary>
    public CatalogFilter Cleared => new(Source, Sort: Sort, Order: Order);
    public bool IsEmpty => Equals(Cleared);

    public CatalogFilter ToggleGenre(string genre) => this with { Without = Minus(Without, genre), Genres = Toggle(Genres, genre) };
    public CatalogFilter ToggleWithout(string genre) => this with { Genres = Minus(Genres, genre), Without = Toggle(Without, genre) };
    public static Lossy<string> Toggle(Lossy<string> list, string v) => list.Contains(v) ? Minus(list, v) : [.. list, v];
    private static Lossy<string> Minus(Lossy<string> list, string v) => [.. list.Where(x => x != v)];

    public IReadOnlyList<FilterChip> Chips(CatalogFields fields) {
        var o = new List<FilterChip>();
        static string Name(string v, IReadOnlyList<CatalogFields.Choice> all) => all.FirstOrDefault(c => c.Value == v)?.Name ?? v.Replace("%2C", ",");
        void Add(string id, string name, CatalogFilter without, bool telling = true) => o.Add(new(id, name, without, telling));
        if (Kind is { } kind) Add("kind", Name(kind, fields.Kinds), this with { Kind = null });
        foreach (var g in Genres) Add($"g/{g}", Name(g, fields.Genres), ToggleGenre(g));
        foreach (var g in Without) Add($"w/{g}", L("Кроме: %@", Name(g, fields.Genres)), ToggleWithout(g), false);
        if (Years is { } y) Add("years", Format.Years(y), this with { Years = null });
        if (MinRating is { } r) Add("rating", L("Оценка от\u00A0%@", r), this with { MinRating = null });
        if (Length is { } l) Add("length", Format.Length(l), this with { Length = null });
        foreach (var c in Countries) Add($"c/{c}", Format.Country(c), this with { Countries = Minus(Countries, c) });
        if (Status is { } s) Add("status", Name(s, CatalogFields.Statuses), this with { Status = null });
        foreach (var x in Langs) Add($"l/{x}", L("Озвучка: %@", Name(x, fields.Langs)), this with { Langs = Minus(Langs, x) });
        if (Dubbed) Add("dubbed", L("Есть озвучка"), this with { Dubbed = false }, false);
        if (Unseen) Add("unseen", L("Не\u00A0начинали"), this with { Unseen = false });
        foreach (var k in Other.Keys.Order(StringComparer.Ordinal)) Add(k, Site(k), this with { Other = Other.Where(p => p.Key != k).ToDictionary() }, false);
        return o;
    }
    /// <summary>Название, если человек не придумает своё: «Драма, комедия, 2020-е»</summary>
    public string Title(CatalogFields fields) => string.Join(", ", Chips(fields).Where(c => c.Telling).Take(3).Select((c, i) => i == 0 ? c.Name : char.ToLowerInvariant(c.Name[0]) + c.Name[1..]));

    /// <summary>Отбор из текста полки или адреса страницы</summary>
    public static CatalogFilter Parse(CatalogSource source, string query) {
        var q = new Dictionary<string, string>();
        foreach (var part in query.Split('&')) {
            var at = part.IndexOf('=');
            if (at < 0) continue;
            // Испорченное кодирование портит весь отбор: угадывать, что имели в виду, не будем
            if (Unescape(part[..at]) is not { } k || Unescape(part[(at + 1)..]) is not { } v) { q.Clear(); break; }
            if (v.Length > 0) q[k] = v;
        }
        string? One(string k) => q.Remove(k, out var v) ? v : null;
        Lossy<string> List(string k) => One(k)?.Split(',', StringSplitOptions.RemoveEmptyEntries) ?? [];
        int? Number(string k) => int.TryParse(One(k), out var n) ? n : null;
        return new(source, List("genres"), List("withoutGenres"), List(CountryKey(source)), List("audioLang"),
            Years: new YearSpan(Number("yearFrom"), Number("yearTo")) is var y && y != new YearSpan() ? y : null,
            Length: $"{One("minutesFrom")}-{One("minutesTo")}" is var l and not "-" ? l : null,
            MinRating: One("minRating"), Status: One("status"), Kind: One("kind"), Sort: One("sort"), Order: One("order"),
            Unseen: One(UnseenKey(source)) == "true", Dubbed: One("dubbed") == "true", Other: q);
    }
    /// <summary>Пробел сайт пишет и плюсом. null — после «%» не две шестнадцатеричные цифры</summary>
    private static string? Unescape(string s) {
        for (var i = s.IndexOf('%'); i >= 0; i = s.IndexOf('%', i + 1)) if (i + 2 >= s.Length || !char.IsAsciiHexDigit(s[i + 1]) || !char.IsAsciiHexDigit(s[i + 2])) return null;
        return Uri.UnescapeDataString(s.Replace('+', ' '));
    }
    public static string TextOf(IEnumerable<KeyValuePair<string, string>> p) => string.Join('&', p.OrderBy(x => x.Key, StringComparer.Ordinal).Select(x => $"{x.Key}={Escape(x.Value)}"));
    private static string Escape(string s) {
        var o = new StringBuilder();
        foreach (var b in Encoding.UTF8.GetBytes(s)) _ = char.IsAsciiLetterOrDigit((char)b) ? o.Append((char)b) : o.Append('%').Append(b.ToString("X2"));
        return o.ToString();
    }

    /// <summary>«Для вас» и «Похоже на…» собраны под человека: сервер их не фильтрует</summary>
    public static bool Personal(string id) => id is "for-you" or "because" or "series-whole" or "movies-out" or "movies-cinema";
    /// <summary>На полке одного вида выбирать вид незачем</summary>
    public static bool AnyKind(string id, Scope scope) => scope == Scope.All && id != "upcoming" && !new[] { "movies-", "series-", "anime-" }.Any(p => id.StartsWith(p, StringComparison.Ordinal));

    private static string Site(string k) => k switch {
        "studio" or "studios" => L("Студия"),
        "hdr" => "HDR",
        "liked" => L("Понравилось"),
        "resolution" => L("Качество"),
        "dub" => L("Студия озвучки"),
        "subLang" => L("Язык субтитров"),
        "tags" => L("Теги"),
        "ageRatings" => L("Возраст"),
        "library" => L("Медиатека"),
        "letter" => L("Первая буква"),
        "inProgress" => L("Начали и\u00A0не\u00A0досмотрели"),
        "watched" => L("Просмотрено"),
        _ => k,
    };

    /// <summary>Готовые отрезки лет: последние годы, десятилетия и всё, что раньше. single — только по одному году</summary>
    public static IReadOnlyList<YearSpan> Spans(int? year = null, bool single = false) {
        var now = year ?? Date.Now.Year;
        if (single) return [.. Enumerable.Range(1950, now - 1949).Reverse().Select(y => new YearSpan(y, y))];
        var decade = now / 10 * 10;
        return [.. Enumerable.Range(0, 3).Select(i => new YearSpan(now - i, now - i)), .. Enumerable.Range(0, 5).Select(i => new YearSpan(decade - i * 10, decade - i * 10 + 9)), new(1900, decade - 41)];
    }
}

/// <summary>Чем можно отобрать этот каталог. Чего провайдер не умеет, того здесь нет</summary>
public sealed record CatalogFields(
    Lossy<CatalogFields.Choice> Genres = default,
    Lossy<CatalogFields.Choice> Countries = default,
    Lossy<CatalogFields.Choice> Langs = default,
    Lossy<CatalogFields.Choice> Kinds = default,
    bool Status = false,
    bool Dubbed = false,
    // Длина — у серии, а не у фильма
    bool Episodes = false) {
    public sealed record Choice(string Value, string Name);

    public IReadOnlyList<Choice> Lengths => [.. (Episodes ? new[] { "-30", "30-50", "50-" } : ["-90", "90-120", "120-"]).Select(s => new Choice(s, Format.Length(s)))];

    public CatalogFields(ExploreFields e, Scope scope, bool kinds, bool anime = true) : this(
        Genres: e.Genres.Select(g => new Choice(g.Id, g.Name)).ToLossy(),
        Countries: Sorted(e.Countries.Select(c => new Choice(c, Format.Country(c)))),
        Kinds: !kinds ? [] : anime ? [new("movie", L("Фильмы")), new("series", L("Сериалы")), new("anime", L("Аниме"))] : [new("movie", L("Фильмы")), new("series", L("Сериалы"))],
        Status: e.Status,
        Episodes: scope is Scope.Series or Scope.Anime) { }
    // Списки идут через запятую, поэтому запятая внутри имени — %2C
    public CatalogFields(Facets f, Scope scope) : this(
        Genres: f.Genres.Select(v => new Choice(v.Code.Replace(",", "%2C"), v.Name)).ToLossy(),
        Countries: Sorted(f.Countries.Select(v => new Choice(v.Code.Replace(",", "%2C"), v.Name))),
        Langs: f.AudioLangs.Select(v => new Choice(v.Code, Format.Language(v.Code) ?? v.Name)).ToLossy(),
        Status: scope is Scope.Series or Scope.Anime,
        Dubbed: true,
        Episodes: scope is Scope.Series or Scope.Anime) { }

    public static readonly IReadOnlyList<string> Ratings = ["6", "7", "8", "9"];
    public static IReadOnlyList<Choice> Statuses => [new("continuing", L("Ещё выходит")), new("ended", L("Завершён"))];
    private static Lossy<Choice> Sorted(IEnumerable<Choice> list) => list.OrderBy(c => c.Name, StringComparer.Create(Lang.Culture, false)).ToLossy();
}

/// <summary>Выбранное короткой меткой. Without — тот же отбор уже без неё, Telling — годится в название полки</summary>
public sealed record FilterChip(string Id, string Name, CatalogFilter Without, bool Telling = true);

public static partial class Format {
    public static string Years(YearSpan y) => y switch {
        (null, null) => L("Любой год"),
        (null or 1900, { } b) when y.From != b => L("До\u00A0%@", b),
        ({ } a, null) => L("С\u00A0%@", a),
        ({ } a, { } b) when a == b => $"{a}",
        ({ } a, { } b) when a % 10 == 0 && b == a + 9 => L("%@-е", a < 2000 ? a - 1900 : a),
        _ => $"{y.From}–{y.To}",
    };
    public static string Length(string span) => span.Split('-') is not [var a, var b] ? span
        : a.Length == 0 ? L("До\u00A0%@\u00A0мин", b) : b.Length == 0 ? L("От\u00A0%@\u00A0мин", a) : L("%@–%@\u00A0мин", a, b);
}

/// <summary>Сколько нашлось. Точное число знает только провайдер, а мы часть убираем: большое округляем, чтобы не обещать лишнего</summary>
public sealed record Found(int N, bool Exact) {
    private string About { get { var step = N > 1000 ? 100 : N > 100 ? 10 : 1; return ((N + step / 2) / step * step).ToString("N0", Lang.Culture); } }
    public string? Name => N == 0 ? null : Exact ? Format.Titles(N) : L("Около\u00A0%@", About);
    public string Show => N == 0 ? (Exact ? L("Ничего не\u00A0нашлось") : L("Показать")) : Exact ? L("Показать %@", Format.Titles(N)) : L("Показать около\u00A0%@", About);
}
