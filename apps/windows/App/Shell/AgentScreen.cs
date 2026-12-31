using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Домашний агент на этом компьютере. Общий — у администратора, свой — у любого, кому сервер разрешил</summary>
static class AgentScreen {
    private static AppModel app => App.Now.Model;

    public static UIElement Make(bool shared) => Live(() => app.Agents.Home.Rules, hub => hub ? Hub() : Own(shared));

    /// <summary>Сервер подключён к DalyHub: этим компьютером распоряжается Хаб</summary>
    private static UIElement Hub() {
        HomeAgent Agent() => app.Agents.Home;
        // Не имя дома: «Дом у озера не отвечает» — не о программе
        const string hub = "DalyHub";
        void Turn(bool on) => app.Go(async () => { if (!on) Agent().TurnOff(); else if (await Agent().TurnOn() is { } said) app.Say(said); });
        UIElement State() => Live(() => {
            var a = Agent();
            var s = a.Status;
            var act = s switch {
                AgentStatus.Refused { Reason: AgentReason.BadToken } => TextButton(AgentText.Connect, () => Turn(true)).When(() => !Agent().Busy),
                AgentStatus.Paused => TextButton(L("Продолжить"), () => Agent().Pause(false)),
                _ => null,
            };
            var note = HomeText.Why(s, a.Seen?.Primary, hub) ?? (s is AgentStatus.Online && a.Seen is { Here: false, HostApp: { Length: > 0 } other } ? HomeText.Through(other) : null);
            return Column(0, Row(12, Dot(s), Txt(AgentText.Status(s), 15).Grow(), act?.Margin(left: 0, right: -10)).Least(height: 50), note == null ? null : Txt(note, 13, color: Ink.Text3).Margin(left: 22, bottom: 10), Hair());
        });
        return Screen(HomeText.Title, () => Column(0,
            Toggle(AgentText.Use, () => Agent().Enabled, Turn, enabled: () => !Agent().Busy),
            Live(() => Agent().Status is not AgentStatus.Off, on => on ? State() : null),
            Live(() => FormNote(Agent().Foreign ? HomeText.Foreign : HomeText.About)),
            Live(() => Agent().Enabled, on => !on ? null : Column(0,
                FormHead(AgentText.Access), Toggle(AgentText.Home, () => Agent().HomeNetwork, Agent().AllowHomeNetwork), Toggle(AgentText.Computer, () => Agent().ThisComputer, Agent().AllowThisComputer), FormNote(AgentText.AccessNote),
                AtLogin()))), column: Metrics.Column);
    }

    private static UIElement AtLogin() {
        var place = Here<Place>();
        var (login, blocked) = (new State<bool>(Startup.On), new State<bool>(Startup.Blocked));
        void Look() => (login.Value, blocked.Value) = (Startup.On, Startup.Blocked);
        // Автозапуск меняют и в параметрах Windows
        Launch(() => place.Shown && App.Now.Window.Front, async (here, ct) => { while (here) { Look(); await Task.Delay(15_000, ct); } });
        return Column(0,
            Toggle(L("Запускать при входе в\u00A0систему"), () => login.Value && !blocked.Value, v => { Startup.Set(v); Look(); }, enabled: () => !blocked.Value).Margin(top: 24),
            Live(() => blocked.Value ? FormRow(L("Разрешите запуск в\u00A0параметрах Windows"), () => _ = Windows.System.Launcher.LaunchUriAsync(new("ms-settings:startupapps"))) : null),
            FormNote(L("Окно не\u00A0откроется: DalyCinema появится только значком у\u00A0часов.")));
    }

    private static UIElement Own(bool shared) {
        AgentModel Agent() => app.Agents.Of(shared);
        var place = Here<Place>();
        var kind = Agent().Kind;
        // Источники отмечают на сайте, рядом с открытым приложением
        Launch(() => place.Shown && App.Now.Window.Front, async (here, ct) => { while (here) { await app.Agents.Of(shared).Refresh(); await Task.Delay(15_000, ct); } });
        return Screen(AgentText.Title(kind), () => Live(() => Agent().Enabled || (shared ? app.Me?.CanShareAgent : app.Me?.CanOwnAgent) == true, can => !can
            ? MessageView(Ic.computer, AgentText.Title(kind), shared ? L("Общего агента подключает администратор сервера.") : L("Администратор этого сервера не\u00A0разрешил подключать свои компьютеры."))
            : Column(0,
                Toggle(AgentText.Use, () => Agent().Enabled, on => Turn(Agent(), on), enabled: () => { var a = Agent(); return !a.Busy && (a.Enabled || a.Available && a.Secure); }),
                Live(() => Agent().Enabled, on => on ? State(Agent) : null),
                Live(() => { var a = Agent(); return FormNote(!a.Available ? AgentText.Missing : a.Secure ? AgentText.About(kind) : AgentText.Insecure); }),
                Live(() => Agent().Enabled, on => !on ? null : Column(0,
                    // Отказали — через этот компьютер никто и не ходит
                    !shared ? null : Through(Agent).ShowIf(() => Agent().Status is not AgentStatus.Refused),
                    !shared ? null : Column(0, FormHead(AgentText.Access), Toggle(AgentText.Home, () => Agent().HomeNetwork, Agent().AllowHomeNetwork), Toggle(AgentText.Computer, () => Agent().ThisComputer, Agent().AllowThisComputer), FormNote(AgentText.AccessNote)),
                    AtLogin())))), column: Metrics.Column);
    }

    private static void Turn(AgentModel a, bool on) => app.Go(async () => {
        if (!on) { await a.TurnOff(); return; }
        if (await a.TurnOn() is { } said) app.Say(said);
        if (a.Asking is not { } other) return;
        a.Asking = null;
        // Общий агент бывает один: прежде чем отключить чужой компьютер, спрашиваем
        Ask(AgentText.Other(other.Host), AgentText.OtherNote, new Item(AgentText.Connect, () => app.Go(async () => { if (await a.TurnOn(true) is { } why) app.Say(why); })));
    });

    private static UIElement State(Func<AgentModel> agent) => Live(() => {
        var a = agent();
        var s = a.Status;
        var act = s switch {
            AgentStatus.Refused { Reason: AgentReason.Replaced or AgentReason.BadToken } => TextButton(AgentText.Connect, () => Turn(agent(), true)).When(() => !agent().Busy),
            AgentStatus.Paused => TextButton(L("Продолжить"), () => agent().Pause(false)),
            AgentStatus.Online or AgentStatus.Connecting or AgentStatus.Offline => TextButton(L("Приостановить"), () => agent().Pause(true)),
            _ => null,
        };
        return Column(0, Row(12, Dot(s), Txt(AgentText.Status(s), 15).Grow(), act?.Margin(left: 0, right: -10)).Least(height: 50), AgentText.Why(s, a.Info?.Host, a.Kind == AgentKind.Own) is { } why ? Txt(why, 13, color: Ink.Text3).Margin(left: 22, bottom: 10) : null, Hair());
    });
    /// <summary>Состояние формой, а не цветом: полный кружок — на связи, пустой — нет, знак — нужен человек</summary>
    private static UIElement Dot(AgentStatus s) => s.IsTrouble ? Sign(Ic.alert, 16).Margin(left: -3, right: -3) : Plate(null, s is AgentStatus.Online ? Ink.Text1 : null, 5, line: s is AgentStatus.Online ? null : Ink.Text3).Size(10, 10);

    private static FrameworkElement Through(Func<AgentModel> agent) => Column(0, FormHead(AgentText.Through),
        Live(() => agent().Sources switch { null => Spin(18).Left().Margin(top: 8, bottom: 8), { Count: 0 } => FormNote(AgentText.Nobody).Margin(top: 4, bottom: 6), _ => null }),
        Each(() => agent().Sources ?? [], s => s.Id, s => FormFact(s.Name, s.Last is not { } last ? "" : last.Ok ? last.Host : $"{last.Host} {AgentText.Failed}")),
        FormRow(AgentText.Site, () => OpenPage(app.Api?.Resolve("/admin/sources")?.AbsoluteUri)));
}
