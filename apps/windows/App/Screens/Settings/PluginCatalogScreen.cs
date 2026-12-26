using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Плагины, которые человек может поставить себе. Список ведёт сервер: файлов и адресов здесь не бывает</summary>
static class PluginCatalogScreen {
    public static UIElement Make() {
        var (app, stack, owner, visits) = (App.Now.Model, Here<Stack>(), Owner.Now!, Rows.Visits());
        var list = Loader.Of((api, ct) => api.Get<MyCatalog>("/api/me/plugins/catalog", timeout: Api.Patient, ct: ct), () => visits.Value);
        // Какой сейчас готовим или ставим: крутится его строка
        var busy = new State<string?>();
        void Run(string key, Func<Api, Task> work) {
            if (busy.Value != null || app.Api is not { } api) return;
            busy.Value = key;
            app.Go(async () => { try { await work(api); } finally { busy.Value = null; } });
        }
        void Open(MyPlugin p) { if (!owner.Gone) stack.Open(new Route.Account(p.Id, p.Name)); }
        void Tap(MyCatalog.Item p) => Run(p.Key, async api => {
            // Уже стоит — открываем его страницу
            if (p.Installed != null && !p.Newer) { if ((await api.Get<Lossy<MyPlugin>>("/api/me/plugins")).FirstOrDefault(x => x.Key == p.Key && x.Own == true) is { } mine) Open(mine); return; }
            var o = await api.Send<PluginOffer>("POST", "/api/me/plugins/inspect", Wire.Body(("key", p.Key)), Api.Patient);
            owner.Do(() => { PluginOffers.Ask(o, () => Run(p.Key, async a => Open(await a.Send<MyPlugin>("POST", "/api/me/plugins", Wire.Body(("token", o.Token)), Api.Patient)))); });
        });
        UIElement Line(MyCatalog.Item p) {
            var word = p.Newer ? L("Обновить") : p.Installed != null ? L("Стоит") : p.Common == true ? L("Стоит для\u00A0всех") : L("Поставить");
            var fresh = p.Newer || p.Installed == null && p.Common != true;
            var state = Txt(word, 14, Weight.Medium, fresh ? Ink.Text1 : Ink.Text3, 1);
            var ring = Spin(18).Right();
            return Column(0, new Press(() => Tap(p), Row(14, PluginParts.Icon(p.Icon, 44).Also(i => ((FrameworkElement)i).Top()), Column(3, Txt(p.Name, 15, Weight.Medium), Txt(p.Description, 13, color: Ink.Text2, lines: 3), p.Can.Length == 0 ? null : Txt(p.Can, 13, color: Ink.Text3)).Grow(),
                Box(state, ring).Top().Bind(_ => { var on = busy.Value == p.Key; state.Opacity = on ? 0 : 1; ring.IsActive = on; ring.Visibility = on ? Visibility.Visible : Visibility.Collapsed; }))) { Padding = Pads(12, 14), Margin = new(-12, 0, -12, 0), Label = $"{p.Name}, {word}" }, Hair(58));
        }
        return Screen(L("Каталог"), () => Live(() => list.Value is { } c ? (c.Plugins.Count > 0 ? 3 : c.Allowed ? 2 : 1, "") : (0, list.Error ?? ""), k => k switch {
            (3, _) => Each(() => list.Value!.Plugins, p => p.Key, Line),
            (2, _) => MessageView(Ic.plugin, L("В\u00A0каталоге пока пусто")),
            (1, _) => MessageView(Ic.plugin, L("Каталог закрыт"), L("Свои плагины разрешает администратор.")),
            (_, "") => LoadingView(),
            _ => FailView(k.Item2, list.Again),
        }), column: Metrics.Column);
    }
}
