using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace DalyCinema.Core;

/// <summary>
/// Cookie из браузера → одна строка для сервера. То же, что `apps/web/app/utils/cookies.ts`, и с теми же случаями в тестах:
/// расширения выгружают их по-разному и часто сразу со всех сайтов, а с устройства должно уйти только нужное.
/// Domain — без точки в начале; null — в тексте сайт не назван
/// </summary>
public sealed record Cookie(string Name, string Value, string? Domain = null, string Path = "/", Date? Expires = null) { public override string ToString() => $"{nameof(Cookie)} {Name}"; }
/// <summary>Until — самый поздний срок из взятых</summary>
public sealed record CookieTaken(string Line, Lossy<string> Names, string? Host, Date? Until, int Expired) { public override string ToString() => $"{nameof(CookieTaken)} {Names}"; }
/// <summary>Их здесь нет; есть, но других сайтов; у всех вышел срок</summary>
public enum CookieProblem { None, Alien, Stale }
public sealed class CookieError(CookieProblem problem) : Exception(problem.ToString()) { public CookieProblem Problem => problem; }

public static partial class Cookies {
    private enum Field { Title, Value, Domain, Path, Expires }

    [GeneratedRegex("^[a-z]+://")] private static partial Regex Scheme { get; }
    [GeneratedRegex("[/:].*$", RegexOptions.Singleline)] private static partial Regex Tail { get; }
    [GeneratedRegex(@"^[^\s;,=""()<>@:\\/\[\]?{}]+\z")] private static partial Regex Name { get; }
    [GeneratedRegex(@"^\.?[\p{L}\p{N}_-]+(\.[\p{L}\p{N}_-]+)*\z")] private static partial Regex Host { get; }
    [GeneratedRegex(@"(\d{2})-([A-Za-z]{3})-(\d{4})")] private static partial Regex Dashed { get; }

    private static string? Site(string s) => Tail.Replace(Scheme.Replace(s.Trim().ToLowerInvariant(), ""), "").TrimStart('.') is { Length: > 0 } t ? t : null;
    private static double? Number(string s) => double.TryParse(s, NumberStyles.Float, CultureInfo.InvariantCulture, out var n) ? n : null;
    private static Date? When(string s) {
        s = s.Trim();
        // Секунды или миллисекунды с 1970-го; дальше 9999 года календарь не идёт
        if (Number(s) is { } n) return n > 0 ? Date.FromUnixTimeMilliseconds((long)Math.Min(n > 1e11 ? n : n * 1000, 253_402_300_799_999)) : null;
        return Date.TryParse(Dashed.Replace(s, "$1 $2 $3"), CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal, out var d) ? d : null;
    }
    private static Cookie? Made(string name, string value, string domain = "", string path = "", string expires = "") {
        (name, value, path) = (name.Trim(), value.Trim(), path.Trim());
        // Перевод строки или «;» внутри значения подделал бы заголовок
        return Name.IsMatch(name) && !value.Any(c => c is ';' or < ' ' or (char)127) ? new(name, value, Site(domain), path.Length > 0 ? path : "/", When(expires)) : null;
    }
    private static Cookie? Made(Dictionary<Field, string> c) { string Of(Field f) => c.GetValueOrDefault(f, ""); return Made(Of(Field.Title), Of(Field.Value), Of(Field.Domain), Of(Field.Path), Of(Field.Expires)); }

    /// <summary>«Host raw», «expirationDate» и «Domain» — у каждого расширения свои названия одного и того же</summary>
    private static Field? Column(string s) {
        s = s.ToLowerInvariant();
        return string.Concat((s.EndsWith("raw", StringComparison.Ordinal) ? s[..^3] : s).Where(char.IsAsciiLetterLower)) switch {
            "name" or "key" => Field.Title,
            "value" or "content" => Field.Value,
            "domain" or "host" or "url" => Field.Domain,
            "path" => Field.Path,
            "expires" or "expiration" or "expirationdate" or "expiry" or "expiresmaxage" => Field.Expires,
            _ => null,
        };
    }

    private static List<Cookie>? FromJson(string text) {
        JsonDocument doc;
        try { doc = JsonDocument.Parse(text); } catch (JsonException) { return null; }
        using var _ = doc;
        var data = doc.RootElement;
        // Одно слово или число — тоже JSON, но не выгрузка
        if (data.ValueKind is not (JsonValueKind.Object or JsonValueKind.Array)) return null;
        var inner = data.ValueKind == JsonValueKind.Object && data.TryGetProperty("cookies", out var c) ? c : default;
        var list = data.ValueKind == JsonValueKind.Array ? data : inner;
        if (list.ValueKind != JsonValueKind.Array)
            return [.. (inner.ValueKind == JsonValueKind.Object ? inner : data).EnumerateObject().Where(p => p.Value.ValueKind == JsonValueKind.String).Select(p => Made(p.Name, p.Value.GetString()!)).OfType<Cookie>()];
        return [.. list.EnumerateArray().Where(i => i.ValueKind == JsonValueKind.Object).Select(i => {
            var cells = new Dictionary<Field, string>();
            foreach (var p in i.EnumerateObject()) if (p.Value.ValueKind is JsonValueKind.String or JsonValueKind.Number or JsonValueKind.True or JsonValueKind.False && Column(p.Name) is { } f) cells.TryAdd(f, p.Value.ToString());
            return Made(cells);
        }).OfType<Cookie>()];
    }
    /// <summary>Строка cookies.txt: сайт, поддомены, путь, https, срок, имя, значение. Вместо табуляции после копирования бывают пробелы</summary>
    private static Cookie? Netscape(string line) {
        var row = line.StartsWith("#HttpOnly_", StringComparison.OrdinalIgnoreCase) ? line[10..] : line;
        var c = row.Contains('\t') ? row.Split('\t') : row.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        return c.Length >= 6 && bool.TryParse(c[1], out _) && bool.TryParse(c[3], out _) && Number(c[4]) != null ? Made(c[5], string.Join(' ', c[6..]), c[0], c[2], c[4]) : null;
    }

    /// <summary>Столбцы строки; разделитель внутри кавычек — часть значения</summary>
    private static List<string> Cells(string line, char by) {
        var o = new List<string>();
        var cell = new StringBuilder();
        var quoted = false;
        for (var i = 0; i < line.Length; i++) {
            var c = line[i];
            if (c == '"' && quoted && i + 1 < line.Length && line[i + 1] == '"') { cell.Append('"'); i++; }
            else if (c == '"' && (quoted || string.IsNullOrWhiteSpace(cell.ToString()))) quoted = !quoted;
            else if (c == by && !quoted) { o.Add(cell.ToString().Trim()); cell.Clear(); }
            else cell.Append(c);
        }
        o.Add(cell.ToString().Trim());
        return o;
    }
    /// <summary>Таблица из инструментов разработчика или CSV. Без шапки порядок столбцов — как в Chrome</summary>
    private static List<Cookie> FromTable(IReadOnlyList<string> lines) {
        foreach (var by in "\t,;|") {
            Field?[] head = [.. Cells(lines[0], by).Select(Column)];
            if (!head.Contains(Field.Title) || !head.Contains(Field.Value)) continue;
            return [.. lines.Skip(1).Select(l => {
                var row = new Dictionary<Field, string>();
                foreach (var (f, v) in head.Zip(Cells(l, by))) if (f is { } k) row[k] = v;
                return Made(row);
            }).OfType<Cookie>()];
        }
        return [.. lines.Select(l => Cells(l, '\t') is [var name, var value, var domain, .. var rest] && Host.IsMatch(domain) ? Made(name, value, domain, rest.ElementAtOrDefault(0) ?? "", rest.ElementAtOrDefault(1) ?? "") : null).OfType<Cookie>()];
    }
    private static (string Key, string Value)? Pair(string s) => s.IndexOf('=') is var at and > 0 ? (s[..at].Trim(), s[(at + 1)..].Trim()) : null;
    private static Cookie? FromSetCookie(string line) {
        var parts = line[(line.IndexOf(':') + 1)..].Split(';', StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length == 0 || Pair(parts[0]) is not var (name, value)) return null;
        var own = new Dictionary<string, string>();
        // Названное дважды — первое
        foreach (var p in parts.Skip(1)) if (Pair(p) is var (k, v)) own.TryAdd(k.ToLowerInvariant(), v);
        return Made(name, value, own.GetValueOrDefault("domain", ""), own.GetValueOrDefault("path", ""), own.GetValueOrDefault("expires", ""));
    }

    /// <summary>Все cookie из текста, в каком бы виде их ни выгрузили</summary>
    public static IReadOnlyList<Cookie> Read(string text) {
        static bool Starts(string s, string with) => s.StartsWith(with, StringComparison.OrdinalIgnoreCase);
        var clean = text.TrimStart('\uFEFF').Trim();
        if (clean.Length == 0) return [];
        if (FromJson(clean) is { } json) return json;
        string[] lines = [.. clean.ReplaceLineEndings("\n").Split('\n').Where(l => !string.IsNullOrWhiteSpace(l))];
        Cookie[] file = [.. lines.Where(l => !l.StartsWith('#') || Starts(l, "#HttpOnly_")).Select(Netscape).OfType<Cookie>()];
        if (file.Length > 0) return file;
        string[] set = [.. lines.Where(l => Starts(l, "set-cookie:"))];
        if (set.Length > 0) return [.. set.Select(FromSetCookie).OfType<Cookie>()];
        return FromTable(lines) is { Count: > 0 } table ? table : [.. (Starts(clean, "cookie:") ? clean[7..] : clean).Split([';', '\n', '\r']).Select(p => Pair(p) is var (k, v) ? Made(k, v) : null).OfType<Cookie>()];
    }

    /// <summary>Отправил бы браузер cookie этого домена на адрес из правила: `films.example`, `*.films.example`, `films.example:8080`</summary>
    private static bool Suits(string domain, string rule) {
        var wild = rule.StartsWith("*.", StringComparison.Ordinal);
        var host = (wild ? rule[2..] : rule).Split(':')[0];
        // Домен из одного слова («com») не может быть общим для сайтов
        return domain == host || domain == "www." + host || domain.Contains('.') && host.EndsWith("." + domain, StringComparison.Ordinal) || wild && domain.EndsWith("." + host, StringComparison.Ordinal);
    }

    /// <summary>Только нужное этому сайту. У зеркал cookie разные, смешивать их нельзя: берутся те, которых больше. Нечего взять — CookieError</summary>
    public static CookieTaken Take(IReadOnlyList<Cookie> all, IReadOnlyList<string> hosts, Date? now = null) {
        if (all.Count == 0) throw new CookieError(CookieProblem.None);
        var at = now ?? Date.UtcNow;
        bool Alive(Cookie c) => c.Expires == null || c.Expires > at;
        var best = hosts.Select(h => (Host: h, List: all.Where(c => c.Domain != null && Suits(c.Domain, h)).ToArray())).Where(x => x.List.Length > 0).DefaultIfEmpty().MaxBy(x => x.List?.Count(Alive));
        var list = best.List ?? [.. all.Where(c => c.Domain == null)];
        if (list.Length == 0) throw new CookieError(CookieProblem.Alien);
        Cookie[] good = [.. list.Where(Alive)];
        if (good.Length == 0) throw new CookieError(CookieProblem.Stale);
        // Одно имя дважды: ближе к сайту та, у которой точнее домен, потом путь
        static int Near(Cookie c) => (c.Domain?.Length ?? 0) * 1000 + c.Path.Length;
        var taken = new OrderedDictionary<string, Cookie>();
        foreach (var c in good) if (!taken.TryGetValue(c.Name, out var was) || Near(c) >= Near(was)) taken[c.Name] = c;
        return new(string.Join("; ", taken.Values.Select(c => $"{c.Name}={c.Value}")), taken.Keys.ToLossy(), best.Host is { } host ? host.StartsWith("*.", StringComparison.Ordinal) ? host[2..] : host : null, taken.Values.Max(c => c.Expires), list.Length - good.Length);
    }
}
