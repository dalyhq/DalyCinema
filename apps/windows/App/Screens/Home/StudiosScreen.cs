using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;

namespace DalyCinema.Ui;

/// <summary>Любимые студии по порядку: первая есть — её и включит плеер</summary>
static class StudiosScreen {
    public static UIElement Make() {
        var app = App.Now.Model;
        var all = Loader.Of(async (a, ct) => (IReadOnlyList<Studio>)await a.Get<Lossy<Studio>>("/api/studios", ct: ct));
        // Отмеченное, пока сервер не ответил
        var picked = new State<string[]?>(null);
        string[] Mine() => picked.Value ?? [.. app.Settings?.AudioStudios ?? []];
        void Toggle(string id) {
            var now = Mine();
            string[] next = now.Contains(id) ? [.. now.Where(x => x != id)] : [.. now, id];
            picked.Value = next;
            app.Go(async () => {
                await app.UpdateSettings(Wire.Body(("audioStudios", next)));
                // Пока сохраняли, могли отметить ещё
                if (picked.Value == next) picked.Value = null;
            });
        }
        UIElement Line(Studio s) {
            var number = Txt("", 14, color: Ink.Text3, lines: 1, digits: true);
            var check = Sign(Ic.check, 18, Ink.Amber);
            return Column(0, new Press(() => Toggle(s.Id), Row(12, Txt(s.Name, 15).Grow(), number, check).Mid()) { MinHeight = 50, Padding = Pads(12, 7), Margin = new(-12, 0, -12, 0), Label = s.Name }.Bind(p => {
                var (mine, at) = (Mine(), Array.IndexOf(Mine(), s.Id));
                number.Text = at >= 0 && mine.Length > 1 ? $"{at + 1}" : ""; check.Visibility = at >= 0 ? Visibility.Visible : Visibility.Collapsed;
                AutomationProperties.SetItemStatus(p, at < 0 ? "" : L("%@-я по порядку", at + 1));
            }), Hair());
        }
        return Screen(L("Любимая озвучка"), () => Loadable(all, list => list.Count == 0 ? MessageView(Ic.mic, L("Студий пока нет"), L("Они появятся, когда на\u00A0сервере найдутся озвучки"))
            : Column(8, Txt(L("Первую отмеченную плеер включит раньше остальных"), 13, color: Ink.Text3), Column(0, list.Select(Line)))), column: Metrics.Column);
    }
}
