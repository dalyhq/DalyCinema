using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;

namespace DalyCinema.Ui;

static class CollectSheet {
    /// <summary>«В подборку…»: свои и общие подборки, новая — тут же. Окно само по себе: карточка, с которой его открыли, от этой же отметки может уйти с экрана</summary>
    public static void Open(TitleCard card) => new Owner().Do(() => { Panel(L("В\u00A0подборку"), _ => {
        var app = App.Now.Model;
        var all = Loader.Of(async (a, ct) => (IReadOnlyList<CollectionCard>)[.. await a.Get<Lossy<CollectionCard>>("/api/collections", [("title", card.Id)], ct: ct)]);
        var (name, busy) = (new State<string>(""), new State<bool>());
        void Mark(string id, bool on) => all.Value = all.Value?.Select(c => c.Id == id ? c with { Has = on, Count = c.Count + (on ? 1 : -1) } : c).ToList();
        Task<bool> Put(string id, bool on) => app.Act(null, a => a.Call(on ? "PUT" : "DELETE", $"/api/collections/{id}/titles/{card.Id}"));
        void Create() {
            var clean = name.Value.Trim();
            if (clean.Length == 0 || busy.Value || app.Api is not { } api) return;
            busy.Value = true;
            app.Go(async () => {
                try {
                    var c = await api.Send<CollectionCard>("POST", "/api/collections", Wire.Body(("title", clean)));
                    name.Value = "";
                    if (await Put(c.Id, true)) app.Say(L("«%@» в\u00A0подборке «%@»", card.Title, c.Title));
                } catch (ApiError e) { app.Handle(e); }
                all.Again();
                busy.Value = false;
            });
        }
        UIElement Line(CollectionCard first) {
            // Строка остаётся той же: иначе нажатая потеряла бы фокус
            CollectionCard Now() => all.Value?.FirstOrDefault(c => c.Id == first.Id) ?? first;
            var (check, sub) = (Sign(Ic.circle, 22), Txt(() => CollectionParts.Meta(Now()), 13, color: Ink.Text3, lines: 1));
            return Column(0, new Press(() => {
                // Отметка видна сразу, при сбое возвращается
                var on = Now().Has == true;
                Mark(first.Id, !on);
                app.Go(async () => { if (!await Put(first.Id, !on)) Mark(first.Id, on); });
            }, Row(12, Column(1, Txt(first.Title, 15, lines: 1), sub).Grow(), check).Mid()) { MinHeight = 56, Padding = Pads(12, 7), Margin = new(-12, 0, -12, 0), Label = first.Title }.Bind(p => {
                var on = Now().Has == true;
                (check.Icon, check.Color) = on ? (Ic.checkCircleFill, Ink.Amber) : (Ic.circle, Ink.Text4);
                AutomationProperties.SetItemStatus(p, on ? L("Выбрано") : "");
            }), Hair());
        }
        return Column(0, Txt(card.Title, 15, Weight.Medium, Ink.Text2).Margin(bottom: 8),
            Live(() => (all.Value != null, all.Error), k => k.Item1 ? null : k.Error is { } e ? Column(6, Txt(e, 14, color: Ink.Text2), TextButton(L("Повторить"), all.Again)) : Box(Spin(24).Center().Mid()).Least(height: 64)),
            Each(() => (all.Value ?? []).Where(CollectionParts.Edits).DistinctBy(c => c.Id).Select(c => c with { Has = null, Count = 0, Posters = default }), c => c.Id, Line),
            Row(10, Field(name, L("Новая подборка"), done: Create).Grow(), GhostButton(L("Создать"), Create).Wait(() => busy.Value).When(() => !string.IsNullOrWhiteSpace(name.Value))).Margin(top: 18));
    }, 460); });
}
