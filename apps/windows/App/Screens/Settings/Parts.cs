using System.Runtime.CompilerServices;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Streams;

namespace DalyCinema.Ui;

/// <summary>То, что плагины добавляют к другим экранам</summary>
static class PluginParts {
    private static AppModel app => App.Now.Model;

    /// <summary>Значок плагина: картинка, а пока её нет — знак из набора</summary>
    public static UIElement Icon(string? icon, double size = 32) {
        var sign = Sign(Ic.plugin, Math.Round(size * 0.5), Ink.Text2).Center().Mid();
        var g = Box(Plate(null, Ink.Ink3, size * 0.22), sign).Size(size, size).Left().Mid();
        if (icon != null) Launch(async ct => {
            var b = await Drawn(icon, ct);
            if (b == null || ct.IsCancellationRequested) return;
            sign.Visibility = Visibility.Collapsed;
            g.Children.Add(Plate(null, new ImageBrush { ImageSource = b, Stretch = Stretch.Uniform }, size * 0.22));
        });
        return g.Mute();
    }
    /// <summary>SVG сервер отдаёт готовой картинкой; прежний так не умеет — тогда остаётся знак</summary>
    private static async Task<BitmapImage?> Drawn(string icon, CancellationToken ct) {
        if (!icon.StartsWith("data:")) return app.Api?.Icon(icon) is { } url ? await Pictures.Get(url, ct) : null;
        if (icon.StartsWith("data:image/svg") || icon.IndexOf(";base64,", StringComparison.Ordinal) is not (> 0 and var at)) return null;
        try {
            using var s = new InMemoryRandomAccessStream();
            using (var w = new DataWriter(s.GetOutputStreamAt(0))) { w.WriteBytes(Convert.FromBase64String(icon[(at + 8)..])); await w.StoreAsync(); }
            var b = new BitmapImage();
            await b.SetSourceAsync(s);
            return b;
        } catch (Exception e) when (e is not OperationCanceledException) { return null; }
    }
    /// <summary>Имена значков приходят по-яблочному</summary>
    public static string Symbol(string? icon) => PluginAction.SymbolOf(icon) switch {
        "arrow.clockwise" => Ic.refresh, "arrow.up.right" => Ic.external, "arrow.down.circle" => Ic.download, "star" => Ic.star, "bell" => Ic.bell, "trash" => Ic.trash, _ => Ic.plugin,
    };
    /// <summary>Страница своего сервера или https: ни `file:`, ни других приложений</summary>
    public static Uri? SafeLink(string? s) {
        if (s == null || app.Api is not { } api) return null;
        if (s.StartsWith('/')) return s.StartsWith("//") || s.StartsWith("/\\") ? null : api.Resolve(s);
        if (!Uri.TryCreate(s, UriKind.Absolute, out var u)) return null;
        // Домашний сервер бывает и без сертификата — свои страницы у него настоящие
        return u.Scheme == "https" || u.Scheme == "http" && u.Host == api.Base.Host && u.Port == api.Base.Port ? u : null;
    }

    private static readonly ConditionalWeakTable<TitleModel, PluginActions> known = [];
    /// <summary>Действия плагинов на странице тайтла — для меню «Ещё». Список живой: приходит с сервера</summary>
    public static Func<IReadOnlyList<Item>> Actions(TitleModel model) {
        var a = new PluginActions(app, model, Here<Stack>());
        known.AddOrUpdate(model, a);
        return a.Items;
    }
    /// <summary>«Плагины…» в меню серии; предложить нечего — null. Работает там, где уже позвали Actions</summary>
    public static Item? EpisodeItem(TitleModel model, Episode e) => known.TryGetValue(model, out var a) ? a.EpisodeItem(e) : null;

    /// <summary>Разделы плагинов на странице тайтла; нет — места не занимает</summary>
    public static UIElement Sections(TitleModel model) {
        var (space, stack) = (Here<Space>(), Here<Stack>());
        var list = new State<Lossy<PluginSection>>();
        Launch(() => model.Id, async (id, ct) => {
            if (id.Length == 0 || app.Api is not { } api) return;
            // Страница их не ждёт, и о сбое молчим: без них она такая же
            try { list.Value = await api.Get<Lossy<PluginSection>>("/api/plugins/sections", [("title", id)], Api.Patient, ct); } catch (ApiError) { }
        });
        return Live(() => list.Value.Count > 0, any => !any ? null : Each(() => list.Value, p => p.Id, p => Column(16,
            Row(12, Icon(p.Icon), Head(p.Title, 19, lines: 1).Grow()).Side(),
            PluginBlocks.Make(() => p.Blocks, () => space.Pad, new() { Go = path => stack.Open(new Route.Plugin(p.PluginId, p.Plugin, path)) })), 40));
    }
}

/// <summary>Дела плагинов для тайтла: пункты меню готовятся, как только страница загрузилась</summary>
sealed class PluginActions {
    private readonly AppModel app; private readonly TitleModel model; private readonly Stack stack; private readonly Owner owner = Owner.Now!;
    private readonly State<Lossy<PluginAction>> all = new();
    /// <summary>У серий плагинам тоже есть что предложить</summary>
    private readonly State<bool> forEpisodes = new();
    private bool busy;

    public PluginActions(AppModel app, TitleModel model, Stack stack) {
        (this.app, this.model, this.stack) = (app, model, stack);
        Launch(() => model.Value?.Id, async (id, ct) => { if (id != null) all.Value = await Find(null, ct); });
        // Серии приезжают после страницы: любой из них хватит, чтобы узнать, есть ли что предложить
        Launch(() => model.Value == null ? null : model.Value.Rest.Target?.EpisodeId ?? (model.Season is { } s ? model.Episodes[s]?.FirstOrDefault()?.Id : null), async (e, ct) => { if (e != null) forEpisodes.Value = (await Find(e, ct)).Count > 0; });
    }
    // Плагин не ответил или сервер старше — меню просто короче
    private async Task<Lossy<PluginAction>> Find(string? episode, CancellationToken ct = default) {
        try { return app.Api is { } api ? await api.Get<Lossy<PluginAction>>("/api/plugins/actions", [("title", model.Id), ("episode", episode)], ct: ct) : default; } catch (ApiError) { return default; }
    }

    public IReadOnlyList<Item> Items() => [.. all.Value.Select(a => ItemOf(a, null))];
    private Item ItemOf(PluginAction a, string? episode, Action? first = null) => new(a.Label, () => { first?.Invoke(); Start(a, episode); }, PluginParts.Symbol(a.Icon));
    public Item? EpisodeItem(Episode e) => !forEpisodes.Value ? null : new Item(L("Плагины…"), () => app.Go(async () => {
        var found = await Find(e.Id);
        if (found.Count == 0) { app.Say(L("Для этой серии плагинам предложить нечего")); return; }
        owner.Do(() => { Panel(Format.Heading(Spoilers.Safe(e)), s => Column(0, found.Select(a => FormRow(a.Label, () => { s.Close(); owner.Do(() => Start(a, e.Id)); }, PluginParts.Symbol(a.Icon), arrow: false))), 440); });
    }), Ic.plugin);

    private void Start(PluginAction a, string? episode) {
        if (a.Confirm == null) Run(a, episode);
        else Ask(a.Confirm, null, new Item(a.Label, () => Run(a, episode)) { Danger = a.Icon == "trash" });
    }
    private void Run(PluginAction a, string? episode) {
        if (busy || app.Api is not { } api) return;
        busy = true;
        app.Go(async () => {
            try {
                var r = await api.Send<PluginDone>("POST", $"/api/plugins/{a.PluginId}/actions/{a.Key}", Wire.Body(("titleId", model.Id), ("episodeId", episode)), Api.Patient);
                var text = r.Message ?? L("«%@»: готово", a.Label);
                if (PluginParts.SafeLink(r.Link) is { } url && !owner.Gone) owner.Do(() => { Offer(text, url); }); else app.Say(text);
                if (r.Refresh == true) await model.Load();
            } finally { busy = false; }
        });
    }
    /// <summary>Чужая страница сама не открывается: сначала видно, какой это сайт</summary>
    private void Offer(string text, Uri url) => Ask(text, url.Host, new Item(L("Открыть"), () => {
        if (url.Host == app.Api?.Base.Host && app.RouteOf(url.PathAndQuery, NoticeKind.Unknown) is { } own) stack.Open(own); else OpenPage(url.AbsoluteUri);
    }));
}
