using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

/// <summary>Плагины человека и страницы, открытые всем</summary>
sealed record MyPlugins(Lossy<MyPlugin> Mine, Lossy<PluginDoor> Doors) {
    public bool Empty => Mine.Count == 0 && Doors.Count == 0;
    /// <summary>Сервер старше приложения отвечает 404: плагинов для людей на нём нет</summary>
    public static async Task<MyPlugins> Load(Api api, CancellationToken ct) {
        async Task<Lossy<T>> Old<T>(string path) { try { return await api.Get<Lossy<T>>(path, ct: ct); } catch (ApiError e) when (e.IsNotFound) { return default; } }
        return new(await Old<MyPlugin>("/api/me/plugins"), (await Old<PluginDoor>("/api/plugins/pages")).Where(d => d.Audience == "everyone").ToLossy());
    }
}
static class PluginMoods {
    public static string Words(this PluginMood m) => m switch {
        PluginMood.Connected => L("Подключён"), PluginMood.Login => L("Нужно войти заново"), PluginMood.Soon => L("Вход скоро закончится"),
        PluginMood.Shared => L("Работает общий аккаунт"), PluginMood.Free => L("Работает"), PluginMood.Off => L("Выключен"), _ => L("Не\u00A0подключён"),
    };
}

/// <summary>Плагины глазами человека: свои аккаунты на их сайтах и что им можно рассказать</summary>
static class MyPluginsScreen {
    private sealed record Face(string Id, string Name, string? Icon, PluginMood Mood);
    private sealed record Ear(string Id, string Name, string? Site);

    public static UIElement Make() {
        var (app, stack, visits) = (App.Now.Model, Here<Stack>(), Rows.Visits());
        // Вернулись со страницы аккаунта: состояние там могло смениться
        var all = Loader.Of(MyPlugins.Load, () => (app.Revision, visits.Value));
        bool May() => app.Me?.OwnPlugins == true;
        void Tell(string id, bool on) => app.Go(async () => {
            if (app.Api is not { } api) return;
            var next = await api.Send<MyPlugin>("PATCH", $"/api/me/plugins/{id}", Wire.Body(("watching", on)));
            if (all.Value is { } v) all.Value = v with { Mine = v.Mine.Select(p => p.Id == next.Id ? next : p).ToLossy() };
        });
        UIElement Part(Func<MyPlugins, IEnumerable<MyPlugin>> which, string head, UIElement? end = null, Func<bool>? always = null) => Column(0, FormHead(head),
            Each(() => which(all.Value!).Select(p => new Face(p.Id, p.Name, p.Icon, p.Mood())), p => p.Id, p => Rows.Faced(PluginParts.Icon(p.Icon, 36), p.Name, p.Mood.Words(), () => stack.Open(new Route.Account(p.Id, p.Name)), p.Mood == PluginMood.Login ? Sign(Ic.alert, 20, Ink.Danger) : null)), end)
            .ShowIf(() => always?.Invoke() == true || which(all.Value!).Any());

        UIElement Body() => Column(0,
            Part(a => a.Mine.Where(p => p.Own == true), L("Мои"), FormRow(L("Добавить из\u00A0каталога"), () => stack.Open(new Route.PluginCatalog()), Ic.plus).ShowIf(May), May),
            Part(a => a.Mine.Where(p => p.Own != true && p.Asks), L("Плагины сервера")),
            Live(() => all.Value!.Mine.Any(Listens), any => !any ? null : Column(0, FormHead(L("Рассказывать о\u00A0просмотре")),
                Each(() => all.Value!.Mine.Where(Listens).Select(p => new Ear(p.Id, p.Name, p.Site)), p => p.Id, p => Toggle(p.Name, () => all.Value?.Mine.FirstOrDefault(x => x.Id == p.Id)?.Watching == true, on => {
                    if (!on) { Tell(p.Id, false); return; }
                    Ask(L("Рассказывать «%@»?", p.Name), L("Он узнает, что вы начали, досмотрели, оценили или добавили в\u00A0список. Имени, почты и\u00A0прежней истории не\u00A0получит."), new Item(L("Разрешить"), () => Tell(p.Id, true)));
                }, p.Site is { } site ? L("Отправляет на\u00A0%@", site.Replace("*.", "")) : L("В\u00A0интернет не\u00A0ходит"))))),
            Live(() => all.Value!.Doors.Count > 0, any => !any ? null : Column(0, FormHead(L("Страницы")),
                Each(() => all.Value!.Doors, d => d.Id, d => Rows.Faced(PluginParts.Icon(d.Icon, 36), d.Title, null, () => stack.Open(new Route.Plugin(d.PluginId, d.Title, "")))))));

        // Строится заново, только когда сменилось само состояние: иначе каждый выключатель собирал бы экран с нуля
        return Screen(L("Плагины"), () => Live(() => all.Value is { } v ? (v.Empty ? 1 : 2, "") : (0, all.Error ?? ""), k => k switch {
            (2, _) => Body(),
            (1, _) => May() ? MessageView(Ic.plugin, L("Плагинов пока нет"), L("Поставьте из\u00A0каталога: работать они будут только у\u00A0вас."), L("Открыть каталог"), () => stack.Open(new Route.PluginCatalog())) : MessageView(Ic.plugin, L("Плагинов пока нет"), L("Их ставит администратор.")),
            (_, "") => LoadingView(),
            _ => FailView(k.Item2, all.Again),
        }), column: Metrics.Column);
    }
    private static bool Listens(MyPlugin p) => p.Watching != null && p.Enabled != false;

    /// <summary>Один плагин: вход на его сайт, личные поля, проверка и «Отключить»</summary>
    public static UIElement One(string id, string name) => new Account(id, name).View();

    private sealed class Account(string id, string name) {
        private readonly AppModel app = App.Now.Model;
        private readonly Stack stack = Here<Stack>(); private readonly Place place = Here<Place>(); private readonly Owner owner = Owner.Now!;
        private readonly string path = $"/api/me/plugins/{id}";
        private Loader<MyPlugin> loader = null!;
        /// <summary>Какое дело идёт: крутится только его строка, а остальные ждут</summary>
        private readonly State<string?> doing = new();
        private readonly State<bool> changing = new();
        /// <summary>Чем кончилась проверка, если плохо, и почему не сохранилось</summary>
        private readonly State<string?> wrong = new(), unsaved = new();
        private readonly State<PluginForm> form = new(new([]));
        private MyPlugin P => loader.Value!;
        private IReadOnlyList<PluginLogin> Ways => P.SignIn?.Shown ?? [];
        private bool Signing => Ways.Count > 0 && (P.Account.State != "connected" || changing.Value);

        public UIElement View() {
            loader = Loader.Of(async (api, ct) => (await api.Get<Lossy<MyPlugin>>("/api/me/plugins", ct: ct)).FirstOrDefault(p => p.Id == id) ?? throw new ApiError.Server(404, "not_found", L("Этот плагин администратор убрал")), () => app.Revision);
            Effect(() => loader.Value, _ => Refill(false));
            return Screen(() => loader.Value?.Name ?? name, () => Live(() => loader.Value != null ? (true, "") : (false, loader.Error ?? ""), k => k switch { (true, _) => Body(), (_, "") => LoadingView(), _ => FailView(k.Item2, loader.Again) }), column: Metrics.Column);
        }
        /// <summary>Введённое, но не сохранённое переключатель или проверка не стирают</summary>
        private void Refill(bool over) { if (loader.Value is { } p && (over || form.Value.Changes.Count == 0)) form.Value = new([.. p.Settings], p.Values); }
        private void Put(MyPlugin p, bool over = false) { loader.Value = p; Refill(over); }

        private void Act(string what, Func<Api, Task> work) {
            if (doing.Value != null || app.Api is not { } api) return;
            doing.Value = what;
            app.Go(async () => { try { await work(api); } finally { doing.Value = null; } });
        }
        private Func<bool> Is(string what) => () => doing.Value == what;
        private void Patch(string key, bool on) => Act(key, async api => Put(await api.Send<MyPlugin>("PATCH", path, Wire.Body((key, on)))));
        private void Check() => Act("check", async api => {
            var r = await api.Send<PluginTested>("POST", $"{path}/test", timeout: Api.Patient);
            wrong.Value = r.Ok ? null : r.Error ?? L("Не\u00A0получилось");
            if (r.Ok) app.Say(P.Mood() == PluginMood.Free ? L("Работает") : L("Сайт пускает, всё работает"));
            loader.Again();
        });
        /// <summary>Сервер сразу пробует войти с новыми данными: отказ сайта остаётся рядом с полями</summary>
        private void Save() {
            unsaved.Value = null;
            Act("save", async api => {
                try { Put(await api.Send<MyPlugin>("PATCH", path, Wire.Body(("values", form.Value.Changes)), Api.Patient), true); app.Say(L("Сохранено")); } catch (ApiError e) when (e is not ApiError.Unauthorized) { unsaved.Value = e.Message; }
            });
        }
        private void Update() => Act("update", async api => {
            var o = await api.Send<PluginOffer>("POST", "/api/me/plugins/inspect", Wire.Body(("key", P.Key)), Api.Patient);
            async Task Take(Api a) { Put(await a.Send<MyPlugin>("POST", "/api/me/plugins", Wire.Body(("token", o.Token)), Api.Patient)); app.Say(L("Обновлён")); }
            if (o.Asks) owner.Do(() => { PluginOffers.Ask(o, () => Act("update", Take)); }); else await Take(api);
        });
        private void Leave() => Ask(L("Отключить «%@»?", P.Name), L("Вход и\u00A0настройки плагина сотрутся. На\u00A0самом сайте аккаунт останется."), new Item(L("Отключить"), () => Act("leave", async api => {
            Put(await api.Send<MyPlugin>("DELETE", $"{path}/account"), true);
            changing.Value = false; wrong.Value = null;
        })) { Danger = true });
        private void Remove() => Ask(L("Удалить «%@»?", P.Name), L("Вместе с\u00A0ним сотрётся всё, что вы в\u00A0него ввели."), new Item(L("Удалить"), () => Act("remove", async api => {
            await api.Call("DELETE", path);
            if (place.Shown) stack.Back();
        })) { Danger = true });

        private Flex Body() {
            // Свой плагин, которому ничего от человека не нужно: рассказывать не о чем
            bool Asks() => P.Enabled != false && P.Asks;
            var own = P.Own == true;
            return Column(0,
                own ? Toggle(L("Включён"), () => P.Enabled != false, on => Patch("enabled", on)) : null,
                own ? Live(() => P.Update, next => next == null ? null : Rows.Deed(() => doing.Value == "update" ? L("Обновляем…") : L("Обновить до\u00A0%@", next), Update, Is("update"))) : null,
                Live(Asks, on => on ? State().Margin(top: own ? 20 : 0) : null),
                Live(() => Asks() && P.Account.State != "none", on => on ? Column(0,
                    Rows.Deed(L("Сменить"), () => changing.Value = true).ShowIf(() => P.Account.State == "connected" && !changing.Value && Ways.Count > 0),
                    Rows.Deed(L("Отключить"), Leave, Is("leave"), danger: true)) : null),
                Live(() => Signing && P.Enabled != false, on => !on ? null : PluginSignInForm.Make(P, Ways, next => { changing.Value = false; Put(next); app.Say(L("«%@»: аккаунт подключён", next.Name)); }).Margin(top: 24)),
                Live(() => P.Enabled != false && form.Value.Shown.Count > 0, on => on ? Fields().Margin(top: 28) : null),
                Column(0,
                    Toggle(L("Через компьютер сервера"), () => P.ViaAgent == true, on => Patch("viaAgent", on), L("Если сайт не\u00A0пускает сам сервер")).ShowIf(() => own && (P.CommonAgent == true || P.ViaAgent == true)),
                    Toggle(L("Через мой компьютер"), () => P.OwnAgent, on => Patch("ownAgent", on), L("Сайт увидит ваш домашний адрес")).ShowIf(() => P.HasAgent || P.OwnAgent)).Margin(top: 28).ShowIf(() => own && (P.CommonAgent == true || P.ViaAgent == true) || P.HasAgent || P.OwnAgent),
                own ? Rows.Deed(L("Удалить плагин"), Remove, Is("remove"), danger: true).Margin(top: 28) : null);
        }
        /// <summary>Кто вошёл и что с этим входом сейчас</summary>
        private Flex State() {
            string? More() => P.Account.Error ?? (P.Account.EndsAt is { } end ? L("Действует до\u00A0%@", Format.Day(DateOnly.FromDateTime(end.LocalDateTime), false)) : P.Mood() switch {
                var m when P.Account.Login != null => m.Words(), PluginMood.None => L("Без вашего аккаунта плагин у\u00A0вас не\u00A0работает"), PluginMood.Shared => L("Можно подключить свой"), _ => null,
            });
            return Column(0,
                Row(14, Live(() => P.Icon, i => PluginParts.Icon(i, 44)), Column(3, Txt(() => P.Account.Login ?? P.Mood().Words(), 17, Weight.Semi),
                    Txt("", 14).Bind(t => { t.Text = More() ?? ""; t.Visibility = t.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed; t.Foreground = P.Account.State == "login" ? Ink.Danger : Ink.Text3; })).Grow()).Margin(0, 8, 0, 14),
                Live(() => P.Mood() != PluginMood.None, on => on ? Column(0, Rows.Deed(() => doing.Value == "check" ? L("Проверяем…") : L("Проверить"), Check, Is("check")), Live(() => wrong.Value is { } w ? Problem(w) : null)) : null));
        }
        private Flex Fields() {
            // Без входа на сайт свой аккаунт и есть эти поля: что с ними делать, видно сразу
            bool First() => P.SignIn == null && P.Account.State == "none" && P.Mood() != PluginMood.Free;
            bool Changed() => form.Value.Changes.Count > 0;
            return Column(18, PluginBlocks.Fields(form, () => P.HasSecrets),
                Live(() => First() || Changed() ? First() ? 1 : Signing ? 2 : 3 : 0, k => k == 0 ? null
                    // Янтарная на экране одна: пока открыт вход, она там
                    : (k == 2 ? GhostButton(L("Сохранить"), Save) : PlayButton(k == 1 ? L("Подключить") : L("Сохранить"), Save)).Wait(Is("save")).When(() => doing.Value == "save" || Changed() && form.Value.Shown.All(f => form.Value.Issue(f, P.HasSecrets) == null))),
                Live(() => unsaved.Value is { } w ? Problem(w) : null));
        }
    }
}

/// <summary>Короткий вопрос перед установкой: куда плагин ходит и что видит</summary>
static class PluginOffers {
    public static void Ask(PluginOffer o, Action take) {
        if (o.Replaces == null) Kit.Ask(L("Поставить «%@»?", o.Name), o.Rights, new Item(L("Поставить"), take));
        else Kit.Ask(L("Обновить «%@»?", o.Name), o.Rights, new Item(L("Обновить"), take));
    }
}
