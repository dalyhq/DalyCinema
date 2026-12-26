using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;

namespace DalyCinema.Ui;

enum StatusPlace { Top, Episodes }

/// <summary>Слежение загрузчика, чужая заявка или своя — на странице тайтла</summary>
static class TitleStatus {
    private static AppModel app => App.Now.Model;

    /// <summary>Заявка и слежение на странице тайтла: под кнопками (Top) — то, что ждёт решения, над сериями (Episodes) — слежение за сериалом</summary>
    public static UIElement Make(TitleModel model, StatusPlace place = StatusPlace.Top) {
        var (turn, search) = (new Turn(), new Turn());
        return Live(() => {
            if (model.Value is not { } d) return null;
            var top = place == StatusPlace.Top;
            var follow = top != (d.Card.Kind == Kind.Series && d.Rest.Seasons.Count > 0) ? d.Follow : null;
            var request = top && d.Request is { State: not RequestState.Available } r && !(d.Card.Kind == Kind.Movie && d.Available) ? r : null;
            var lines = new[] {
                follow == null ? null : Line(Ic.binoculars, Format.Follow(follow, d.Card.Kind),
                    follow.Missing > 0 ? TextButton(L("Искать сейчас"), () => search.Go(() => app.SearchNow(d.Id))).Wait(() => search.Busy) : null,
                    TextButton(L("Изменить"), () => model.WantsFollow = true, quiet: true).Also(p => p.Label = L("Изменить слежение"))),
                request == null ? null : request.State == RequestState.Pending && app.Me?.CanApprove == true
                    ? Line(Ic.hand, Format.Join(" · ", L("%@ просит", request.User.Name), Format.Seasons(request.Seasons), string.IsNullOrEmpty(request.Note) ? null : L("«%@»", request.Note))!,
                        TextButton(L("Одобрить"), () => turn.Go(() => app.Approve(request))).Wait(() => turn.Busy), TextButton(L("Отклонить"), () => turn.Go(() => app.Decline(request)), quiet: true))
                    : d.Follow == null ? Mine(model, request, turn) : null,
                top && d.Premiere is { } p ? Line(Ic.film, p.Line(), d.Request?.State == RequestState.Approved ? null : Wait(d.Id, p, turn)) : null,
            };
            return lines.All(l => l == null) ? null : Column(2, lines);
        });
    }
    private static UIElement Mine(TitleModel model, TitleRequest r, Turn turn) {
        var (icon, said) = r.State switch { RequestState.Approved => (Ic.checkCircle, L("Заявку одобрили, ищем раздачу")), RequestState.Declined => (Ic.block, L("Заявку отклонили")), _ => (Ic.hourglass, L("Вы попросили, ждём ответа")) };
        return Line(icon, Format.Join(" · ", said, Format.Seasons(r.Seasons), r.State == RequestState.Declined ? r.Reason : null)!, r.State switch {
            RequestState.Pending => TextButton(L("Отменить заявку"), () => turn.Go(() => app.Cancel(r)), quiet: true).Wait(() => turn.Busy),
            RequestState.Declined => TextButton(L("Попросить ещё раз"), model.Ask).Wait(() => model.Asking),
            _ => null,
        });
    }
    /// <summary>Одобренная заявка и так сообщит, когда фильм появится, — тогда кнопки нет. Меняется на месте: фокус остаётся на ней</summary>
    private static Press Wait(string id, Premiere p, Turn turn) {
        bool On() => app.Waiting(id, p);
        string Words() => On() ? L("Сообщим, когда выйдет") : L("Сообщить, когда выйдет");
        var sign = Sign(Ic.bell, 17).Bind(s => s.Icon = On() ? Ic.bellFill : Ic.bell);
        return new Press(() => turn.Go(() => app.ToggleWait(id, p)), Row(8, sign, Txt(Words, 14, Weight.Semi, lines: 1)).Mid()) { Radius = 8, MinHeight = 34, Padding = Pads(10, 4), Margin = new(-10, 0, -10, 0), VerticalAlignment = VerticalAlignment.Center }
            .Bind(b => { b.Label = Words(); AutomationProperties.SetItemStatus(b, On() ? L("Выбрано") : ""); });
    }
    private static UIElement Line(string icon, string text, params UIElement?[] buttons) => new Beside(Row(10, Sign(icon, 18, Ink.Text3).Top().Margin(top: 1), Txt(text, 14, color: Ink.Text2).Grow()).Margin(top: 4, bottom: 4), Row(18, buttons)) { Gap = 18, Inset = 28 };

    /// <summary>Открывает окна заявки и слежения, когда о них просят (`WantsAsk`, `WantsFollow`). Зовут при постройке страницы тайтла</summary>
    public static void Watch(TitleModel model) {
        Effect(() => model.WantsAsk && model.Value != null, on => { if (on) AskSheet(model).Closed += () => model.WantsAsk = false; });
        Effect(() => model.WantsFollow && model.Value != null, on => { if (on) FollowSheet(model).Closed += () => model.WantsFollow = false; });
    }

    /// <summary>Какие сезоны добавить</summary>
    private static Sheet AskSheet(TitleModel model) => Panel(L("Попросить"), s => {
        var seasons = model.Value?.Rest.Seasons ?? [];
        // Спецвыпуски просят только нарочно
        int[] all = [.. seasons.Select(x => x.Number).Where(n => n > 0)];
        var picked = new LiveList<int>(); var note = new State<string>(""); var turn = new Turn();
        picked.Set(model.Season is { } now && model.Value?.Available == true ? [now] : all);
        bool Whole() => all.All(n => picked.Contains(n));
        void Go() => turn.Go(async () => { if (await app.Ask(model.Id, Whole() ? [] : [.. picked.Order()], note.Value.Trim())) s.Close(); });
        return Column(22,
            seasons.Count < 2 ? null : Column(10, FieldLabel(L("Какие сезоны")), Wrapped(8, 8, [
                Chip(() => L("Все сезоны"), () => picked.Set(Whole() ? [] : all), Whole),
                .. seasons.Select(x => Chip(() => Format.Season(x), () => { if (!picked.Remove(x.Number)) picked.Add(x.Number); }, () => picked.Contains(x.Number)))])),
            Column(8, FieldLabel(L("Пожелание")), Field(note, L("Пожелание"), L("Например, какая нужна озвучка"), 300)),
            PlayButton(L("Попросить"), Go).Wide().Wait(() => turn.Busy).When(() => picked.Count > 0 || all.Length == 0));
    }, 480);

    /// <summary>За чем следить и что делать с найденным. Профиль качества выбирают на сайте</summary>
    private static Sheet FollowSheet(TitleModel model) => Panel(L("Следить"), s => {
        var (follow, seasons, series) = (model.Value?.Follow, model.Value?.Rest.Seasons ?? [], model.Value?.Card.Kind == Kind.Series);
        var mode = new State<FollowMode>(follow?.Mode ?? FollowMode.All); var action = new State<FollowAction>(follow?.Action ?? FollowAction.Download);
        var season = new State<int?>(follow?.Season ?? model.Season ?? seasons.LastOrDefault()?.Number); var turn = new Turn();
        void Go(Func<Task<bool>> work) => turn.Go(async () => { if (await work()) s.Close(); });
        UIElement Mode(FollowMode m, string name, string sub) => Choice(name, sub, () => mode.Value == m, () => mode.Value = m);
        UIElement Does(FollowAction a, string name, string sub) => Choice(name, sub, () => action.Value == a, () => action.Value = a);
        return Column(24,
            !series ? null : Column(0, FieldLabel(L("Что искать")).Margin(bottom: 4),
                Mode(FollowMode.All, L("Всё"), L("Вышедшее сейчас и\u00A0новые серии, как только появятся")), Mode(FollowMode.Future, L("Только новое"), L("То, что выйдет с\u00A0этого дня")),
                Mode(FollowMode.Missing, L("Только недостающее"), L("Заполним пропуски и\u00A0остановимся")), seasons.Count == 0 ? null : Mode(FollowMode.Season, L("Один сезон"), L("Остальные сезоны не\u00A0трогаем")),
                Live(() => mode.Value == FollowMode.Season, on => !on ? null : Column(0, Pick(L("Сезон"), () => season.Value, [.. seasons.Select(x => ((int?)x.Number, Format.Season(x)))], n => season.Value = n),
                    Live(() => follow?.Seasons.Where(n => n != season.Value).ToList() is { Count: > 0 } more ? FormNote(L("Сейчас ищем ещё сезоны из\u00A0заявок: %@. Останется только выбранный.", Format.Ranges(more))) : null)))),
            Column(0, FieldLabel(L("Что делать с\u00A0найденным")).Margin(bottom: 4), Does(FollowAction.Download, L("Скачивать"), L("Останется в\u00A0медиатеке")), Does(FollowAction.Watch, L("Только смотреть"), L("Место займёт только просмотренное"))),
            Wrapped(24, 8, PlayButton(follow == null ? L("Следить") : L("Сохранить"), () => Go(() => app.Follow(model.Id, series ? mode.Value : FollowMode.All, season.Value, action.Value, follow?.ProfileId))).Wait(() => turn.Busy),
                follow == null ? null : TextButton(L("Больше не\u00A0следить"), () => Go(() => app.Unfollow(model.Id)), quiet: true)));
    }, 520);

    /// <summary>Один из нескольких с пояснением: выбранный отмечен галочкой</summary>
    private static UIElement Choice(string name, string sub, Func<bool> on, Action pick) => Column(0, new Press(pick, Row(16, Column(2, Txt(name, 15), Txt(sub, 13, color: Ink.Text3)).Grow(), Sign(Ic.check, 18, Ink.Amber).ShowIf(on)).Mid()) {
        Label = $"{name}. {sub}", MinHeight = 54, Padding = Pads(People.Out, 8), Margin = new(-People.Out, 0, -People.Out, 0),
    }.Bind(p => AutomationProperties.SetItemStatus(p, on() ? L("Выбрано") : "")), Hair());
}
