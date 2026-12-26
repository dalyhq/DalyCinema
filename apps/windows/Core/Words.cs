using System.Collections.Frozen;
using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace DalyCinema.Core;

/// <summary>
/// Язык приложения. Названия и описания приходят на языке сервера, поэтому, если человек этот язык знает, на нём говорит
/// и приложение. Выбор человека важнее всего. Правила — те же, что у приложений Apple: `Shared/Core/Words.swift`.
/// </summary>
public static partial class Lang {
    private sealed record Kept(string Code, CultureInfo Culture, FrozenDictionary<string, string> Words);
    private static volatile Kept kept = new("ru", CultureInfo.GetCultureInfo("ru"), FrozenDictionary<string, string>.Empty);

    public static string Code => kept.Code;
    /// <summary>Для чисел и дат. Культуру процесса не трогаем</summary>
    public static CultureInfo Culture => kept.Culture;
    /// <summary>Языки, которые есть в приложении: словари вшиты в сборку</summary>
    public static IReadOnlyList<string> All { get; } = [.. typeof(Lang).Assembly.GetManifestResourceNames().Select(Named).OfType<string>().Append("ru").Distinct().Order(StringComparer.Ordinal)];
    // На Windows путь внутри имени — с обратной чертой
    private static string? Named(string resource) => resource.Replace('\\', '/').Split('/') is ["words", var code, "apps.json"] ? code : null;

    public static void Use(string code) => Use(code, Load);
    /// <summary>`read` — словарь языка или null, если его нет</summary>
    internal static void Use(string code, Func<string, Dictionary<string, string>?> read) {
        var words = new Dictionary<string, string>();
        // Чего нет в словаре, берётся из английского; русский — сами фразы кода
        if (code != "ru") foreach (var from in new[] { "en", code }) foreach (var (k, v) in read(from) ?? []) if (v.Length > 0) words[k] = k.Contains('|') ? v : Tidy(v, code);
        kept = new(code, CultureInfo.GetCultureInfo(code), words.ToFrozenDictionary());
    }
    private static Dictionary<string, string>? Load(string code) {
        var a = typeof(Lang).Assembly;
        if (a.GetManifestResourceNames().FirstOrDefault(n => Named(n) == code) is not { } name) return null;
        using var s = a.GetManifestResourceStream(name)!;
        return JsonSerializer.Deserialize(s, Wire.Json.For<Dictionary<string, string>>());
    }

    /// <summary>`knows` — языки устройства по порядку, `server` — язык названий на сервере</summary>
    public static string Pick(IReadOnlyList<string> all, string? chosen, string? server, IReadOnlyList<string> knows) {
        if (chosen != null && all.Contains(chosen)) return chosen;
        static string Base(string s) => s.Split('-', '_')[0];
        if (server != null && Base(server) is var own && all.Contains(own) && knows.Any(k => Base(k) == own)) return own;
        return knows.Select(k => all.Contains(k) ? k : all.Contains(Base(k)) ? Base(k) : null).FirstOrDefault(k => k != null) ?? "en";
    }

    /// <summary>«Русский», «English», «Українська»</summary>
    public static string Name(string code) => CultureInfo.GetCultureInfo(code) is var c ? c.TextInfo.ToUpper(c.NativeName[0]) + c.NativeName[1..] : code;

    public static string? Find(string key) => kept.Words.GetValueOrDefault(key);

    /// <summary>Число — вместе с единицей, тире не отрывается от слова: в словарях пробелы обычные</summary>
    internal static string Tidy(string s, string code) {
        s = Unit.Replace(s, "$1\u00A0").Replace(" —", "\u00A0—");
        return code == "uk" ? Short.Replace(s, "$1\u00A0") : s;
    }
    [GeneratedRegex(@"(%(?:\d\$)?@|\d) (?=(?:min|h|s|ms|sec|GB|MB|Mbps|хв|год|с|мс|ГБ|МБ|Мбіт/с)\b)")] private static partial Regex Unit { get; }
    [GeneratedRegex(@"(?<![\p{L}\p{N}_’'])([\p{L}\p{N}_]{1,2}) (?=[\p{L}\p{N}_]|«|%)")] private static partial Regex Short { get; }
}

/// <summary>
/// Русская фраза на языке приложения: подстановки — `%@`, процент — `%%`, неразрывный пробел в фразе — `\u00A0`.
/// Ключ в `locales/&lt;язык&gt;/apps.json` — та же фраза с обычными пробелами. Проверяет `apps/apple/scripts/words.py`.
/// Чтобы писать просто L("…"), — `using static DalyCinema.Core.Words;`
/// </summary>
public static class Words {
    public static string L(string phrase, params ReadOnlySpan<object?> args) =>
        Fill(Lang.Code == "ru" ? phrase : Lang.Find(phrase.Replace('\u00A0', ' ')) ?? Lang.Tidy(phrase, Lang.Code), args);

    /// <summary>«серия», «серии», «серий» — слово без числа; ключ словаря — три формы через `|`</summary>
    public static string Plural(int n, string one, string few, string many) {
        var key = $"{one}|{few}|{many}";
        string[] forms = Lang.Code == "ru" ? [one, few, many] : (Lang.Find(key.Replace('\u00A0', ' ')) ?? key).Split('|');
        return forms[Math.Min(Plurals.Form(n), forms.Length - 1)];
    }
    /// <summary>«12 серий»</summary>
    public static string Count(int n, string one, string few, string many) => $"{n}\u00A0{Plural(n, one, few, many)}";

    /// <summary>`%@` по порядку, `%2$@` по номеру, `%%` — процент</summary>
    internal static string Fill(string s, ReadOnlySpan<object?> args) {
        if (!s.Contains('%')) return s;
        var o = new StringBuilder();
        int next = 0, i = 0;
        char At(int k) => k < s.Length ? s[k] : '\0';
        while (i < s.Length) {
            if (s[i] != '%') { o.Append(s[i++]); continue; }
            if (At(++i) == '%') { o.Append('%'); i++; continue; }
            int n;
            if (char.IsAsciiDigit(At(i)) && At(i + 1) == '$') { n = s[i] - '1'; i += 2; } else n = next++;
            if (At(i) == '@') i++;
            if (n >= 0 && n < args.Length) o.Append(Convert.ToString(args[n], CultureInfo.InvariantCulture));
        }
        return o.ToString();
    }
}

/// <summary>Форма слова при числе. По-русски — три: «серия», «серии», «серий»; у других языков их число и порядок своё: one, two, few, many, other</summary>
public static class Plurals {
    private static readonly string[] order = ["zero", "one", "two", "few", "many", "other"];
    /// <summary>Какие случаи бывают у целых чисел языка</summary>
    private static readonly System.Collections.Concurrent.ConcurrentDictionary<string, string[]> met = new();

    public static int Russian(int n) { var a = Math.Abs(n) % 100; var b = a % 10; return a is >= 11 and <= 19 ? 2 : b == 1 ? 0 : b is >= 2 and <= 4 ? 1 : 2; }
    public static int Form(int n) {
        var code = Lang.Code;
        if (code == "ru") return Russian(n);
        var cases = met.GetOrAdd(code, c => { var some = Enumerable.Range(0, 201).Select(k => Rule(c, k)).ToHashSet(); return [.. order.Where(some.Contains)]; });
        var i = Array.IndexOf(cases, Rule(code, Math.Abs(n)));
        return i < 0 ? cases.Length - 1 : i;
    }
    /// <summary>Свои языки знаем сами, остальные — правила системы</summary>
    internal static string Rule(string code, int n) => code switch {
        "ru" or "uk" => Russian(n) switch { 0 => "one", 1 => "few", _ => "many" },
        "en" => n == 1 ? "one" : "other",
        _ => Icu.Plural(code, n) ?? (n == 1 ? "one" : "other"),
    };
}
