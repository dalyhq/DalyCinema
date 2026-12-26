using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Компьютеры, через которые плагины ходят от имени человека. Включается агент на самом компьютере, здесь — что с ними</summary>
static class ComputersScreen {
    public static UIElement Make() {
        var (app, stack, place, visits) = (App.Now.Model, Here<Stack>(), Here<Place>(), Rows.Visits());
        var state = Loader.Of((api, ct) => api.Get<OwnAgents>("/api/me/agents", ct: ct), () => (app.Revision, visits.Value));
        // Компьютер выходит на связь сам: смотрим, пока экран перед человеком. Один неудачный вопрос — не повод для слов
        Launch(() => place.Shown && App.Now.Window.Front, async (on, ct) => {
            while (on) { await Task.Delay(10_000, ct); try { if (state.Value != null && app.Api is { } api) state.Value = await api.Get<OwnAgents>("/api/me/agents", ct: ct); } catch (ApiError e) when (e is not ApiError.Unauthorized) { } }
        });

        static string Said(OwnAgents.Computer c) => c.Online ? L("На\u00A0связи") : c.LastSeenAt is { } at ? L("Был на\u00A0связи %@", Format.Ago(at)) : L("Ещё не\u00A0подключался");
        static UIElement Line(string name, string note, bool online) => Rows.Fact(name, note, start: Sign(Ic.computer, 21, online ? Ink.Text1 : Ink.Text4));
        static string Lower(string s) => s.Length == 0 ? s : char.ToLower(s[0], Lang.Culture) + s[1..];
        bool Only() => app.Me?.Settings.OnlyOwnAgent == true;

        UIElement Body() => Column(0,
            FormRow(L("Этот компьютер"), () => stack.Open(new Route.Agent(false)), Ic.computer),
            Live(() => state.Value!.Computers.Count > 0, any => Column(0, FormHead(L("Мои компьютеры")), any
                ? Each(() => state.Value!.Computers.Select(c => (c.Id, c.Name, Note: c.Main && state.Value!.Computers.Count > 1 ? L("Основной, %@", Lower(Said(c))) : Said(c), c.Online)), c => c.Id, c => Line(c.Name, c.Note, c.Online))
                : Rows.Fact(L("Пока ни одного"), null))),
            FormNote(L("Другие компьютеры подключают на\u00A0сайте")),
            Column(0,
                Toggle(L("Только через мой компьютер"), Only, on => app.Go(() => app.UpdateSettings(Wire.Body(("onlyOwnAgent", on)))), L("Не на\u00A0связи — плагины подождут")).ShowIf(() => state.Value!.Computers.Count > 0 || Only()),
                Live(() => state.Value!.Shared is { } s ? Line(L("Общий компьютер сервера"), s.Online ? L("На\u00A0связи. Работает за\u00A0тех, у\u00A0кого нет своего") : L("Не на\u00A0связи"), s.Online) : null)).Margin(top: 28));

        return Screen(L("Мои компьютеры"), () => Live(() => state.Value != null ? null : state.Error ?? "", k => k switch { null => Body(), "" => LoadingView(), _ => FailView(k, state.Again) }), column: Metrics.Column);
    }
}
