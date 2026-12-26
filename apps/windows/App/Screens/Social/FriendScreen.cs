using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Страница друга: чем занят, что понравилось и что смотрел</summary>
static class FriendScreen {
    private static AppModel app => App.Now.Model;

    public static UIElement Make(string id, string name) {
        var (place, stack, home) = (Here<Place>(), Here<Stack>(), Owner.Now!);
        var page = Loader.Of((api, ct) => api.Get<FriendPage>($"/api/friends/{id}", ct: ct), () => app.Revision);
        // Имя крупно стоит на самой странице: в шапке оно появляется, когда страницу прокрутили
        var gone = new State<bool>();
        string Name() => page.Value?.Friend.Name ?? name;
        void Leave() { if (place.Shown) stack.Back(); }
        void Part() => home.Do(() => { FriendsScreen.AskPart(Name(), null, () => app.Go(async () => { if (app.Api is { } api) await api.Call("DELETE", $"/api/friends/{id}"); Leave(); })); });

        Press more = null!;
        more = SignButton(Ic.more, L("Ещё"), () => home.Do(() => Menu(more, [new Item(L("Убрать из\u00A0друзей"), Part, Ic.minusCircle), .. Safety.Items(new Complaint(id, Name()), () => { Leave(); app.Touch(); })], end: true)));

        FriendPage v() => page.Value!;
        FrameworkElement Shelf(string title, Func<Lossy<TitleCard>> list) =>
            ShelfView(title, Lazy.Strip(() => list(), c => c.Id, c => PosterCard(c), Metrics.Poster * 1.5)).ShowIf(() => list().Count > 0);
        return Screen(() => page.Value == null || gone.Value ? Name() : "", () => People.Ready(page, page.Again, () => Column(32,
            Live(() => Who(v().Friend, stack)).Side().Also(g => g.EffectiveViewportChanged += (_, e) => gone.Value = e.EffectiveViewport.Y + Metrics.Top > g.ActualHeight && g.ActualHeight > 0),
            Live(() => v().Loved.Count + v().Recent.Count > 0 ? null : MessageView(Ic.film, v().Open ? L("Здесь появится то, что посмотрит друг") : L("Просмотры скрыты"), height: 220)),
            Shelf(L("Понравилось"), () => v().Loved), Shelf(L("Недавние просмотры"), () => v().Recent))),
            () => more.Margin(right: -10).ShowIf(() => page.Value != null));
    }

    private static UIElement Who(Friend f, Stack stack) => Column(18,
        Row(18, FriendFace(f.Name, f.AvatarUrl, f.Online, 72), Column(4, Head(f.Name, 26, Weight.Bold, 2).Also(t => t.TextWrapping = TextWrapping.Wrap), f.Status is { } s ? Txt(s, 14, color: Ink.Text2) : null).Grow()),
        f.Watching switch {
            null => null,
            { RoomId: { } room } => PlayButton(L("Присоединиться"), () => app.Go(() => app.Join(room)), Ic.people),
            { Title: var t } => GhostButton(L("Что это"), () => stack.Open(new Route.Title(t.Id, t))),
        });
}
