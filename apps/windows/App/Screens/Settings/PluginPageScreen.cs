using System.Text.Json.Nodes;
using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Страница плагина: открывается сразу прежней, если её уже видели, а свежая едет следом</summary>
static class PluginPageScreen {
    private sealed class PageModel(AppModel app, string id, string path) : Model {
        /// <summary>Страницы, которые уже открывали. До перезапуска; у каждого человека и языка свои</summary>
        private static readonly Dictionary<string, PluginPage> known = [];
        public PluginPlace At { get => Read(field); set => Write(ref field, value); } = new(path);
        public PluginPage? Page { get => Read(field); private set => Write(ref field, value); }
        public ApiError? Error { get => Read(field); private set => Write(ref field, value); }
        public bool Busy { get => Read(field); private set => Write(ref field, value); }
        public bool Waiting { get => Read(field); private set => Write(ref field, value); }
        private string Key => $"{app.Api?.Base}\n{app.Me?.Id}\n{Lang.Code}\n{id}\n{At}";

        /// <summary>`quiet` — обновляется сама: ни кружка, ни слов о сбое</summary>
        public async Task Load(CancellationToken ct, bool quiet = false) {
            if (app.Api is not { } api) return;
            var (key, at) = (Key, At);
            if (known.TryGetValue(key, out var was)) Page = was;
            // Повтор после ошибки: видно, что снова ждём
            if (Page == null) Error = null;
            Waiting = !quiet;
            try {
                var fresh = await api.Get<PluginPage>($"/api/plugins/{id}/page", [("path", at.Path), ("q", at.Q), ("page", at.Page)], Api.Patient, ct);
                if (ct.IsCancellationRequested) return;
                known[key] = fresh; Page = fresh; Error = null;
            } catch (ApiError.Unauthorized e) { app.Handle(e); } catch (ApiError e) {
                if (ct.IsCancellationRequested) return;
                // Прежнее на экране полезнее ошибки, если только она не просит войти
                if (e.IsPluginAccount) Page = null; else if (Page != null && !quiet) app.Say(e.Words());
                Error = e;
            } finally { if (!ct.IsCancellationRequested) Waiting = false; }
        }
        /// <summary>После отправки формы плагин отвечает уже новой страницей</summary>
        public void Send(string to, JsonObject form) {
            if (Busy || app.Api is not { } api) return;
            Busy = true;
            var (key, at) = (Key, At);
            app.Go(async () => {
                try {
                    var next = await api.Send<PluginPage>("POST", $"/api/plugins/{id}/page", Wire.Body(("path", to), ("form", form)), Api.Patient);
                    known.Remove(key);
                    // Пока отправляли, могли уйти на другую вкладку
                    if (at == At) Page = next;
                    if (next.Message != null) app.Say(next.Message);
                } finally { Busy = false; }
            });
        }
    }

    public static UIElement Make(string id, string name, string path) {
        var (app, space, place, stack) = (App.Now.Model, Here<Space>(), Here<Place>(), Here<Stack>());
        var m = new PageModel(app, id, path);
        var again = new State<int>();
        string Title() => m.Page?.Title is { Length: > 0 } t ? t : name;
        // Вернулись — перечитываем: за это время могли подключить аккаунт или нажать что-то на соседней странице
        Launch(() => (m.At, place.Shown, again.Value), async (k, ct) => { if (k.Shown) await m.Load(ct); });
        var host = new PluginHost { Go = to => stack.Open(new Route.Plugin(id, Title(), to)), Turn = to => m.At = to, Send = m.Send, Busy = () => m.Busy };
        // Обновляется сама, пока на неё смотрят и ничего в ней не пишут
        Launch(() => (m.At, place.Shown, m.Page?.RefreshMs), async (k, ct) => {
            while (k is { Shown: true, RefreshMs: { } every }) {
                await Task.Delay(Math.Max(5000, every), ct);
                if (App.Now.Window.Front && !m.Busy && !host.Typing) await m.Load(ct, quiet: true);
            }
        });
        // Карточкам и таблицам нужно место: столбец шире, чем у настроек. Поля ставят сами блоки: полка листается до края экрана
        double Side() => Math.Max(space.Pad, (space.Width - 1100) / 2);
        return Screen(Title, () => Live(() => m.Page != null ? (null, false) : (m.Error?.Message ?? "", m.Error?.IsPluginAccount == true), ((string? wrong, bool account) k) => k switch {
            (null, _) => PluginBlocks.Make(() => m.Page?.Blocks ?? default, Side, host),
            ("", _) => LoadingView(),
            (_, true) => MessageView(Ic.personAsk, L("Нужен ваш аккаунт"), k.wrong, L("Мои аккаунты"), () => stack.Open(new Route.Account(id, name))),
            _ => FailView(k.wrong, () => again.Value++),
        }), () => Live(() => m.Waiting && m.Page != null ? Spin(18) : null));
    }
}
