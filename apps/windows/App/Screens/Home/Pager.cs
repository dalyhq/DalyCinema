using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

static class PagerView {
    /// <summary>Сетка со страницами внутри прокрутки экрана</summary>
    public static Flex View<T>(this Pager<T> p, Action retry, Func<UIElement> empty, Func<T, UIElement> card) where T : notnull {
        var app = App.Now.Model;
        var grid = Posters(() => p.Items, p.Id, card, end: () => app.Go(p.More)).Side().ShowIf(() => p.Items.Count > 0).Bind(g => { g.OpacityTransition ??= new ScalarTransition { Duration = TimeSpan.FromMilliseconds(180) }; g.Opacity = p.Stale ? 0.4 : 1; });
        return Column(22, Live(() => (some: p.Items.Count > 0, p.Error, p.Loaded), k => k.some ? null : k.Error is { } e ? FailView(e, retry) : k.Loaded ? empty() : LoadingView()), grid,
            Live(() => (some: p.Items.Count > 0, p.Error, more: p.Next != null), k => !k.some ? null
                : k.Error is { } e ? Row(14, Txt(e, 14, color: Ink.Text3), GhostButton(L("Повторить"), () => { if (p.Next != null) app.Go(p.More); else retry(); }, compact: true)).Side() : k.more ? Box(Spin(24).Center().Mid()).Size(height: 60) : null));
    }
}

/// <summary>Тайтлы сервера без отбора: жанр, полка сервера, «Мой список»</summary>
static class Titles {
    /// <summary>Страница GET /api/titles</summary>
    public static async Task<Chunk<TitleCard>> Fetch(Api api, (string, object?)[] query, string? at) {
        var p = await api.Get<Page<TitleCard>>("/api/titles", [.. query, ("cursor", at), ("limit", 60)]);
        return new(p.Items, p.NextCursor, Found: p.Total is { } n ? new(n, true) : null);
    }
    public static (string, object?)[] Parts(string query) => [.. query.Split('&', StringSplitOptions.RemoveEmptyEntries).Select(s => s.Split('=', 2)).Select(s => (Clean(s[0]), (object?)Clean(s.ElementAtOrDefault(1) ?? "")))];
    private static string Clean(string s) => Uri.UnescapeDataString(s.Replace('+', ' '));

    /// <summary>`on` — пока не нужен, ничего не спрашивает</summary>
    public static Flex View(string query, Func<UIElement> empty, Func<bool>? on = null, bool still = false) {
        var (app, place) = (App.Now.Model, Here<Place>());
        var pager = new Pager<TitleCard>(c => c.Id);
        var parts = Parts(query);
        Task Load() => app.Api is { } api ? pager.Load(query, app.Revision, at => Fetch(api, parts, at)) : Task.CompletedTask;
        Launch(() => place.Shown && on?.Invoke() != false ? app.Revision : -1, (n, _) => n < 0 ? Task.CompletedTask : Load());
        return pager.View(() => app.Go(Load), empty, c => PosterCard(c, null, still));
    }
    public static FrameworkElement Empty() => MessageView(Ic.films, L("Здесь пока пусто"), L("Когда на\u00A0сервере появятся видео, они окажутся здесь"));
}
