using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Настройки → Аккаунт → «Заблокированные»</summary>
static class BlockedScreen {
    public static UIElement Make() {
        var app = App.Now.Model;
        var turn = new Turn();
        var list = Loader.Of(async (api, ct) => (List<Blocked>)[.. await api.Get<Lossy<Blocked>>("/api/blocks", ct: ct).OrOld()], () => app.Revision);
        void Restore(Blocked p) => turn.Go(async () => { if (app.Api is not { } api) return; await api.Call("DELETE", $"/api/blocks/{p.Id}"); list.Value = list.Value?.Where(x => x.Id != p.Id).ToList(); });
        return Screen(L("Заблокированные"), () => People.Ready(list, list.Again, () => Column(0,
            Live(() => list.Value is { Count: 0 } ? MessageView(Ic.block, L("Вы\u00A0никого не\u00A0заблокировали")) : null),
            People.Group(() => list.Value!, p => p.Id, p => People.Line(p.Name, p.AvatarUrl, actions: TextButton(L("Вернуть"), () => Restore(p), quiet: true).Also(b => b.Label = L("Вернуть: %@", p.Name)))))), column: Metrics.Column);
    }
}
