using System.Text.Json;
using System.Text.Json.Nodes;

namespace DalyCinema.Core;

// Договор с помощником `dalycinema-agent hub --stdio`. Та сторона — vendor/dalyhub/agent/src/stdio.rs.

/// <summary>GET /api/me/hub: подключён ли сервер к DalyHub и вошёл ли человек через него</summary>
public sealed record MyHub(bool Connected = false, bool Account = false, string? Name = null, string? Url = null, string? Sub = null, MyHub.Ready? Agent = null) {
    public sealed record Machine(string Name, bool Online = false);
    /// <summary>Компьютеры, через которые сейчас можно ходить: свой и тот, что работает за сервер</summary>
    public sealed record Ready(Machine? Own = null, Machine? Shared = null);
    /// <summary>Домашний агент — дело Хаба, а не этого сервера</summary>
    public bool Rules => Connected && Account;
}

/// <summary>POST /api/me/hub/computer: ключ, которым этот компьютер узнаёт Хаб</summary>
public sealed record HomeTied(string MachineId, string Token, string HubUrl, string TunnelUrl, string? Sub = null) { public override string ToString() => $"{nameof(HomeTied)} {MachineId}"; }

/// <summary>Состояние агента, каким его видят все приложения Daly на этом компьютере</summary>
public sealed record HomeStatus(HomeStatus.Link State, string? Reason = null, bool Here = false, string? HostApp = null, string? Primary = null, string? Sub = null, bool HomeNetwork = false, bool ThisComputer = false) {
    public enum Link { Unlinked, Off, Connecting, Active, Standby, Offline, Refused }

    /// <summary>Незнакомое пропускаем: помощник может быть новее приложения</summary>
    public static HomeWord? Of(string line) {
        try {
            using var d = JsonDocument.Parse(line);
            if (d.RootElement is not { ValueKind: JsonValueKind.Object } o) return null;
            string? Text(string k) => o.Soft<string>(k);
            bool Flag(string k) => o.Soft<bool?>(k) == true;
            return Text("type") switch {
                "status" => new HomeWord.Now(new(Text("state") switch { "unlinked" => Link.Unlinked, "off" => Link.Off, "active" => Link.Active, "standby" => Link.Standby, "offline" => Link.Offline, "refused" => Link.Refused, _ => Link.Connecting },
                    Text("reason"), Flag("here"), Text("hostApp"), Text("primary"), Text("sub"), Flag("homeNetwork"), Flag("thisComputer"))),
                "register" => Text("fingerprint") is { } print && Text("name") is { } name && Text("os") is { } os ? new HomeWord.Me(print, name, os) : null,
                "failed" => new HomeWord.Failed(),
                _ => null,
            };
        } catch (JsonException) { return null; }
    }
}
public abstract record HomeWord {
    public sealed record Now(HomeStatus Status) : HomeWord;
    /// <summary>Чем этот компьютер назовётся Хабу</summary>
    public sealed record Me(string Fingerprint, string Name, string Os) : HomeWord;
    public sealed record Failed : HomeWord;
}

/// <summary>
/// Домашний агент DalyHub: один на компьютер и общий с DalyWave. Живёт в том из открытых приложений, которое успело первым, а когда его закрывают,
/// место занимает другое. Работает, когда сервер подключён к Хабу и человек вошёл через него; без Хаба остаются прежние агенты (`AgentModel`).
/// Ошибки сервера выходят наружу как ApiError. Звать из одной нити — из окна
/// </summary>
public sealed class HomeAgent(IAgentStore store, AgentHost? host, string folder, string computerName) {
    /// <summary>В этом приложении входил человек с Хабом: помощника поднимаем сразу, а при выходе отпускаем компьютер</summary>
    private const string joined = "homeAgent";

    public MyHub? Hub { get; private set; }
    public HomeStatus? Seen { get; private set; }
    public bool Busy { get; private set; }
    public event Action? Changed;

    /// <summary>Здесь правит Хаб: прежних агентов не показываем</summary>
    public bool Rules => Hub?.Rules == true && host != null;
    /// <summary>Компьютер привязан к другому человеку: включить — значит забрать его себе</summary>
    public bool Foreign => Seen?.Sub is { } s && s != Hub?.Sub;
    public AgentStatus Status => !Rules || Foreign ? new AgentStatus.Off() : Seen switch {
        null or { State: HomeStatus.Link.Unlinked } => new AgentStatus.Off(),
        { State: HomeStatus.Link.Off } => paused ? new AgentStatus.Paused() : new AgentStatus.Off(),
        { State: HomeStatus.Link.Connecting } => new AgentStatus.Connecting(),
        { State: HomeStatus.Link.Active } => new AgentStatus.Online(),
        { State: HomeStatus.Link.Standby } => new AgentStatus.Refused(AgentReason.Replaced),
        { State: HomeStatus.Link.Offline } => new AgentStatus.Offline(AgentReason.Unreachable),
        { Reason: "unlinked" or "broken" } => new AgentStatus.Refused(AgentReason.BadToken),
        { Reason: "insecure" } => new AgentStatus.Refused(AgentReason.Insecure),
        { Reason: "old_agent" } => new AgentStatus.Refused(AgentReason.OldAgent),
        _ => new AgentStatus.Refused(AgentReason.Unknown),
    };
    /// <summary>Положение переключателя: отвязанный компьютер — это выключенный, включить заново и значит привязать</summary>
    public bool Enabled => Status is not (AgentStatus.Off or AgentStatus.Refused { Reason: AgentReason.BadToken });
    /// <summary>Держит приложение без окна. Агент в соседнем приложении — его забота</summary>
    public bool Holds => Enabled && Seen?.Here == true;
    public bool HomeNetwork => Seen?.HomeNetwork == true && !Foreign;
    public bool ThisComputer => Seen?.ThisComputer == true && !Foreign;

    private Api? api;
    private bool running, hearing, paused;
    /// <summary>Помощник отвечает на «чем привязать» следующей строкой</summary>
    private TaskCompletionSource<HomeWord?>? asked;
    private TaskCompletionSource news = new();

    /// <summary>Адрес сервера известен: помощника поднимаем сразу, не дожидаясь экрана и ответа сервера</summary>
    public void Attach(Api to) {
        api = to;
        if (!hearing && host != null) { host.Line += Hear; hearing = true; }
        if (to.Token == null) Forget(); else if (store.Flag(joined)) Run();
    }

    /// <summary>
    /// Вход подтверждён. `old` — прежние агенты этого сервера: были включены — человек уже согласился, что компьютер работает, и он переходит к Хабу
    /// </summary>
    public async Task Check(Me me, params AgentModel[] old) {
        if (host == null || api is not { Token: not null } to) return;
        MyHub hub;
        // Сервер не ответил — остаётся прежнее: из-за пропавшей на минуту сети компьютер не отвязывают
        try { hub = await to.Find<MyHub>("/api/me/hub") ?? new(); } catch (ApiError e) when (e is not ApiError.Unauthorized) { return; }
        if (api?.Base != to.Base || api.Token == null) return;
        if (!hub.Rules || !(me.CanOwnAgent || me.CanShareAgent)) { Forget(); return; }
        Hub = hub;
        store.Flag(joined, true);
        Run();
        Changed?.Invoke();
        await Adopt(old);
    }

    /// <summary>Вышли. Компьютер остаётся привязан, только пока тот же человек вошёл в соседнем приложении: решает сам помощник</summary>
    public void Forget() {
        if (Hub == null && !store.Flag(joined)) return;
        if (store.Flag(joined)) { Run(); Tell(("type", "leave")); store.Flag(joined, false); }
        _ = Quit();
        (Hub, Seen, paused) = (null, null, false);
        Changed?.Invoke();
    }
    /// <summary>Приложение закрывается</summary>
    public Task Quit() {
        running = false;
        asked?.TrySetResult(null);
        return host?.Stop() ?? Task.CompletedTask;
    }

    /// <summary>Возвращает, что сказать, если не вышло по делу</summary>
    public async Task<string?> TurnOn() {
        if (Busy) return null;
        Busy = true;
        Changed?.Invoke();
        try {
            paused = false;
            // Отказ сам не пройдёт — привязываем заново
            if (Seen?.Sub != null && !Foreign && !Status.IsTrouble) { Set("enabled", true); return null; }
            return await Tie();
        } finally { Busy = false; Changed?.Invoke(); }
    }
    public void TurnOff() { paused = false; Set("enabled", false); }
    public void Pause(bool on) { paused = on; Set("enabled", !on); }
    public void AllowHomeNetwork(bool on) => Set("homeNetwork", on);
    public void AllowThisComputer(bool on) => Set("thisComputer", on);

    /// <summary>Токен моста есть только у сервера: он и привязывает компьютер от имени вошедшего</summary>
    private async Task<string?> Tie() {
        if (api is not { Token: not null } to || !running) return null;
        asked?.TrySetResult(null);
        asked = new();
        Tell(("type", "register"), ("name", computerName), ("os", "Windows"));
        var said = await Task.WhenAny(asked.Task, Task.Delay(TimeSpan.FromSeconds(10))) == asked.Task ? await asked.Task : null;
        if (said is not HomeWord.Me me) return running ? HomeText.Failed : null;
        var t = await to.Send<HomeTied>("POST", "/api/me/hub/computer", Wire.Body(("fingerprint", me.Fingerprint), ("name", me.Name), ("os", me.Os)));
        // Пока ждали, могли выйти
        if (api?.Base != to.Base || api.Token == null || !running) return null;
        Tell(("type", "link"), ("machineId", t.MachineId), ("token", t.Token), ("hubUrl", t.HubUrl), ("tunnelUrl", t.TunnelUrl), ("sub", t.Sub));
        await Until(s => s.Sub == t.Sub && s.State != HomeStatus.Link.Unlinked);
        return null;
    }
    private async Task Adopt(AgentModel[] old) {
        if (!old.Any(a => a.Enabled)) return;
        await Until(_ => true);
        if (!Enabled) {
            var (home, here, idle) = (old.Any(a => a.Enabled && a.HomeNetwork), old.Any(a => a.Enabled && a.ThisComputer), old.Where(a => a.Enabled).All(a => a.Status is AgentStatus.Paused));
            try { await TurnOn(); } catch (ApiError e) when (e is not ApiError.Unauthorized) { return; }
            if (!Enabled) return;
            if (home) AllowHomeNetwork(true);
            if (here) AllowThisComputer(true);
            if (idle) Pause(true);
        }
        foreach (var a in old) if (a.Enabled) await a.TurnOff();
    }

    private void Run() {
        if (running || host == null) return;
        running = true;
        host.Begin(Line(("dir", folder), ("app", "DalyCinema")));
    }
    private void Set(string key, bool on) => Tell(("type", "set"), (key, on));
    private void Tell(params (string, JsonNode?)[] order) { if (running) host?.Say(Line(order)); }
    private static byte[] Line(params (string, JsonNode?)[] order) => [.. System.Text.Encoding.UTF8.GetBytes(new JsonObject(order.Select(o => KeyValuePair.Create(o.Item1, o.Item2))).ToJsonString()), (byte)'\n'];
    /// <summary>Помощник меняет настройки сам, чуть позже: переключатель не должен дёрнуться назад</summary>
    private async Task Until(Func<HomeStatus, bool> ok) {
        var limit = Task.Delay(TimeSpan.FromSeconds(3));
        while (running && !(Seen is { } s && ok(s)) && !limit.IsCompleted) await Task.WhenAny(news.Task, limit);
    }

    private void Hear(string line) {
        switch (HomeStatus.Of(line)) {
            case HomeWord.Now { Status: var s }:
                // Привязали в соседнем приложении: здесь вошёл тот же человек
                if (s.Sub != null && s.Sub == Hub?.Sub && Seen?.Sub != s.Sub) Tell(("type", "join"));
                Seen = s;
                var was = news;
                news = new();
                was.TrySetResult();
                Changed?.Invoke();
                break;
            case { } word: asked?.TrySetResult(word); break;
        }
    }
}

public static class HomeText {
    public static string Title => L("Домашний агент");
    public static string About => L("Плагины откроют сайты с\u00A0адреса этого компьютера. Агент на\u00A0нём один, общий с\u00A0DalyWave. Видео через него не\u00A0идёт.");
    public static string Foreign => L("На\u00A0этом компьютере его включил другой человек. Включите\u00A0— и\u00A0компьютер перейдёт к\u00A0вам.");
    public static string Failed => L("Не\u00A0получилось подключить этот компьютер");
    public static string Through(string app) => L("Работает в\u00A0приложении %@", app);

    /// <summary>Что случилось и что с этим делать</summary>
    public static string? Why(AgentStatus s, string? primary, string hub) => s switch {
        AgentStatus.Offline => L("%@ не\u00A0отвечает. Агент подключится сам, когда он вернётся.", hub),
        AgentStatus.Refused { Reason: AgentReason.Replaced } => primary == null ? AgentText.Why(s, null) : L("Основной\u00A0— «%@». Сменить его можно в\u00A0%@.", primary, hub),
        AgentStatus.Refused { Reason: AgentReason.BadToken } => L("Этот компьютер отвязали. Включите агента ещё раз."),
        AgentStatus.Refused { Reason: AgentReason.Insecure } => L("Агенту нужен адрес %@ с\u00A0https.", hub),
        AgentStatus.Refused { Reason: AgentReason.OldAgent } => L("%@ новее приложения. Обновите DalyCinema на\u00A0этом компьютере.", hub),
        AgentStatus.Refused => L("%@ не\u00A0принял этот компьютер.", hub),
        _ => null,
    };
}
