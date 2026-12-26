using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Человек: кто это и что с ним есть на сервере</summary>
static class PersonScreen {
    public static UIElement Make(string id, string name) {
        var app = App.Now.Model;
        var person = Loader.Of((api, ct) => api.Get<PersonDetail>($"/api/people/{Uri.EscapeDataString(id)}", ct: ct), () => app.Revision);
        return Screen(() => person.Value?.Name ?? name, () => Loadable(person, p => Column(28,
            Row(20, Portrait(p).Top(), Column(8, Heading(p.Name, 28), p.Bio is { Length: > 0 } bio ? Overview(bio, 15, 6) : null).Max(Metrics.Column).Left().Mid().Grow()).Side(top: 12),
            p.Titles.Count == 0 ? null : Column(12, ShelfHeader(L("На сервере")), Posters(() => p.Titles, c => c.Id, c => PosterCard(c, null)).Side()))));
    }
    private static UIElement Letters(string name) => Txt(string.Concat(name.Split(' ', StringSplitOptions.RemoveEmptyEntries).Take(2).Select(w => w[0])), 30, Weight.Semi, Ink.Text3, 1).Center().Mid();
    private static Microsoft.UI.Xaml.Controls.Grid Portrait(PersonDetail p) => (p.Photo != null ? Picture(p.Photo, 120, false, Ink.Ink3, 60) : Box(Plate(null, Ink.Ink3, 60), Letters(p.Name))).Size(120, 120).Mute();
}
