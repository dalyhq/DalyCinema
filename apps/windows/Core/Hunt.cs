namespace DalyCinema.Core;

// Поиск раздач: что известно об источниках и порядок строк. Сам поиск — `api.Events(…/releases/live)` и `…/look`, разбор — LiveEvent.

/// <summary>Источник поиска и что он сказал</summary>
public sealed record HuntSource(string Id, string Name, string State = "search") {
    /// <summary>Ответа нет и уже не будет</summary>
    public bool Silent => State is "failed" or "resting" or "offline";
    /// <summary>Дело за человеком: нужен его аккаунт</summary>
    public bool Mine => State == "account";
}
/// <summary>События `start` и `source` живого поиска</summary>
public sealed record HuntStart(Lossy<HuntSource> Sources = default);
public sealed record HuntSaid(string Id, string State);

public static class Hunt {
    public static Lossy<HuntSource> Heard(Lossy<HuntSource> list, HuntSaid s) => [.. list.Select(x => x.Id == s.Id ? x with { State = s.State } : x)];
    /// <summary>Поток кончился, а источник так и не ответил</summary>
    public static Lossy<HuntSource> Hushed(Lossy<HuntSource> list) => [.. list.Select(x => x.State is "search" or "slow" ? x with { State = "failed" } : x)];
    /// <summary>Сервер старше приложения ищет одним ответом</summary>
    public static Lossy<HuntSource> Of(ReleaseList list) => [.. list.Failed.Select((f, i) => new HuntSource($"{i}", f.Indexer, f.Mine ? "account" : "failed"))];

    /// <summary>Повтор — на своё место: строки под рукой не ездят</summary>
    public static Lossy<TitleRelease> Merged(Lossy<TitleRelease> rows, Lossy<TitleRelease> more, bool add) {
        var fresh = new Dictionary<string, TitleRelease>();
        foreach (var r in more) fresh[r.Id] = r;
        var ids = rows.Select(r => r.Id).ToHashSet();
        return [.. rows.Select(r => fresh.TryGetValue(r.Id, out var n) ? n with { Recommended = r.Recommended } : r), .. add ? more.Where(r => ids.Add(r.Id)) : []];
    }
    /// <summary>Лучшие вперёд; негодные, о которых рассказал осмотр, уходят</summary>
    public static Lossy<TitleRelease> Ranked(Lossy<TitleRelease> rows, LiveEnd end) {
        var place = (end.Order ?? []).Index().DistinctBy(x => x.Item).ToDictionary(x => x.Item, x => x.Index);
        return [.. rows.Where(r => r.Rejected == null).OrderBy(r => r.Id == end.Best ? -1 : place.GetValueOrDefault(r.Id, int.MaxValue)).Select(r => r with { Recommended = r.Id == end.Best })];
    }
    public static string? Failures(Lossy<HuntSource> list) => Format.Join(", ", list.Where(s => s.Silent).Select(s => s.Name)) is { } names ? L("Не\u00A0ответили: ") + names : null;
    public static string? Waiting(Lossy<HuntSource> list) => Format.Join(", ", list.Where(s => s.Mine).Select(s => s.Name)) is { } names ? L("Нужен ваш аккаунт: %@", names) : null;

    // Отбор над списком

    public const string Original = "original";
    public static readonly IReadOnlyList<string> Qualities = ["4K", "1080p", "720p", "SD", "?"];
    public static string Quality(TitleRelease r) => r.Height switch { >= 1300 => "4K", > 800 => "1080p", >= 700 => "720p", not null => "SD", _ => r.Sd == true ? "SD" : "?" };
    /// <summary>«k:dub» — вид перевода, «s:Имя» — студия, original — есть звук оригинала</summary>
    public static IReadOnlyList<string> Voices(TitleRelease r) {
        static string? Voice(string? v) => v is null or Original ? v : "k:" + v;
        return [.. new[] { Voice(r.Voice), r.Original == true ? Original : null }.Concat(r.Studios.Select(s => "s:" + s)).Concat((r.Inside?.Audio ?? []).SelectMany(a => new[] { Voice(a.Voice), a.Studio == null ? null : "s:" + a.Studio }))
            .OfType<string>().Distinct().Where(v => !v.StartsWith("k:", StringComparison.Ordinal) || Format.DubKind(v[2..]) != null)];
    }
    public static bool Fits(TitleRelease r, string? quality, string? voice) => (quality == null || Quality(r) == quality) && (voice == null || Voices(r).Contains(voice));
    public static string QualityName(string q) => q == "?" ? L("Качество не\u00A0указано") : q;
    public static string VoiceName(string v) => v == Original ? L("Оригинал") : v.StartsWith("k:", StringComparison.Ordinal) ? Format.DubKind(v[2..]) ?? v : v[2..];
}
