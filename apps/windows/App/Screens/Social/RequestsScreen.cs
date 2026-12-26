using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Все заявки: свои — у зрителя, чужие и ждущие решения — у того, кто их решает</summary>
static class RequestsScreen {
    private static AppModel app => App.Now.Model;

    public static UIElement Make() {
        var (stack, home) = (Here<Stack>(), Owner.Now!);
        var all = Loader.Of(async (api, ct) => (List<TitleRequest>)[.. await api.Get<Lossy<TitleRequest>>("/api/requests", ct: ct).OrOld()], () => app.Revision);
        bool Decides() => app.Me?.CanApprove == true;
        // Число в меню меняется сразу, а не через минуту
        Effect(() => Decides() ? all.Value?.Count(r => r.State == RequestState.Pending) : null, n => { if (n is { } x) app.Inbox.Pending = x; });

        FrameworkElement Group(string title, bool waits) => Live(Decides, decides => People.Group(() => all.Value!.Where(r => r.State == RequestState.Pending == waits), r => r.Id, r => Line(r, decides, stack, () => home.Do(() => { Refuse(r); })), title));
        return Screen(L("Заявки"), () => People.Ready(all, all.Again, () => Column(32,
            Live(() => all.Value!.Count > 0 ? null : MessageView(Ic.hand, L("Заявок нет"), Decides() ? L("Здесь появится то, что попросят добавить зрители") : L("Найдите фильм или сериал и\u00A0нажмите «Попросить»"))),
            Group(L("Ждут ответа"), true).ShowIf(() => all.Value!.Any(r => r.State == RequestState.Pending)), Group(L("Разобранные"), false).ShowIf(() => all.Value!.Any(r => r.State != RequestState.Pending)))), column: 820);
    }

    /// <summary>Отказ с причиной: её увидит тот, кто просил</summary>
    private static Sheet Refuse(TitleRequest r) => Panel(L("Отклонить"), s => {
        var why = new State<string>("");
        void Go() { s.Close(); app.Go(() => app.Decline(r, why.Value.Trim())); }
        return Column(14, Txt(r.Title.Title, 19, Weight.Semi), Field(why, L("Причина, её увидит автор заявки"), limit: 300, done: Go, focus: true), GhostButton(L("Отклонить"), Go, danger: true));
    }, 460);

    private static UIElement Line(TitleRequest r, bool decides, Stack stack, Action refuse) {
        var turn = new Turn();
        var what = r.Title.Kind == Kind.Movie ? Format.Kind(Kind.Movie, r.Title.Anime) : Format.Seasons(r.Seasons) ?? L("Все сезоны");
        var facts = Format.Join(" · ", what, decides ? r.User.Name : null, Format.Ago(r.CreatedAt));
        var state = r.State switch { RequestState.Approved => L("Одобрена, ищем"), RequestState.Declined => L("Отклонена"), RequestState.Available => L("Уже на\u00A0сервере"), _ => null };
        var note = string.IsNullOrEmpty(r.Note) ? null : L("«%@»", r.Note);
        var said = state == null ? null : Format.Join(" · ", state, r.Reason);
        var about = new Press(() => stack.Open(new Route.Title(r.Title.Id, r.Title)), Row(14, Picture(r.Title.Poster ?? r.Title.Backdrop, 48, radius: 4).Size(48, 72).Top(),
            Column(3, Txt(r.Title.Title, 16, Weight.Semi, lines: 2), Txt(facts!, 13, color: Ink.Text3), note == null ? null : Txt(note, 13, color: Ink.Text2), said == null ? null : Txt(said, 13, color: Ink.Text2)).Top().Grow())) {
            Label = Format.Join(", ", r.Title.Title, facts, note, said), Padding = Pads(People.Out, 12), Margin = new(-People.Out, 0, -People.Out, 0),
        };
        if (r.State != RequestState.Pending) return about;
        if (!decides) return Side(TextButton(L("Отменить заявку"), () => turn.Go(() => app.Cancel(r)), quiet: true).Wait(() => turn.Busy));
        Press more = null!;
        more = SignButton(Ic.more, L("Ещё: %@", r.Title.Title), () => Menu(more, [new Item(L("Одобрить без скачивания"), () => turn.Go(() => app.Approve(r, FollowAction.Watch)), Ic.playLine), new Item(L("Отклонить с\u00A0причиной…"), refuse, Ic.chatText)], end: true));
        return Side(GhostButton(L("Одобрить"), () => turn.Go(() => app.Approve(r)), compact: true).Wait(() => turn.Busy), TextButton(L("Отклонить"), () => turn.Go(() => app.Decline(r)), quiet: true), more);

        UIElement Side(params UIElement[] actions) => new Beside(about, Row(14, actions)) { Gap = 20, Inset = 62, Under = 10, Least = 300 };
    }
}
