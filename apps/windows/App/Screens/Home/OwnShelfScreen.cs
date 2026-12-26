using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Своя полка целиком и все свои полки</summary>
static class OwnShelfScreen {
    /// <summary>Отбор полки можно тут же поменять</summary>
    public static UIElement Make(OwnShelf shelf) {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        OwnShelf Now() => app.Shelves.List?.FirstOrDefault(s => s.Id == shelf.Id) ?? shelf;
        var all = new Catalog(shelf.Source, "all", shelf.Section, shelf);
        return Screen(() => Now().Title, () => all.View(), () => OwnShelfParts.More(Now, here: true, removed: () => stack.Back()));
    }

    /// <summary>Порядок — за ручку или стрелками. Новую заводят в каталоге, здесь об этом и сказано</summary>
    public static UIElement All() {
        var (app, stack, place) = (App.Now.Model, Here<Stack>(), Here<Place>());
        var asked = new State<bool>();
        Launch(() => place.Shown ? app.Revision : -1, async (n, _) => { if (n >= 0) { await app.Shelves.Refresh(app); asked.Value = true; } });
        IReadOnlyList<OwnShelf> List() => app.Shelves.List ?? [];
        void Move(int from, int to) => OwnShelfParts.Order(List().Moved(from, to));
        return Screen(L("Мои полки"), () => {
            var note = L("Новая полка\u00A0— это сохранённый отбор из\u00A0каталога");
            return Column(0, Live(() => (app.Shelves.List != null || asked.Value, List().Count > 0), k => !k.Item1 ? LoadingView() : k.Item2 ? null : MessageView(Ic.bookmark, L("Здесь пока пусто"), note)),
                Reorder.Rows(List, s => s.Id, s => s.Title, (s, handle) => {
                    int At() => List().Index().Where(x => x.Item.Id == s.Id).Select(x => x.Index).FirstOrDefault(-1);
                    return Column(0, Row(4, handle.Margin(left: -10).Bind(h => h.Visibility = List().Count > 1 ? Visibility.Visible : Visibility.Collapsed),
                        new Press(() => stack.Open(new Route.Own(s)), Column(2, Txt(s.Title, 15, Weight.Medium, lines: 1), Txt(Format.Join(" · ", s.Section.Title(), s.Source == CatalogSource.Server ? L("на\u00A0сервере") : null, s.Home ? L("на\u00A0главной") : null)!, 13, color: Ink.Text3, lines: 1)).Mid()) { MinHeight = 58, Padding = Pads(10, 7) }.Grow(),
                        OwnShelfParts.More(() => s, here: true, more: () => {
                            var i = At();
                            return [i > 0 ? new(L("Поднять выше"), () => Move(i, i - 1), Ic.up) : null, i >= 0 && i < List().Count - 1 ? new(L("Опустить ниже"), () => Move(i, i + 1), Ic.down) : null];
                        })), Hair());
                }, Move), Live(() => List().Count > 0, on => on ? FormNote(note).Margin(top: 14) : null));
        }, column: Metrics.Column);
    }
}
