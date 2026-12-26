namespace DalyCinema;

/// <summary>Уведомления и заявки, которые ждут решения: числа у колокольчика и в меню</summary>
sealed class Inbox : Model {
    public int Unread { get => Read(field); private set => Write(ref field, value); }
    public int Pending { get => Read(field); set => Write(ref field, value); }
    public IReadOnlyList<Notice>? Items { get => Read(field); private set => Write(ref field, value); }
    public string? Error { get => Read(field); private set => Write(ref field, value); }

    public void Clear() { Unread = 0; Pending = 0; Items = null; Error = null; }

    public async Task Refresh(AppModel app) {
        if (app.Api is not { } api || app.Me is not { } me) return;
        try {
            var r = await api.Get<NoticeList>("/api/notifications");
            var shown = r.Items.Where(n => Notify.Fits(n, me)).ToList();
            Unread = shown.Count == r.Items.Count ? r.Unread : shown.Count(n => !n.Read);
            if (Items?.SequenceEqual(shown) != true) Items = shown;
            Error = null;
            app.Push.Seen(r.Items);
        } catch (ApiError e) {
            // Старый сервер уведомлений не шлёт
            if (e.IsNotFound) Items = []; else Error = e.Message;
        }
        // Число у меню необязательно
        if (me.CanApprove) try { Pending = (await api.Get<Lossy<TitleRequest>>("/api/requests", [("state", "pending")])).Count; } catch (ApiError) { }
    }

    /// <summary>Без списка — прочитано всё. Видно сразу, а при сбое возвращается как было</summary>
    public async Task Read(AppModel app, IReadOnlyCollection<string>? ids = null) {
        var (items, unread) = (Items, Unread);
        bool Fresh(Notice n) => !n.Read && (ids == null || ids.Contains(n.Id));
        var count = Items?.Count(Fresh) ?? 0;
        if (ids != null && count == 0) return;
        Items = Items?.Select(n => Fresh(n) ? n with { Read = true } : n).ToList();
        Unread = ids == null ? 0 : Math.Max(0, Unread - count);
        try { if (app.Api is { } api) await api.Call("POST", "/api/notifications/read", ids == null ? Wire.Body() : Wire.Body(("ids", ids))); } catch (ApiError e) { (Items, Unread) = (items, unread); app.Handle(e); }
    }
}

/// <summary>Свои полки человека: сохранённые отборы каталога</summary>
sealed class OwnShelves : Model {
    /// <summary>null — ещё не спрашивали или сервер их не знает</summary>
    public IReadOnlyList<OwnShelf>? List { get => Read(field); set => Write(ref field, value); }
    /// <summary>Сервер без своих полок: точного отбора у него тоже нет</summary>
    public bool Old { get => Read(field); set => Write(ref field, value); }

    public void Clear() { List = null; Old = false; }
    public async Task Refresh(AppModel app) {
        if (app.Api is not { } api) return;
        try { List = await api.Get<Lossy<OwnShelf>>("/api/shelves"); Old = false; } catch (ApiError e) { if (e.IsNotFound) { List = null; Old = true; } }
    }
}
