using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

/// <summary>
/// Настройки: короткий список разделов, внутри раздела — только его строки. В широком окне раздел открыт рядом со списком,
/// в узком — поверх него, своим экраном
/// </summary>
static class SettingsScreen {
    private const double Aside = 280, Between = 48;
    /// <summary>Какой раздел был открыт рядом: смена языка строит всё заново, а человек остаётся там же</summary>
    private static SettingsPart last = SettingsPart.Watching;
    private static AppModel app => App.Now.Model;

    private static (string word, string icon) Look(SettingsPart p) => p switch {
        SettingsPart.Watching => (L("Просмотр"), Ic.playCircle), SettingsPart.Sound => (L("Озвучка и\u00A0субтитры"), Ic.captions), SettingsPart.Devices => (L("Устройства"), Ic.devices), _ => (L("Аккаунт"), Ic.person),
    };

    public static UIElement Make() {
        var space = Here<Space>();
        var plugins = Loader.Of(MyPlugins.Load, () => app.Revision);
        Launch(() => app.Revision, async (_, _) => await app.Shelves.Refresh(app));
        var wide = Memo(() => space.Width >= Aside + Between + 560 + 80);
        var part = new State<SettingsPart>(last);
        return Screen(L("Настройки"), () => Live(() => wide.Value, two => two ? Column(0, UpdateRow.Make(Aside), Two(part, plugins)) : new Amid { Most = Metrics.Column, Children = { Column(0, UpdateRow.Make(), Menu(null, plugins)) } }), column: double.PositiveInfinity);
    }
    public static UIElement Part(SettingsPart part) => Screen(Look(part).word, () => Body(part), column: Metrics.Column);

    /// <summary>Список держится левого края, строки раздела — посередине оставшегося места</summary>
    private static Grid Two(State<SettingsPart> part, Loader<MyPlugins> plugins) {
        var g = new Grid { ColumnDefinitions = { new() { Width = new(Aside) }, new() { Width = new(Between) }, new() { Width = new(1, GridUnitType.Star) } } };
        var body = Live(() => part.Value, p => new Amid { Most = Metrics.Column, Children = { Column(0, Head(Look(p).word, 22).Margin(top: 8, bottom: 14), Body(p)) } });
        Grid.SetColumn(body, 2);
        g.Children.Add(Menu(part, plugins).Top()); g.Children.Add(body);
        return g;
    }

    /// <summary>Список разделов. `part` — раздел открыт рядом: его строка подсвечена, а не ведёт дальше</summary>
    private static Flex Menu(State<SettingsPart>? part, Loader<MyPlugins> plugins) {
        var stack = Here<Stack>();
        void Choose(SettingsPart p) { if (part == null) stack.Open(new Route.Part(p)); else part.Value = last = p; }
        // Рядом с содержимым черты между строками спорили бы с ним: там хватает подсветки
        UIElement Way(string name, string icon, Action run, Func<string?>? note = null, SettingsPart? own = null) {
            if (part == null) return Live(() => note?.Invoke(), n => FormRow(name, run, icon, n));
            var sign = Sign(icon, 20, Ink.Text2);
            var count = Txt("", 14, color: Ink.Text3, lines: 1, digits: true);
            return new Press(run, Row(14, sign, Txt(name, 15, lines: 1).Grow(), count, own == null ? Sign(Ic.right, 12, Ink.Text4) : null).Mid()) { MinHeight = 44, Padding = Pads(12, 0), Margin = new(-12, 0, 0, 0) }.Bind(p => {
                var (now, n) = (own != null && part.Value == own, note?.Invoke());
                p.Fill = now ? Ink.Fill2 : null; sign.Color = now ? Ink.Text1 : Ink.Text2;
                count.Text = n ?? ""; count.Visibility = n == null ? Visibility.Collapsed : Visibility.Visible;
                p.Label = n == null ? name : $"{name}, {n}";
                AutomationProperties.SetItemStatus(p, now ? L("Выбрано") : "");
            });
        }
        UIElement Own(SettingsPart p) => Way(Look(p).word, Look(p).icon, () => Choose(p), own: p);
        static string? Some(int n) => n > 0 ? $"{n}" : null;
        var gap = part == null ? 0 : 2;
        return Column(0,
            Live(() => (app.Me?.Name, app.Me?.AvatarUrl, app.ServerHost), ((string? name, string? face, string host) k) => k.name == null ? null
                : new Press(() => Choose(SettingsPart.Account), Row(14, Avatar(k.name, k.face, 48), Column(2, Txt(k.name, 17, Weight.Semi, lines: 2), Txt(k.host, 13, color: Ink.Text3, lines: 1)).Grow(), part == null ? Sign(Ic.right, 13, Ink.Text4) : null).Mid()) { MinHeight = 72, Padding = Pads(12, 8), Margin = new(-12, 0, part == null ? -12 : 0, 0), Label = L("Аккаунт: %@", k.name) }
                    .Bind(p => { var now = part?.Value == SettingsPart.Account; p.Fill = now ? Ink.Fill2 : null; AutomationProperties.SetItemStatus(p, now ? L("Выбрано") : ""); })),
            Column(gap, Own(SettingsPart.Watching), Own(SettingsPart.Sound),
                Way(L("Уведомления"), Ic.bell, () => stack.Open(new Route.Push())),
                Way(L("Загрузки"), Ic.download, () => stack.Open(new Route.Downloads())).ShowIf(() => app.Me?.Offline == true || app.Downloads.Any),
                Own(SettingsPart.Devices)).Margin(top: 18),
            Column(gap, Way(L("Друзья"), Ic.people, () => stack.Open(new Route.Friends())),
                Way(L("Заявки"), Ic.hand, () => stack.Open(new Route.Requests()), () => Some(app.Inbox.Pending)).ShowIf(() => app.Me?.UsesRequests == true),
                Way(L("Мои полки"), Ic.bookmark, () => stack.Open(new Route.Shelves()), () => Some(app.Shelves.List?.Count ?? 0)).ShowIf(() => app.Shelves.List != null),
                Way(L("Плагины"), Ic.plugin, () => stack.Open(new Route.Plugins())).ShowIf(() => plugins.Value?.Empty == false || app.Me?.OwnPlugins == true)).Margin(top: 26));
    }

    // Разделы

    private static Flex Body(SettingsPart p) => p switch { SettingsPart.Watching => Watching(), SettingsPart.Sound => Sound(), SettingsPart.Devices => Machines(), _ => Account() };
    private static void Change(string key, object? value) => app.Go(() => app.UpdateSettings(Wire.Body((key, value))));
    // Из аккаунта уже вышли, а экран ещё не разобрали: читаем пустые настройки, а не падаем
    private static readonly UserSettings none = new();
    private static UserSettings Now => app.Me?.Settings ?? none;

    private static Flex Watching() {
        UIElement Skip(string name, string key, Func<SkipSettings, SkipMode> now) => Pick(name, () => now(Now.Skip ?? new()), [(SkipMode.Ask, L("Спрашивать")), (SkipMode.Auto, L("Пропускать")), (SkipMode.Never, L("Не предлагать"))], v => Change("skip", Wire.Body((key, v))));
        return Column(0,
            Toggle(L("Следующая серия сама"), () => Now.AutoplayNext, on => Change("autoplayNext", on)),
            Toggle(L("Без спойлеров"), () => Now.NoSpoilers == true, on => Change("noSpoilers", on), L("Прячем кадр и\u00A0описание серий, до которых вы ещё не дошли")),
            Pick(L("Качество"), () => Now.Quality, [.. Enum.GetValues<Quality>().Select(q => (q, Format.Quality(q)))], q => Change("quality", q)),
            FormHead(L("Пропуск")),
            Skip(L("Пересказ"), "recap", s => s.Recap), Skip(L("Опенинг"), "opening", s => s.Opening), Skip(L("Эндинг"), "ending", s => s.Ending), Skip(L("Титры фильма"), "credits", s => s.Credits));
    }

    private static Flex Sound() {
        var stack = Here<Stack>();
        (string, string)[] langs = [("orig", L("Язык оригинала")), ("ru", L("Русский")), ("uk", L("Украинский")), ("en", L("Английский")), ("de", L("Немецкий")), ("ja", L("Японский"))];
        return Column(0,
            Pick(L("Язык озвучки"), () => Now.AudioLangs.FirstOrDefault() ?? "ru", langs, v => Change("audioLangs", Now.AudioLangs.Where(x => x != v).Prepend(v).ToLossy())),
            Live(() => Now.AudioStudios.Count, n => FormRow(L("Любимая озвучка"), () => stack.Open(new Route.Studios()), note: n > 0 ? $"{n}" : null)),
            Pick(L("Субтитры"), () => Now.SubtitleMode, [(SubtitleMode.Off, L("Выключены")), (SubtitleMode.Forced, L("Только надписи и\u00A0песни")), (SubtitleMode.Auto, L("Когда нет нужной озвучки")), (SubtitleMode.Always, L("Всегда"))], v => Change("subtitleMode", v)),
            Pick(L("Язык субтитров"), () => Now.SubtitleLang ?? "ru", langs[1..], v => Change("subtitleLang", v)));
    }

    private static Flex Machines() {
        var stack = Here<Stack>();
        var list = Loader.Of(async (api, ct) => (await api.Get<Lossy<Device>>("/api/me/devices", ct: ct)).ToList(), () => app.Revision);
        void Drop(Device d) => app.Go(async () => { if (app.Api is not { } api) return; await api.Call("DELETE", $"/api/me/devices/{d.Id}"); list.Value = list.Value?.Where(x => x.Id != d.Id).ToList(); });
        return Column(0,
            Live(() => app.Me?.CanOwnAgent == true || app.Agents.Home.Rules, on => on ? FormRow(L("Мои компьютеры"), () => stack.Open(new Route.Computers())) : null),
            Live(() => app.Me?.CanShareAgent == true && !app.Agents.Home.Rules, on => on ? FormRow(AgentText.Title(AgentKind.Shared), () => stack.Open(new Route.Agent(true))) : null),
            FormHead(L("Где вы вошли")),
            Live(() => list.Value != null ? null : list.Error ?? "", k => k switch {
                null => Each(() => list.Value ?? [], d => d.Id, d => Rows.Fact(d.Name, d.Current ? L("Это устройство") : L("Было на связи %@", Format.Ago(d.LastSeenAt)), d.Current ? null : TextButton(L("Отключить"), () => Drop(d), quiet: true).Also(b => { b.Margin = new(0, 0, -10, 0); b.Label = $"{L("Отключить")}: {d.Name}"; }))),
                "" => LoadingView(160), _ => FailView(k, list.Again),
            }));
    }

    private static Flex Account() {
        var (stack, years, lists) = (Here<Stack>(), new State<Lossy<int>>(), new State<bool>());
        // Прежний сервер ни «Итогов года», ни переноса списков не знает — строк просто нет
        Launch(async ct => {
            if (app.Api is not { } api) return;
            try { years.Value = await api.Get<Lossy<int>>("/api/recap/years", ct: ct); } catch (ApiError) { }
            try { lists.Value = await api.Find<ListExport>("/api/lists/export", ct: ct) != null; } catch (ApiError) { }
        });
        var host = app.ServerHost;
        return Column(0,
            FormFact(L("Имя"), () => app.Me?.Name ?? ""),
            Live(() => app.Me?.Email, mail => mail == null ? null : FormFact(L("Почта"), mail)),
            FormFact(L("Сервер"), host),
            Pick(L("Язык приложения"), () => app.ChosenLanguage ?? "", [("", L("Автоматически")), .. Lang.All.Select(l => (l, Lang.Name(l)))], v => app.Speak(v.Length == 0 ? null : v)),
            Column(0,
                Live(() => years.Value, all => {
                    if (all.Count == 0) return null;
                    Flex row = null!;
                    return row = FormRow(L("Итоги года"), () => { if (all.Count == 1) RecapScreen.Open(new RecapAsk(all[0])); else Kit.Menu(row, [.. all.OrderDescending().Select(y => new Item($"{y}", () => RecapScreen.Open(new RecapAsk(y))))], end: true); }, note: all.Count == 1 ? $"{all[0]}" : null);
                }),
                Live(() => lists.Value, on => on ? FormRow(L("Импорт и\u00A0экспорт"), () => stack.Open(new Route.Lists())) : null),
                Live(() => app.Me?.Safety == true, on => on ? FormRow(L("Заблокированные"), () => stack.Open(new Route.Blocked())) : null),
                Live(() => app.Me?.Problems != null, on => on ? FormRow(L("Сообщить о\u00A0проблеме"), () => stack.Open(new Route.Problem())) : null),
                Live(() => (app.Me?.Problems == "developers", app.Me?.Errors == true), k => k.Item1 ? Toggle(L("Отправлять сообщения разработчикам"), () => Now.ShareProblems ?? true, v => Change("shareProblems", v), k.Item2 ? L("Без имён, адресов и\u00A0названий. Сюда входят и\u00A0ошибки приложения. Выключите, и\u00A0разработчики ничего не\u00A0получат.") : L("Выключите, и\u00A0сообщения о\u00A0проблемах увидит только администратор сервера.")) : null),
                // Прежний сервер своей страницы не имеет
                FormRow(L("Политика конфиденциальности"), () => OpenPage(app.Me?.CanDelete == null ? ProjectPolicy : app.Api?.Resolve("/privacy")?.AbsoluteUri ?? ProjectPolicy), arrow: false, trailing: Sign(Ic.external, 15, Ink.Text4)),
                FormFact(L("Версия"), Built.Version)).Margin(top: 28),
            Leaving(host));
    }
    private static Flex Leaving(string host) {
        var deleting = new State<bool>();
        bool Kept() => app.Downloads.Any;
        return Column(0,
            Rows.Deed(L("Выйти"), () => Ask(L("Выйти на этом устройстве?"), Kept() ? L("Скачанное на\u00A0это устройство удалится.") : null,
                new Item(L("Выйти"), () => app.Go(app.SignOut)) { Danger = true }, new Item(L("Сменить сервер"), () => app.Go(app.ChangeServer))), danger: true),
            Live(() => app.Me?.CanDelete == true, on => !on ? null : Rows.Deed(L("Удалить аккаунт"), () => Ask(L("Удалить аккаунт?"),
                L("Сотрутся просмотры, списки, оценки, друзья и\u00A0сообщения на\u00A0«%@»%@. Вернуть их нельзя.", host, Kept() ? L(", а\u00A0с\u00A0этого устройства\u00A0— скачанное") : ""),
                new Item(L("Удалить"), () => { deleting.Value = true; app.Go(async () => { try { await app.DeleteAccount(); } finally { deleting.Value = false; } }); }) { Danger = true }), () => deleting.Value, danger: true))).Margin(top: 28);
    }
}
