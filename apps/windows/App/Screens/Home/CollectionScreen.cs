using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Одна подборка: порядок и правка — у хозяина, общие правит и администратор</summary>
static class CollectionScreen {
    public static UIElement Make(string id, string name) {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        var all = Loader.Of((a, ct) => a.Get<CollectionDetail>($"/api/collections/{id}", ct: ct), () => app.Revision);
        bool Editable() => all.Value is { } c && CollectionParts.Edits(c.Card);
        void Set(IEnumerable<TitleCard> items) { if (all.Value is { } c) all.Value = c with { Items = items.ToLossy() }; }
        void Remove(TitleCard t) {
            Set(all.Value!.Items.Where(x => x.Id != t.Id));
            app.Go(async () => { if (!await app.Act(null, a => a.Call("DELETE", $"/api/collections/{id}/titles/{t.Id}"))) all.Again(); });
        }
        Press more = null!;
        void Actions() {
            if (all.Value is not { } c) return;
            Menu(more, [
                new(L("Порядок"), () => CollectionParts.Order(c, Set), Ic.sort) { Enabled = c.Items.Count > 1 }, new(L("Изменить"), () => CollectionParts.Form(c.Card), Ic.pencil), Item.Line,
                new(L("Удалить подборку"), () => Ask(L("Удалить подборку «%@»?", c.Card.Title), L("Фильмы и\u00A0сериалы останутся в\u00A0каталоге."),
                    new Item(L("Удалить"), () => app.Go(async () => { if (await app.Act(L("Подборка удалена"), a => a.Call("DELETE", $"/api/collections/{id}"))) stack.Back(); })) { Danger = true }), Ic.trash) { Danger = true },
            ], end: true);
        }
        return Screen(() => all.Value?.Card.Title ?? name, () => Live(() => all.Value != null, ready => !ready ? Live(() => all.Error is { } e ? FailView(e, all.Again) : LoadingView())
            : Column(0, Txt(() => all.Value is { } c ? $"{Format.Titles(c.Items.Count)} · {(c.Card.Shared ? L("видна всем") : L("видна только вам"))}" : "", 14, color: Ink.Text3).Side(0, 16),
                Live(() => (all.Value!.Items.Count == 0, Editable()), k => !k.Item1 ? null : MessageView(Ic.stack, L("Здесь пока пусто"), k.Item2 ? L("Откройте «…» у\u00A0фильма или сериала и\u00A0выберите «В\u00A0подборку».") : null)),
                Posters(() => all.Value!.Items, t => t.Id, t => PosterCard(t, null, remove: Editable() ? () => Remove(t) : null)).Side())),
            () => more = SignButton(Ic.more, L("Действия с\u00A0подборкой"), Actions).ShowIf(Editable));
    }
}
