using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Своя полка — сохранённый отбор: назвать, показать на главной, переставить, убрать</summary>
static class OwnShelfParts {
    private static Task<bool> Edit(OwnShelf s, string done, params (string, object?)[] change) => App.Now.Model.Act(done, a => a.Call("PATCH", $"/api/shelves/{s.Id}", Wire.Body(change)));
    /// <summary>Порядок виден сразу, а при сбое возвращается прежний</summary>
    public static void Order(IReadOnlyList<OwnShelf> next) {
        var app = App.Now.Model;
        var was = app.Shelves.List;
        app.Shelves.List = next;
        app.Go(async () => { if (!await app.Act(null, a => a.Call("PUT", "/api/shelves/order", Wire.Body(("ids", next.Select(s => s.Id).ToArray()))))) app.Shelves.List = was; });
    }

    /// <summary>Что можно сделать со своей полкой. `here` — уже на странице этой полки или в списке всех; `more` — пункты места, где она стоит</summary>
    public static Press More(Func<OwnShelf> shelf, bool here = false, Func<IEnumerable<Item?>>? more = null, Action? removed = null) {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        Press p = null!;
        return p = SignButton(Ic.more, L("Действия с\u00A0полкой «%@»", Quiet(shelf).Title), () => {
            var s = shelf();
            Item?[] all = [
                here ? null : new(L("Изменить отбор"), () => stack.Open(new Route.Own(s)), Ic.sliders), .. more?.Invoke() ?? [],
                new(L("Переименовать"), () => Form(s, null), Ic.pencil),
                new(s.Home ? L("Убрать с\u00A0главной") : L("Показать на\u00A0главной"), () => app.Go(() => Edit(s, s.Home ? L("Полки «%@» на\u00A0главной больше нет", s.Title) : L("Полка «%@» теперь и\u00A0на\u00A0главной", s.Title), ("home", !s.Home))), Ic.home),
                here ? null : new(L("Все мои полки"), () => stack.Open(new Route.Shelves()), Ic.list),
                Item.Line,
                new(L("Удалить полку"), () => Ask(L("Удалить полку «%@»?", s.Title), L("Сами фильмы и\u00A0сериалы останутся на\u00A0месте."), new Item(L("Удалить"), () => app.Go(async () => { if (await app.Act(null, a => a.Call("DELETE", $"/api/shelves/{s.Id}"))) removed?.Invoke(); })) { Danger = true }), Ic.trash) { Danger = true },
            ];
            Menu(p, [.. all.OfType<Item>()], end: true);
        }, 20, 40, Ink.Text2);
    }

    /// <summary>Название полки: новой — из отбора, своей — другое</summary>
    private static void Form(OwnShelf? shelf, (Scope scope, CatalogFilter filter, string name)? draft, Action<OwnShelf>? saved = null) {
        var app = App.Now.Model;
        var title = new State<string>(shelf?.Title ?? (draft is { } x ? x.name.Length > 60 ? x.name[..60] : x.name : ""));
        var (home, busy) = (new State<bool>(shelf?.Home == true), new State<bool>());
        // Сохранённое перестраивает строку, с которой окно открыли
        new Owner().Do(() => { Panel(shelf == null ? L("Своя полка") : L("Переименовать"), s => {
            void Save() {
                if (string.IsNullOrWhiteSpace(title.Value) || busy.Value || app.Api is not { } api) return;
                busy.Value = true;
                app.Go(async () => {
                    try {
                        var body = Wire.Body(("title", title.Value.Trim()), ("home", home.Value));
                        if (draft is { } d) foreach (var (k, v) in Wire.Body(("section", d.scope), ("source", d.filter.Source), ("query", d.filter.Text))) body[k] = v?.DeepClone();
                        var got = await (shelf != null ? api.Send<OwnShelf>("PATCH", $"/api/shelves/{shelf.Id}", body) : api.Send<OwnShelf>("POST", "/api/shelves", body));
                        s.Close();
                        await app.Shelves.Refresh(app);
                        app.Say(L("Полка «%@» сохранена", got.Title));
                        app.Touch();
                        saved?.Invoke(got);
                    } catch (ApiError e) { app.Handle(e); } finally { busy.Value = false; }
                });
            }
            return Column(8, Field(title, L("Название полки"), limit: 60, done: Save, focus: true), Toggle(L("Показывать и\u00A0на\u00A0главной"), () => home.Value, v => home.Value = v),
                PlayButton(L("Сохранить"), Save).Wide().Wait(() => busy.Value).When(() => !string.IsNullOrWhiteSpace(title.Value)).Margin(top: 8));
        }, 440); });
    }

    /// <summary>Отбор на экране можно оставить полкой, а у открытой своей полки — поправить</summary>
    public static UIElement Save(Catalog c) {
        var app = App.Now.Model;
        var opened = new State<string?>(c.Shelf?.Id);
        return Live(() => {
            if (c.Section is not { } scope || app.Shelves.List is not { } all || c.Filter is var f && f.IsEmpty) return null;
            var shelf = all.FirstOrDefault(s => s.Id == opened.Value);
            void New() => Form(null, (scope, Quiet(() => c.Filter), Quiet(() => c.Filter.Title(c.Known))), s => opened.Value = s.Id);
            if (shelf == null) return TextButton(L("Полка"), New, Ic.bookmark).Tip(L("Сохранить как полку"));
            if (shelf.Filter().Equals(f)) return null;
            Press p = null!;
            return p = TextButton(L("Сохранить"), () => Menu(p, [
                new(L("Изменить полку «%@»", shelf.Title), () => app.Go(() => Edit(shelf, L("Полка «%@» изменена", shelf.Title), ("query", f.Text))), Ic.check), new(L("Новая полка"), New, Ic.bookmark),
            ], end: true), Ic.bookmark);
        });
    }
}
