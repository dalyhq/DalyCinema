using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>«Мои сериалы» сверху раздела и вопрос о любимой озвучке</summary>
static class MyShows {
    public static async Task<IReadOnlyList<MyShow>> Fetch(Api api, Scope scope, CancellationToken ct) {
        // Старый сервер этого не умеет
        try { return await api.Get<Lossy<MyShow>>("/api/watching", [("section", scope.Raw())], ct: ct); } catch (ApiError e) when (e.IsNotFound) { return []; }
    }
    public static UIElement Line(Func<IReadOnlyList<MyShow>> shows) => ShelfView(L("Мои сериалы"), Lazy.Strip(shows, s => s.Id, Card, Metrics.Still * 9 / 16));

    private static Press Card(MyShow show) {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        var (text, t, c) = (Format.Show(show), show.Target, show.Title);
        void Info() => stack.Open(new Route.Title(c.Id, c));
        // Отложенное и брошенное уходят из «Моих сериалов» и «Продолжить»
        void Shelve(WatchStatus to) => app.Go(() => app.Act(null, a => a.Call("PUT", $"/api/titles/{c.Id}/status", Wire.Body(("status", to)))));
        Item?[] Items() => [
            t == null ? null : GlanceMenu.PlayItem(c.Id, t), Recall.Item(t, c.Title), GlanceMenu.InfoItem(c),
            t?.EpisodeId is { } e ? new(L("Отметить серию просмотренной"), () => app.Go(() => app.SetWatched(c.Id, true, episodeId: e)), Ic.checkCircle) : null,
            new(L("Отложить"), () => Shelve(WatchStatus.Paused), Ic.pauseCircle), new(L("Бросить"), () => Shelve(WatchStatus.Dropped), Ic.xCircle),
        ];
        // Кадр следующей серии — уже спойлер
        var hidden = t != null && Spoilers.Hides(t);
        return MediaCard(hidden ? c.Backdrop ?? c.Poster ?? show.Still : show.Still ?? c.Backdrop ?? c.Poster, Metrics.Still, 16.0 / 9, c.Title, Format.Brief(show), () => { if (t != null) app.Play(t); else Info(); },
            (t == null ? "" : L("Смотреть, ")) + $"{c.Title}, {text.Sub}, {text.Note}", null, () => hidden && c.Backdrop == null && c.Poster == null, () => new GlanceItem(c) { Target = t }, (e, at) => { GlanceHover.Close(); Menu(e, [.. Items().OfType<Item>()], at); },
            // Чего включить нельзя, то тише
            t == null ? [Plate(null, Ink.Of(Ink.Black(0.45)), Metrics.Radius)] : PlayMark(t)).Tip(text.Note);
    }

    /// <summary>Любимая студия понятна из просмотров: предложим отметить её. Отказ помнит сервер</summary>
    public static UIElement Ask(Loader<MyDubs> mine, Studio studio) {
        var app = App.Now.Model;
        void Answer(bool yes) {
            if (app.Me?.Settings is not { } now) return;
            if (mine.Value is { } v) mine.Value = v with { Suggest = null };
            app.Go(() => app.UpdateSettings(yes ? Wire.Body(("audioStudios", now.AudioStudios.Append(studio.Id).ToArray())) : Wire.Body(("dubsDeclined", (now.DubsDeclined ?? []).Append(studio.Id).ToArray()))));
        }
        return Box(Column(4, Txt(L("Вы\u00A0часто смотрите в\u00A0озвучке %@. Отмечать её и\u00A0сообщать о\u00A0новых сериях?", studio.Name), 14, color: Ink.Text2), Row(30, TextButton(L("Отмечать"), () => Answer(true)), TextButton(L("Не\u00A0нужно"), () => Answer(false), quiet: true))).Max(Metrics.Column).Left()).Side();
    }
}
