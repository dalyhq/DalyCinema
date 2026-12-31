using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Компьютеры, через которые плагины ходят от имени человека. Включается агент на самом компьютере, здесь — что с ними</summary>
static class ComputersScreen {
    private sealed record All(OwnAgents? Own, MyHub? Hub);
    public static UIElement Make() {
        var (app, stack, place, visits) = (App.Now.Model, Here<Stack>(), Here<Place>(), Rows.Visits());
        // Компьютеры человека и сервера ведёт DalyHub: здесь видно, на связи ли они, остальное — у него. Сервер постарше о Хабе не знает
        static async Task<All> Ask(Api api, CancellationToken ct) => await api.Find<MyHub>("/api/me/hub", ct: ct) is { Rules: true } hub ? new(null, hub) : new(await api.Get<OwnAgents>("/api/me/agents", ct: ct), null);
        var state = Loader.Of(Ask, () => (app.Revision, visits.Value));
        // Компьютер выходит на связь сам: смотрим, пока экран перед человеком. Один неудачный вопрос — не повод для слов
        Launch(() => place.Shown && App.Now.Window.Front, async (on, ct) => {
            while (on) { await Task.Delay(10_000, ct); try { if (state.Value != null && app.Api is { } api) state.Value = await Ask(api, ct); } catch (ApiError e) when (e is not ApiError.Unauthorized) { } }
        });

        static string Said(OwnAgents.Computer c) => c.Online ? L("На\u00A0связи") : c.LastSeenAt is { } at ? L("Был на\u00A0связи %@", Format.Ago(at)) : L("Ещё не\u00A0подключался");
        static UIElement Line(string name, string note, bool online) => Rows.Fact(name, note, start: Sign(Ic.computer, 21, online ? Ink.Text1 : Ink.Text4));
        static string Lower(string s) => s.Length == 0 ? s : char.ToLower(s[0], Lang.Culture) + s[1..];
        bool Only() => app.Me?.Settings.OnlyOwnAgent == true;

        OwnAgents Own() => state.Value?.Own ?? new(0);
        MyHub.Ready Ready() => state.Value?.Hub?.Agent ?? new();
        UIElement Mine(Func<bool> any) => Toggle(L("Только через мой компьютер"), Only, on => app.Go(() => app.UpdateSettings(Wire.Body(("onlyOwnAgent", on)))), L("Не на\u00A0связи — плагины подождут")).ShowIf(() => any() || Only());
        UIElement Common(Func<bool?> online) => Live(online, on => on is not { } now ? null : Line(L("Общий компьютер сервера"), now ? L("На\u00A0связи. Работает за\u00A0тех, у\u00A0кого нет своего") : L("Не на\u00A0связи"), now));

        UIElement Hub() => Column(0,
            FormRow(L("Этот компьютер"), () => stack.Open(new Route.Agent(false)), Ic.computer),
            FormHead(L("Мой компьютер")),
            Live(() => Ready().Own, c => c == null ? Rows.Fact(L("Пока ни одного"), null) : Line(c.Name, c.Online ? L("На\u00A0связи") : L("Не на\u00A0связи"), c.Online)),
            Live(() => state.Value?.Hub, hub => hub?.Url is not { } url ? null : FormRow(L("Все компьютеры\u00A0— в\u00A0DalyHub"), () => OpenPage(url.TrimEnd('/') + "/apps"))),
            Column(0, Mine(() => Ready().Own != null), Common(() => Ready().Shared?.Online)).Margin(top: 28));
        UIElement Body() => Column(0,
            FormRow(L("Этот компьютер"), () => stack.Open(new Route.Agent(false)), Ic.computer),
            Live(() => Own().Computers.Count > 0, any => Column(0, FormHead(L("Мои компьютеры")), any
                ? Each(() => Own().Computers.Select(c => (c.Id, c.Name, Note: c.Main && Own().Computers.Count > 1 ? L("Основной, %@", Lower(Said(c))) : Said(c), c.Online)), c => c.Id, c => Line(c.Name, c.Note, c.Online))
                : Rows.Fact(L("Пока ни одного"), null))),
            FormNote(L("Другие компьютеры подключают на\u00A0сайте")),
            Column(0,
                Mine(() => Own().Computers.Count > 0),
                Common(() => Own().Shared?.Online)).Margin(top: 28));

        return Screen(L("Мои компьютеры"), () => Live(() => state.Value is { } v ? v.Hub != null ? "hub" : null : state.Error ?? "", k => k switch { null => Body(), "hub" => Hub(), "" => LoadingView(), _ => FailView(k, state.Again) }), column: Metrics.Column);
    }
}
