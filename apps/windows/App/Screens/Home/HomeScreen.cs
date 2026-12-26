using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

/// <summary>Главная из двух половин: всё кино и своё</summary>
static class HomeScreen {
    public static UIElement Make() {
        var (app, space, place) = (App.Now.Model, Here<Space>(), Here<Place>());
        var home = Loader.Of((a, ct) => a.Get<Home>("/api/home", ct: ct), () => app.Revision);
        var explore = Loader.Of((a, ct) => Discover.Fetch(a, Scope.All, ct), () => app.Revision);
        var own = Loader.Of((a, ct) => OwnRow.Fetch(a, "home", ct), () => app.Revision);
        // Половины появляются вместе, но отставшую долго не ждём: одна не должна прятать другую
        var late = new State<bool>();
        Launch(async ct => { await Task.Delay(2500, ct); late.Value = true; });
        bool Ready() => home.Settled && explore.Settled && own.Settled || late.Value && (home.Value != null || explore.Value != null);
        var slides = Memo(() => Slide.All(explore.Value, home.Value).DistinctBy(s => s.Id).ToLossy());
        var rows = Memo(() => HomeRow.Mix(explore.Value, home.Value, own.Value).DistinctBy(r => r.Id).ToLossy());
        bool Closed() => explore.Value?.Enabled == false && AddsKey;
        // Комнаты открывают и закрывают без нас
        Launch(() => place.Shown && app.Player == null && App.Now.Window.Front, async (on, ct) => { while (on) { await app.RefreshRooms(); await Task.Delay(15_000, ct); } });

        UIElement Feed() => Column(0, Live(() => slides.Value, s => s.Count == 0 ? null : Slides.Billboard(s).Below(() => space.Compact ? 12 : 20)),
            Column(0, Live(() => home.Value?.Recap is { } r && !app.Recapped.Contains(r.Year) ? RecapInviteCard.Make(r) : null), Box(Rooms.Shelf()).ShowIf(() => app.Rooms.Count > 0),
                HomeRows.View(() => rows.Value, Scope.All).ShowIf(() => rows.Value.Count > 0), Live(() => Closed() ? Note() : null)).Gaps());
        UIElement Empty() => Live(() => home.Error is { } e ? FailView(e, () => { home.Again(); explore.Again(); own.Again(); })
            : Column(0, MessageView(Ic.films, L("В зале пока пусто"), L("Добавьте папку с видео в\u00A0настройках сервера на\u00A0сайте\u00A0— после сканирования всё появится здесь")), Closed() ? Note() : null));
        // Кадр заходит под шапку, а без него экран начинается ниже неё: это решается один раз, когда всё загрузилось
        return Live(() => !Ready() ? 0 : slides.Value.Count > 0 ? 1 : rows.Value.Count > 0 ? 2 : 3, now => Screen(L("Главная"), () => now switch { 0 => LoadingView(), 3 => Empty(), _ => Feed() }, Bell.Make, under: now == 1));
    }
    private static UIElement Below(this UIElement e, Func<double> gap) => Box(e).Bind(g => g.Margin = new(0, 0, 0, gap()));

    /// <summary>Сказать о ключе есть смысл только тому, кто может его добавить</summary>
    public static bool AddsKey => App.Now.Model.Me is { } me && me.Roles.Contains(Role.Admin) && me.Has(f => f.Catalogs);
    /// <summary>Без ключа TMDB витрина неполная</summary>
    public static UIElement Note() => Wrapped(26, 2, Txt(L("Без ключа TMDB здесь видно не\u00A0всё кино."), 14, color: Ink.Text3).Margin(top: 7), TextButton(L("Добавить ключ"), () => OpenPage(App.Now.Model.Api?.Resolve("/admin/system")?.AbsoluteUri))).Side();
}
