using System.Globalization;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

namespace DalyCinema.Core;

// Стикеры на кадре. Числа и порядок те же, что у сайта: apps/web/app/utils/stickers.ts.

/// <summary>Встроенный рисунок (Id — имя), эмодзи (Id — он сам, картинки нет) или мем (Id — uuid)</summary>
public sealed partial record Sticker(
    string Id,
    string Name,
    string? ImageUrl = null,
    string? SoundUrl = null,
    double Width = 1,
    double Height = 1,
    bool Mine = false,
    string? By = null,
    // Гифка из поиска: у брошенной другими этого нет
    Sticker.GifFrom? Gif = null,
    // Значок звука: смайлик и имя цвета
    string? SoundIcon = null,
    string? SoundColor = null,
    // Видео со звуком: клип службы гифок или своё; ImageUrl — его немая картинка
    string? ClipUrl = null,
    // Чей звук положили поверх гифки: сама она в библиотеку не попадает
    string? Voice = null) {
    public sealed record GifFrom(string Slug, string Thumb, GifKind Kind, string Q);
    public bool Loud => SoundUrl != null || ClipUrl != null;
    /// <summary>Что можно озвучить: своё, встроенный рисунок (станет своим мемом) и гифку. У видео звук уже есть</summary>
    public bool Voiceable => ClipUrl == null && (Mine || Gif != null || Drawing == Id);
    public Sticker Voiced(Sticker? by) => this with { Voice = by?.Id, SoundUrl = by?.SoundUrl, SoundIcon = by?.SoundIcon, SoundColor = by?.SoundColor };
    /// <summary>Лежит у службы гифок, а не на нашем сервере</summary>
    public bool Foreign => ImageUrl?.StartsWith("http", StringComparison.Ordinal) == true;
    public double Aspect => Width > 0 && Height > 0 ? Width / Height : 1;
    /// <summary>Рисунок есть и в самом приложении</summary>
    public string? Drawing => Drawn.Match(ImageUrl ?? "") is { Success: true } m ? m.Groups[1].Value : null;
    [GeneratedRegex(@"^/stickers/([a-z]+)\.png\z")] private static partial Regex Drawn { get; }

    public static IReadOnlyList<Sticker> Drawings => [.. new[] {
        ("glasses", L("Крутые очки")), ("moustache", L("Усы")), ("nose", L("Клоунский нос")), ("crown", L("Корона")), ("tears", L("Рыдания")), ("lasers", L("Лазеры из глаз")),
        ("wig", L("Клоунский парик")), ("horns", L("Рога")), ("party", L("Праздничный колпак")), ("hearts", L("Глаза-сердечки")), ("steam", L("Пар из ушей")), ("boom", L("Бабах")),
    }.Select(s => new Sticker(s.Item1, s.Item2, $"/stickers/{s.Item1}.png"))];
    public static readonly IReadOnlyList<Sticker> Emoji = [.. new[] { "💀", "🤡", "🗿", "🍅", "💩", "🍿", "😱", "🤯", "👀", "💅", "🐸", "🥶" }.Select(e => new Sticker(e, e))];
    public const double Smallest = 0.08, Biggest = 0.7, StartSize = 0.24, ClipSize = 0.34;
    /// <summary>Дольше клип не держим, даже если он не кончился</summary>
    public const double ClipLong = 10;
    /// <summary>Столько секунд звука оставляет сервер</summary>
    public const double SoundLong = 6;
    public const long Heaviest = 50 << 20;
    public static readonly IReadOnlyList<string> Icons = ["🔊", "🎵", "😂", "🤣", "😭", "😱", "💀", "🤡", "🗿", "😡", "🤯", "🥶", "😏", "😎", "🤨", "🤔", "😴", "🤮", "🙈", "👀", "👏", "👍", "👎", "💪", "🙏", "💩", "🔥", "💥", "💣", "🚨", "📢", "🥁", "🎺", "🎸", "🎉", "❤️", "💔", "🐸", "🐱", "🐶"];
    public static readonly IReadOnlyList<string> Colors = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"];
    public static readonly TimeSpan Stick = TimeSpan.FromSeconds(5);
}

public enum GifKind { Gifs, Stickers, Clips }
/// <summary>GET /api/gifs: адрес службы, наш номер для неё и строгость. null — ключа на сервере нет, гифок тоже</summary>
public sealed record GifAccess(string Api, string Who, string Filter) { public override string ToString() => nameof(GifAccess); }

/// <summary>Ответ KLIPY. Служба просит не менять ни адреса картинок, ни порядок. То же на сайте: apps/web/app/utils/gifs.ts</summary>
public sealed record KlipyPage(KlipyPage.Body? Data = null) {
    public sealed record Picture(string Url, double Width, double Height, int Size);
    public sealed record Files(Dictionary<string, Picture>? Hd = null, Dictionary<string, Picture>? Md = null, Dictionary<string, Picture>? Sm = null, Dictionary<string, Picture>? Xs = null,
        // У клипов — по одному адресу на вид файла, размеры отдельно
        string? Mp4 = null, string? Webp = null, string? Gif = null);
    public sealed record Side(double Width, double Height);
    public sealed record Item(string Slug, string? Title = null, Files? File = null, [property: JsonPropertyName("file_meta")] Dictionary<string, Side>? Meta = null);
    public sealed record Body(Lossy<Item>? Data = null, [property: JsonPropertyName("has_next")] bool? HasNext = null);

    private const int heavy = 3_000_000;
    public IReadOnlyList<Sticker> Gifs(GifKind kind, string q) => [.. (Data?.Data ?? []).Select(i => {
        if (i.File is not { } f) return null;
        if (kind == GifKind.Clips) {
            if (f.Mp4 is not { } film || (f.Webp ?? f.Gif) is not { } still) return null;
            var side = i.Meta?.GetValueOrDefault("mp4") ?? i.Meta?.GetValueOrDefault("webp") ?? i.Meta?.GetValueOrDefault("gif") ?? new(16, 9);
            return new Sticker(still, i.Title ?? "", still, Width: side.Width, Height: side.Height, Gif: new(i.Slug, still, kind, q), ClipUrl: film);
        }
        static Picture? Of(Dictionary<string, Picture>? d, string way) => d?.GetValueOrDefault(way);
        if ((Of(f.Xs, "webp") ?? Of(f.Sm, "webp") ?? Of(f.Xs, "gif") ?? Of(f.Sm, "gif")) is not { } thumb) return null;
        // На кадр — крупную, но не такую, что доедет после самой шутки
        var big = new[] { Of(f.Md, "webp"), Of(f.Hd, "webp"), Of(f.Md, "gif"), Of(f.Hd, "gif") }.OfType<Picture>().Where(p => p.Size <= heavy).MinBy(p => p.Size) ?? thumb;
        return new Sticker(big.Url, i.Title ?? "", big.Url, Width: big.Width, Height: big.Height, Gif: new(i.Slug, thumb.Url, kind, q));
    }).OfType<Sticker>()];
    public static string? Url(GifAccess a, GifKind kind, string q, int page, string country, string kinds = "webp,gif") =>
        !Uri.TryCreate($"{a.Api}/{kind.Raw()}/{(q.Length == 0 ? "trending" : "search")}", UriKind.Absolute, out var u) || !Api.IsWeb(u) ? null
            : Api.With(u, [("page", page), ("per_page", 24), ("customer_id", a.Who), ("content_filter", a.Filter), ("locale", country), ("format_filter", kinds), ("q", q.Length == 0 ? null : q)]).AbsoluteUri;
}

/// <summary>Бросок: X и Y — середина, Size — ширина, всё в долях самой картинки. Поэтому у всех прилетает в одно лицо</summary>
public sealed record StickerThrow(string Id, string By, string Name, Sticker Sticker, double X, double Y, double Size) {
    /// <summary>Сколько секунд висеть: решаем сами</summary>
    [JsonIgnore] public double Life { get; init; } = Sticker.Stick.TotalSeconds;
    /// <summary>Поворот по часовой, если человек его задал</summary>
    public double? Angle { get; init; }
    /// <summary>Сам не повернул — чуть наклоняем, как наклейку: у каждого броска по-своему, но у всех зрителей одинаково.
    /// Примерку не наклоняем: очки должны сидеть ровно, и видео смотрят прямо</summary>
    public double Tilt => Angle ?? (Sticker.Drawing != null || Sticker.ClipUrl != null ? 0 : (int.TryParse(Id.Length > 2 ? Id[^2..] : Id, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out var n) ? n : 10) % 21 - 10);
}

/// <summary>Не чаще шести бросков за шесть с половиной секунд: больше сервер всё равно не передаст</summary>
public sealed class Throttle {
    private readonly List<double> times = [];
    public bool Allows(double now) {
        times.RemoveAll(t => now - t >= 6500);
        if (times.Count >= 6) return false;
        times.Add(now);
        return true;
    }
}

public static class Picture {
    public readonly record struct Box(double X, double Y, double Width, double Height);
    public readonly record struct Point(double X, double Y);

    /// <summary>Где на экране лежит картинка: без чёрных полос, а при обрезке — вместе с тем, что ушло за край</summary>
    public static Box Place(double width, double height, double aspect, bool filled) {
        var a = double.IsFinite(aspect) && aspect > 0 ? aspect : 16.0 / 9;
        var w = width / Math.Max(height, 1) > a == filled ? width : height * a;
        return new((width - w) / 2, (height - w / a) / 2, w, w / a);
    }
    /// <summary>Точка экрана → доли картинки. Мимо картинки — null</summary>
    public static Point? Hit(double x, double y, Box box) =>
        box.Width > 0 && box.Height > 0 && new Point((x - box.X) / box.Width, (y - box.Y) / box.Height) is { X: >= 0 and <= 1, Y: >= 0 and <= 1 } p ? p : null;
}
