using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Открытые комнаты снаружи плеера. Свежесть списка — забота самих экранов: главная и страница тайтла спрашивают его, пока видны</summary>
static class Rooms {
    /// <summary>Полка открытых комнат «Смотреть вместе» на главной; комнат нет — места не занимает</summary>
    public static UIElement Shelf() {
        var app = App.Now.Model;
        return Live(() => app.Rooms.Count > 0, any => any ? ShelfView(L("Смотрят вместе"), Lazy.Strip(() => app.Rooms, r => r.Id, r => Card(app, r), Metrics.Still * 9 / 16)) : null);
    }
    private static UIElement Card(AppModel app, Room r) {
        var sub = Format.Join(" · ", r.Host.Name, Format.People(r.People.Count), r.Episode is { } e ? Format.Episode(Spoilers.Safe(e)) : null);
        // Кадр неувиденной серии — спойлер: вместо него общий кадр тайтла
        var still = r.Episode is { } x && !Spoilers.Hides(x) ? x.Still : null;
        return MediaCard(still ?? r.Title.Backdrop ?? r.Title.Poster, Metrics.Still, 16.0 / 9, r.Title.Title, sub, () => app.Go(() => app.Join(r.Id)), L("Присоединиться: %@, %@", r.Title.Title, sub), null, null, null, null,
            Plate(Sign(Ic.peopleFill, 28, Ink.Of(Ink.White(0.92))).Center().Mid(), Ink.Of(Ink.Black(0.25)), Metrics.Radius));
    }

    /// <summary>«Присоединиться» на странице тайтла, если его сейчас смотрят вместе</summary>
    public static UIElement Join(TitleModel model) {
        var app = App.Now.Model;
        return Live(() => app.Rooms.FirstOrDefault(r => r.Title.Id == model.Id) is { } r ? (r.Id, r.Host.Name) : ((string Id, string Name)?)null, k => k is not { } r ? null
            : GhostButton(L("Присоединиться: %@", r.Name), () => app.Go(() => app.Join(r.Id)), Ic.people).Tip(L("%@ зовёт смотреть вместе", r.Name)));
    }
}
