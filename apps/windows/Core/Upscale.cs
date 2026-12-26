namespace DalyCinema.Core;

/// <summary>Что выбрал человек в «Улучшении». Правила — docs/upscale.md</summary>
public enum Upscale { Off, Auto, Light, Fine, Max }

public static class Upscales {
    public static string Name(this Upscale u) => u switch { Upscale.Auto => L("Авто"), Upscale.Light => L("Лёгкое"), Upscale.Fine => L("Чёткое"), Upscale.Max => L("Максимальное"), _ => L("Выключено") };
    /// <summary>Имя самой сети: его не переводят</summary>
    public static string? Sign(this Upscale u) => u switch { Upscale.Light => "Anime4K", Upscale.Fine => "ArtCNN 16", Upscale.Max => "ArtCNN 32", _ => null };
    /// <summary>Файл сети; `clean` — обученная заодно убирать шум. У лёгкой такой пары нет</summary>
    public static string File(this Upscale u, bool clean) => u switch { Upscale.Max => "max", Upscale.Fine => "fine", _ => "light" } + (clean && u > Upscale.Light ? "-clean" : "");

    /// <summary>Рисованное: у мультфильмов отдельного признака нет, только жанр на языке библиотеки</summary>
    public static bool Drawn(this TitleCard t) => t.Anime || t.Genres.Any(g => g.ToLowerInvariant() is ['м', 'у', 'л', 'ь', 'т', ..] or ['а', 'н', 'и' or 'і', 'м', ..] or ['a', 'n', 'i', 'm', ..]);

    // Чего это устройство не тянет: «1920x1080 fine 1798100000», по строке на размер кадра. В аккаунт не пишем: оно слабое, а другие нет

    /// <summary>Выше этого на таком кадре не пробуем; Off — не тянет ничего, null — предела нет. Через три дня забывается: видеокарта могла быть занята</summary>
    public static Upscale? Limit(string? kept, (double w, double h) size, DateTimeOffset now) =>
        Limits(kept, now).Where(l => l.size == Size(size)).Select(l => (Upscale?)l.most).FirstOrDefault();
    public static string Limited(string? kept, (double w, double h) size, Upscale most, DateTimeOffset now) =>
        string.Join('\n', Limits(kept, now).Where(l => l.size != Size(size)).Append((size: Size(size), most, at: now)).Select(l => $"{l.size} {l.most.Raw()} {l.at.ToUnixTimeSeconds()}"));
    private static string Size((double w, double h) s) => $"{(int)s.w}x{(int)s.h}";
    private static IEnumerable<(string size, Upscale most, DateTimeOffset at)> Limits(string? kept, DateTimeOffset now) {
        foreach (var line in kept?.Split('\n') ?? [])
            if (line.Split(' ') is [var size, var most, var at] && Enum.TryParse<Upscale>(most, true, out var u) && long.TryParse(at, out var t) && now.ToUnixTimeSeconds() - t < 3 * 86400) yield return (size, u, DateTimeOffset.FromUnixTimeSeconds(t));
    }

    /// <summary>Во сколько раз экран больше кадра. Ближе разницы не видно, а видеокарта занята: замеры — docs/upscale.md</summary>
    public const double Worth = 1.3;
    /// <summary>
    /// Где кадр `video` стоит в окне `room` и что от него видно. `fill` — кадр шире окна, края обрезаны. Всё — в точках экрана;
    /// `from` и `part` — доли самого кадра: откуда видно и сколько; `Bigger` — экран заметно больше кадра, улучшать есть смысл
    /// </summary>
    public readonly record struct Place(double X, double Y, double Width, double Height, double FromX, double FromY, double PartX, double PartY, bool Bigger);
    public static Place? Fit((double width, double height) video, (double width, double height) room, bool fill) {
        if (video is not { width: > 0, height: > 0 } || room is not { width: >= 1, height: >= 1 }) return null;
        var (kx, ky) = (room.width / video.width, room.height / video.height);
        var k = fill ? Math.Max(kx, ky) : Math.Min(kx, ky);
        var (w, h) = (video.width * k, video.height * k);
        var (x, y) = ((room.width - w) / 2, (room.height - h) / 2);
        // На экране — целые точки: иначе картинка расплылась бы на полточки
        var (left, top) = (Math.Round(Math.Max(0, x)), Math.Round(Math.Max(0, y)));
        var (wide, tall) = (Math.Round(Math.Min(room.width, x + w)) - left, Math.Round(Math.Min(room.height, y + h)) - top);
        if (wide < 1 || tall < 1) return null;
        var (part, half) = (Math.Min(1, room.width / w), Math.Min(1, room.height / h));
        return new(left, top, wide, tall, (1 - part) / 2, (1 - half) / 2, part, half, k >= Worth);
    }
}

/// <summary>
/// Решает раз в секунду, какая сеть по силам: по замерам, а не по названию видеокарты. Начинает с лёгкой и поднимается до выбранной:
/// неподъёмную не включает даже по просьбе — секунды рывков хуже обычной картинки
/// </summary>
public sealed class Tuner {
    /// <summary>Во сколько раз следующая сеть тяжелее этой. Это повод попробовать, а не решение: под лёгкой работой видеокарта дремлет и считает медленнее, чем может</summary>
    private static double Heavier(Upscale from) => from == Upscale.Light ? 2.5 : 3.5;
    private readonly Upscale choice;
    private Upscale ceiling;
    private readonly Upscale asked;
    private int slow, tight, stuck;
    private bool told;
    /// <summary>Что считать сейчас; Off — устройство не тянет ничего</summary>
    public Upscale Now { get; private set; }

    /// <summary>`known` — на чём остановились в прошлый раз на таком же кадре, `limit` — выше чего это устройство не тянет</summary>
    public Tuner(Upscale choice, Upscale? known = null, Upscale? limit = null) {
        this.choice = choice;
        ceiling = choice == Upscale.Auto ? Upscale.Max : choice;
        if (limit < ceiling) ceiling = limit.Value;
        asked = ceiling;
        var start = known is { } k and > Upscale.Auto ? k : Upscale.Light;
        Now = start < ceiling ? start : ceiling;
    }

    /// <summary>`ms` — сколько видеокарта считала кадр, `frame` — сколько кадр живёт на экране, `missed` — доля пропущенных. true — выбранное не по силам, работает сеть легче</summary>
    public bool Second(double ms, double frame, double missed, bool battery) {
        if (Now == Upscale.Off || frame <= 0) return false;
        slow = ms > frame * 0.75 || missed > 0.1 ? slow + 1 : 0;
        if (slow >= 3) { Lower(); return true; }
        // Одна медленная секунда ещё ничего не значит: видеокарта могла не успеть проснуться
        tight = ms > frame / 2 ? tight + 1 : 0;
        if (Now > Upscale.Light && tight >= 2) { Lower(); return false; }
        var most = choice == Upscale.Auto && battery && ceiling > Upscale.Fine ? Upscale.Fine : ceiling;
        if (Now > most) (Now, slow, tight) = (most, 0, 0);
        else if (Now < most && missed == 0 && ms * Heavier(Now) <= frame) (Now, slow, tight, stuck) = (Now + 1, 0, 0, 0);
        else if (choice != Upscale.Auto && !told && Now < asked && ++stuck >= 3) { ceiling = Now; return told = true; }
        return false;
    }
    /// <summary>Выше этого уже не пробуем: иначе картинка менялась бы туда-сюда</summary>
    private void Lower() => (Now, ceiling, slow, tight) = (Now == Upscale.Light ? Upscale.Off : Now - 1, Now == Upscale.Light ? Upscale.Off : Now - 1, 0, 0);
}
