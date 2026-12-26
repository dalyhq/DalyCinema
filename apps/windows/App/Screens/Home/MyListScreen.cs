using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Своё: список «посмотреть потом» и подборки</summary>
static class MyListScreen {
    public static UIElement Make() {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        var sets = new State<bool>();
        var all = Loader.Of(async (a, ct) => (IReadOnlyList<CollectionCard>)[.. await a.Get<Lossy<CollectionCard>>("/api/collections", ct: ct)], () => app.Revision);
        void New() => CollectionParts.Form(null, c => stack.Open(new Route.Collection(c.Id, c.Title)));
        return Screen(L("Мой\u00A0список"), () => Column(0,
            Row(8, Chip(() => L("Список"), () => sets.Value = false, () => !sets.Value, quiet: true), Chip(() => L("Подборки"), () => sets.Value = true, () => sets.Value, quiet: true)).Side(0, 16),
            Titles.View("inList=true&sort=added", () => MessageView(Ic.bookmark, L("Список пуст"), L("Добавляйте сюда то, что хочется посмотреть: кнопка «В список» есть у каждого тайтла")), () => !sets.Value).ShowIf(() => !sets.Value),
            Column(0, Live(() => (all.Value == null, all.Value?.Count == 0, all.Error), k => k.Item1 ? k.Error is { } e ? FailView(e, all.Again) : LoadingView()
                    : k.Item2 ? MessageView(Ic.stack, L("Подборок пока нет"), L("Соберите фильмы и\u00A0сериалы под настроение, для вечера или для семьи."), L("Новая подборка"), New) : null),
                Lazy.Grid(() => all.Value ?? [], c => c.Id, CollectionParts.Tile, 260, CollectionParts.Aspect, CardTextHeight).Side()).ShowIf(() => sets.Value)),
            () => SignButton(Ic.plus, L("Новая подборка"), New).ShowIf(() => sets.Value));
    }
}
