using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;
using static DalyCinema.Ui.TitleParts;

namespace DalyCinema.Ui;

/// <summary>Раздачи тайтла: поиск по источникам, отбор, что внутри, открыть и смотреть или оставить на сервере</summary>
static class Releases {
    /// <summary>
    /// Видео на сервере нет: кто выбирает сам — тому поиск раздачи, остальным — просьба. О поданной заявке говорит строка ниже.
    /// </summary>
    public static UIElement Missing(TitleModel model, bool wide) {
        var app = App.Now.Model;
        Press Main(string text, Action run, string icon, Func<bool> busy) => (wide ? PlayButton(text, run, icon).Wide() : PlayButton(text, run, icon)).Wait(busy);
        return Live(() => model.Download != null ? 0 : app.Me?.CanFind == true ? 1 : model.CanAsk ? 2 : 3, state => state switch {
            0 => Row(12, Spin(20), Txt(L("Загрузка началась, скоро можно будет смотреть"), 15, Weight.Medium, Ink.Text2)).Least(height: 50),
            // Тайтл ещё заводится: раздачи откроются, когда он будет готов
            1 => Main(L("Найти раздачу"), () => model.OpenReleases(), Ic.search, () => model.WantsReleases && model.Value == null),
            2 => Main(L("Попросить"), model.Ask, Ic.hand, () => model.Asking || model.WantsAsk && model.Value == null),
            _ => Row(10, Sign(Ic.clock, 18, Ink.Text2), Txt(L("Видео пока нет на\u00A0сервере"), 15, Weight.Medium, Ink.Text2)).Least(height: 50),
        });
    }

    /// <summary>Открывает окно, когда о нём просят (`WantsReleases`), и ждёт начатую отсюда загрузку. Зовут при постройке страницы</summary>
    public static void Watch(TitleModel model) {
        var place = Here<Place>();
        Launch(() => model.Download, (_, ct) => model.FollowDownload(ct));
        // Пока тайтл заводился, со страницы могли уйти: поверх чужого экрана окно не нужно
        Effect(() => place.Shown && model.WantsReleases && model.Value != null, on => {
            if (!on) return;
            var s = Open(model);
            s.Closed += model.CloseReleases;
            OnGone(s.Close);
        });
    }

    private static Sheet Open(TitleModel model) {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        return Panel(L("Раздачи"), sheet => {
            var season = new State<int?>(Quiet(() => model.Season));
            // Выбранное качество и озвучка переживают смену серии: ищут обычно одно и то же
            var (quality, voice) = (new State<string?>(), new State<string?>());
            var round = new State<int>();
            var now = new State<Seek>();
            Effect(() => (season: season.Value, episode: model.WantsEpisode, round.Value), k => {
                var s = now.Value = new Seek(app, model, k.season, k.episode);
                Launch(s.Run);
                Launch(() => s.Start, async (c, ct) => {
                    if (c == null || !await s.Take(c, ct)) return;
                    // Сначала уходит окно: фокус оно возвращает странице, а не отнимает у плеера
                    sheet.Close();
                    if (c.Keep) app.Say(L("Скачивается на\u00A0сервер")); else model.PlaySought();
                });
            });
            // Перечитанная страница забывает серии других сезонов
            Launch(() => (season: season.Value, here: season.Value is { } n && model.Episodes[n] != null), (k, ct) => k.here ? Task.CompletedTask : model.LoadEpisodes(k.season, ct: ct));

            void Accounts() { sheet.Close(); stack.Open(new Route.Plugins()); }
            var opened = new State<bool>();
            return Column(4, Filters(model, now, season, quality, voice),
                Live(() => now.Value, s => Results(s, () => s.Rows.Where(r => Hunt.Fits(r, quality.Value, voice.Value)).ToLossy(), opened, () => (quality.Value, voice.Value) = (null, null), () => round.Value++, Accounts))).Least(height: 520);
        });
    }

    // Отбор

    private static UIElement Filters(TitleModel model, State<Seek> now, State<int?> season, State<string?> quality, State<string?> voice) {
        IReadOnlyList<Season> Seasons() => model.Value?.Rest.Seasons ?? [];
        List<Episode> Episodes() => [.. (season.Value is { } n ? model.Episodes[n] ?? [] : []).Where(e => e.Available || e.Aired())];
        Lossy<TitleRelease> All() => now.Value.Rows;
        bool Narrows() => All().Count > 3 || quality.Value != null || voice.Value != null;
        List<string> Sizes() => [.. Hunt.Qualities.Where(q => q == quality.Value || All().Any(r => Hunt.Fits(r, null, voice.Value) && Hunt.Quality(r) == q))];
        List<string> Voices() => [.. All().Where(r => Hunt.Fits(r, quality.Value, null)).SelectMany(Hunt.Voices).Concat(voice.Value is { } v ? [v] : []).Distinct().OrderBy(v => v.StartsWith("k:", StringComparison.Ordinal) ? 0 : v == Hunt.Original ? 1 : 2)];
        return Wrapped(8, 8,
            Drop(L("Сезон"), () => Seasons().FirstOrDefault(s => s.Number == season.Value) is { } s ? Format.Season(s) : L("Сезон"),
                () => [.. Seasons().Select(s => new Item(Format.Season(s), () => { if (s.Number == season.Value) return; model.OpenReleases(); season.Value = s.Number; }) { On = s.Number == season.Value })]).ShowIf(() => Seasons().Count > 1),
            Drop(L("Серия"), () => model.WantsEpisode is { } n ? L("Серия %@", n) : L("Весь сезон"),
                () => [new Item(L("Весь сезон"), () => model.OpenReleases()) { On = model.WantsEpisode == null }, .. Episodes().Select(e => new Item(Format.Heading(Spoilers.Safe(e)), () => model.OpenReleases(e.Number)) { On = e.Number == model.WantsEpisode })]).ShowIf(() => Episodes().Count > 1),
            Drop(L("Качество"), () => quality.Value is { } q ? Hunt.QualityName(q) : L("Качество"),
                () => [new Item(L("Любое качество"), () => quality.Value = null) { On = quality.Value == null }, .. Sizes().Select(q => new Item(Hunt.QualityName(q), () => quality.Value = q) { On = q == quality.Value })], () => quality.Value != null).ShowIf(() => Narrows() && (quality.Value != null || Sizes().Count > 1)),
            Drop(L("Озвучка"), () => voice.Value is { } v ? Hunt.VoiceName(v) : L("Озвучка"),
                () => [new Item(L("Любая озвучка"), () => voice.Value = null) { On = voice.Value == null }, .. Voices().Select(v => new Item(Hunt.VoiceName(v), () => voice.Value = v) { On = v == voice.Value })], () => voice.Value != null).ShowIf(() => Narrows() && (voice.Value != null || Voices().Count > 1)));
    }
    /// <summary>Выбор над списком: нажали — меню. `active` — отбор сужен</summary>
    private static Press Drop(string name, Func<string> text, Func<IReadOnlyList<Item>> items, Func<bool>? active = null) {
        Press p = null!;
        return p = Chip(text, () => Menu(p, items()), active, tail: Ic.down, label: () => text() == name ? name : $"{name}: {text()}");
    }

    // Список

    private enum Shows { Rows, Filtered, Waiting, Nothing, Nowhere }

    private static UIElement Results(Seek s, Func<Lossy<TitleRelease>> fits, State<bool> opened, Action reset, Action again, Action accounts) {
        var shown = Memo(fits);
        return Live(() => s.Nowhere ? Shows.Nowhere : shown.Value.Count > 0 ? Shows.Rows : s.Rows.Count > 0 ? Shows.Filtered : s.Busy ? Shows.Waiting : Shows.Nothing, what => what switch {
            Shows.Rows => Rows(s, shown, opened, accounts),
            Shows.Filtered => Column(4, Txt(L("Таких раздач нет"), 15, color: Ink.Text2), TextButton(L("Сбросить"), reset)).Margin(top: 16),
            Shows.Waiting => Column(14, Spin().Center(), Txt(L("Ищем раздачи…"), 16, Weight.Semi, middle: true), Txt(L("Источники отвечают не\u00A0сразу, иногда до\u00A040\u00A0секунд"), 14, color: Ink.Text3, middle: true)).Margin(top: 120),
            Shows.Nowhere => NoSources(),
            _ => Nothing(s, again, accounts),
        });
    }

    private static UIElement Rows(Seek s, State<Lossy<TitleRelease>> shown, State<bool> opened, Action accounts) {
        // Раздача уточняется на своём месте: в списке — номера, сами строки берут живое по номеру
        var known = new Dictionary<string, TitleRelease>();
        TitleRelease Find(string id) => shown.Value.FirstOrDefault(r => r.Id == id) is { } r ? known[id] = r : known[id];
        // Выбранную скрыл отбор — выбрана первая из видимых
        var at = Memo(() => s.Selected is not { } id ? null : shown.Value.Any(r => r.Id == id) ? id : shown.Value.FirstOrDefault()?.Id);
        var list = Lazy.Rows(() => { foreach (var r in shown.Value) known[r.Id] = r; return shown.Value.Select(r => r.Id); }, id => id, id => Column(0, Hair(), Line(s, Memo(() => Find(id)), () => at.Value == id),
            Live(() => at.Value == id, on => on ? Actions(s, () => Find(id), opened, accounts) : null)));
        // Взялись за список — порядок больше не меняем сами
        list.AddHandler(UIElement.PointerPressedEvent, new PointerEventHandler((_, _) => s.Touched = true), true);
        list.PointerWheelChanged += (_, _) => s.Touched = true;
        list.PreviewKeyDown += (_, e) => { if (e.Key != VirtualKey.Escape) s.Touched = true; };
        return Column(0,
            // Место под этой строкой занято всегда: список не прыгает под курсором
            Live(() => (s.Busy, s.Look, better: s.Better != null), k => k.Busy ? Status(L("Ищем раздачи…")) : k.Look is { } l ? Status(L("Заглядываем внутрь: %@ из\u00A0%@", l.Done, l.Total)) : k.better ? TextButton(L("Лучшие вперёд"), s.Rank, quiet: true) : new Grid()).Least(height: 38),
            list, Silent(s, accounts));
    }
    private static UIElement Status(string text) => Row(10, Spin(16), Txt(text, 13, color: Ink.Text3, lines: 1)).Mid();

    private static UIElement Line(Seek s, State<TitleRelease> release, Func<bool> on) {
        var p = new Press(() => { s.Touched = true; if (s.Selected != release.Value.Id) (s.Selected, s.Problem) = (release.Value.Id, null); }) { Padding = Pads(12, 12), Margin = new(-12, 0, -12, 0) };
        p.Content = Live(() => release.Value, r => {
            var (quality, about, meta, why) = (Format.ReleaseQuality(r), Format.Join(" · ", Format.ReleaseScope(r), Format.ReleaseVoices(r)), Format.Join(" · ", Format.ReleaseMeta(r), r.Inside?.State == "checked" ? L("Проверено").ToLower(Lang.Culture) : null), Why(r));
            if (quality.Length == 0) quality = L("Качество не\u00A0указано");
            p.Label = Format.Join(", ", quality, r.Recommended ? L("Лучшая") : null, about, meta, why);
            return Column(4, Row(10, Txt(quality, 16, Weight.Semi, lines: 1), r.Recommended ? Txt(L("Лучшая"), 13, color: Ink.Text3, lines: 1) : null),
                about == null ? null : Txt(about, 14, color: Ink.Text2), meta == null ? null : Txt(meta, 13, color: Ink.Text3), why == null ? null : Txt(why, 13, color: Ink.Text2));
        });
        // Пока раздача открывается, другую не взять, но и гаснуть списку незачем
        return p.Bind(x => { x.Busy = s.Start != null; AutomationProperties.SetItemStatus(x, on() ? L("Выбрано") : ""); });
    }
    private static string? Why(TitleRelease r) => (r.Rejected ?? (r.Inside?.State == "silent" ? L("Никто из\u00A0раздающих не\u00A0отвечает") : null))?.Sentence();

    /// <summary>Что сделать с выбранной: смотреть сразу или оставить на сервере</summary>
    private static UIElement Actions(Seek s, Func<TitleRelease> release, State<bool> opened, Action accounts) {
        var app = App.Now.Model;
        var begun = false;
        return Column(6,
            Live(() => s.Start, start => {
                var main = start != null ? GhostButton(L("Отмена"), () => s.Start = null, compact: true) : PlayButton(s.Episode is { } n ? L("Серия %@", n) : L("Смотреть"), () => s.Start = new(release(), false), Ic.play, compact: true);
                // Кнопка под фокусом сменилась другой: фокус остаётся на том же месте
                if (begun) main.Stand();
                begun = true;
                return start != null ? Row(12, Spin(20), Txt(start.Keep ? L("Добавляем…") : L("Открываем раздачу…"), 14, Weight.Medium, Ink.Text2, 1).Grow(), main)
                    : Wrapped(10, 8, main, app.Me?.CanDownload == true ? GhostButton(L("Скачать"), () => s.Start = new(release(), true), Ic.download, compact: true) : null);
            }),
            Live(() => s.Problem, why => why == null ? null : Txt(why, 14, color: Ink.Text2)),
            Live(() => s.Problem != null && s.NeedsAccount, yes => yes ? TextButton(L("Подключить"), accounts) : null),
            new Press(() => opened.Value = !opened.Value, Row(6, Txt(L("Что внутри"), 14, color: Ink.Text2, lines: 1), Sign(Ic.down, 12, Ink.Text3).Bind(x => x.Icon = opened.Value ? Ic.up : Ic.down)).Mid()) {
                Radius = 8, MinHeight = 36, Padding = Pads(10, 0), Margin = new(-10, 0, 0, 0), HorizontalAlignment = HorizontalAlignment.Left,
            },
            Live(() => opened.Value ? release() : null, r => r == null ? null : Contents(r))).Margin(bottom: 16);
    }

    /// <summary>Что внутри: файл, все его дорожки и имя раздачи</summary>
    private static UIElement Contents(TitleRelease r) {
        var i = r.Inside is { State: "checked" } x ? x : null;
        var file = i == null ? "" : Format.InsideFile(i);
        return Column(4, [file.Length > 0 ? Txt(file, 13, color: Ink.Text3) : null, .. (i?.Audio ?? []).Select(a => Txt(Format.InsideSound(a), 13, color: Ink.Text2)),
            i != null && Format.InsideSubs(i) is { } subs ? Txt(subs, 13, color: Ink.Text3) : null, Txt(r.Title, 13, color: Ink.Text3, lines: 3).Also(t => t.TextWrapping = TextWrapping.Wrap)]);
    }

    // Пусто

    /// <summary>Кто не ответил и кому нужен аккаунт самого человека</summary>
    private static UIElement Silent(Seek s, Action accounts) => Column(4,
        Live(() => s.Busy ? null : Hunt.Failures(s.Sources), t => t == null ? null : Txt(t, 13, color: Ink.Text3).Margin(top: 12)),
        Live(() => Hunt.Waiting(s.Sources), t => t == null ? null : Row(12, Txt(t, 13, color: Ink.Text3).Grow(), TextButton(L("Подключить"), accounts).Margin(right: 0)).Margin(top: 8)));

    private static UIElement Nothing(Seek s, Action again, Action accounts) => Live(() => (s.Error, waiting: Hunt.Waiting(s.Sources), silent: Hunt.Failures(s.Sources)), k =>
        k.Error != null ? MessageView(Ic.noConnection, L("Поиск не\u00A0ответил"), k.Error, L("Повторить"), again, 440)
        : k.waiting != null ? MessageView(Ic.personAsk, L("Раздач не\u00A0нашлось"), Format.Join("\n", k.waiting, k.silent), L("Подключить"), accounts, 440)
        : MessageView(Ic.search, L("Раздач не\u00A0нашлось"), k.silent ?? (s.Season == null ? L("Возможно, они появятся позже") : L("Попробуйте другой сезон или зайдите позже")), L("Повторить"), again, 440));

    private static UIElement NoSources() {
        var app = App.Now.Model;
        var admin = app.Me?.Roles.Contains(Role.Admin) == true;
        return MessageView(Ic.tray, L("Источники не\u00A0настроены"), admin ? L("Добавьте их в\u00A0админке на\u00A0сайте, в\u00A0разделе «Источники»") : L("Их включает администратор сервера"),
            admin ? L("Открыть источники") : null, () => OpenPage(app.Api?.Resolve("/admin/sources")?.AbsoluteUri), 440);
    }
}
