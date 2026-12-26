namespace DalyCinema.Core;

/// <summary>Страница ответа: `Next` — с чего просить следующую, null — это всё</summary>
public sealed record Chunk<T>(IReadOnlyList<T> Items, string? Next, string? Title = null, Found? Found = null);

/// <summary>Список со страницами: следующая берётся, когда долистали почти до конца</summary>
public sealed class Pager<T>(Func<T, string> key) : Model where T : notnull {
    public string Id(T x) => key(x);
    public IReadOnlyList<T> Items { get => Read(field); private set => Write(ref field, value); } = [];
    public string? Next { get => Read(field); private set => Write(ref field, value); }
    public string? Title { get => Read(field); private set => Write(ref field, value); }
    public Found? Found { get => Read(field); private set => Write(ref field, value); }
    public string? Error { get => Read(field); private set => Write(ref field, value); }
    public bool Loaded { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Прежний список ещё на экране, новый загружается</summary>
    public bool Stale { get => Read(field); private set => Write(ref field, value); }
    private (string query, int revision)? token;
    private Func<string?, Task<Chunk<T>>>? page;
    private string? asked;
    private bool busy, again;
    private int run;
    // Страница бывает из пары тайтлов: набираем на экран
    private const int Screen = 24, Portion = 12;

    /// <summary>`revision` — тот же список, но отметки в нём могли измениться: длина и место остаются. Повторный вызов с тем же ничего не перезагружает. Отозванный вход — исключением</summary>
    public Task Load(string query, int revision, Func<string?, Task<Chunk<T>>> page) {
        var same = token == (query, revision);
        if (same && asked == query) return Task.CompletedTask;
        (asked, again) = (query, false);
        run++;
        // Передумали раньше, чем пришёл ответ: прежний список и есть нужный
        if (same) { (busy, Stale, Error) = (false, false, null); return Task.CompletedTask; }
        this.page = page;
        var other = token?.query != query;
        Stale = other && Items.Count > 0;
        return Fetch((query, revision), other ? Screen : Items.Count);
    }
    public Task More() {
        // Долистали, пока едет прошлая порция: попросим следом, второй раз об этом не скажут
        if (busy) again = true;
        return Next != null && !busy ? Fetch(null, Items.Count + Portion) : Task.CompletedTask;
    }

    private async Task Fetch((string, int)? reset, int goal) {
        if (page is not { } ask) return;
        var own = run;
        busy = true;
        Error = null;
        List<T> all = reset == null ? [.. Items] : [];
        var (at, empty, name, count) = (reset == null ? Next : null, 0, Title, Found);
        // Чужая база сдвигается между страницами: тайтл приходит дважды, а страница бывает пустой посередине
        var known = all.Select(key).ToHashSet();
        try {
            do {
                var p = await ask(at);
                if (own != run) return;
                if (at == null) count = p.Found;
                var fresh = p.Items.Where(x => known.Add(key(x))).ToList();
                all.AddRange(fresh);
                at = p.Next; name = p.Title;
                empty = fresh.Count == 0 ? empty + 1 : 0;
                if (empty == 6) at = null;
            } while (all.Count < goal && at != null);
            (Items, Next, Title, Found, Loaded) = (all, at, name, count, true);
            if (reset != null) token = reset;
        } catch (ApiError e) {
            if (own != run) return;
            // Прежний список под чужим запросом обманул бы, а тот же самый пусть остаётся: не обновились только отметки
            if (reset is { } r && token?.query != r.Item1) (Items, Next, Loaded, token) = ([], null, false, null);
            asked = null;
            Error = e.Message;
            if (e is ApiError.Unauthorized) throw;
        } finally { if (own == run) (busy, Stale) = (false, false); }
        if (own == run && again) { again = false; if (Error == null) await More(); }
    }
}
