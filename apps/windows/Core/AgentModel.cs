namespace DalyCinema.Core;

/// <summary>Где лежит токен агента (на Windows — PasswordVault или DPAPI) и три его галочки. Токен — свой у каждого сервера</summary>
public interface IAgentStore {
    AgentToken? Token(AgentKind kind, string server);
    void Keep(AgentKind kind, string server, AgentToken? token);
    bool Flag(string key);
    void Flag(string key, bool on);
}

/// <summary>
/// Домашний агент на этом компьютере: плагины и источники ходят к своим сайтам отсюда. Всё, кроме окна: привязка к серверу, состояние,
/// когда запускать и останавливать. Ошибки сервера выходят наружу как ApiError. Звать из одной нити — из окна
/// </summary>
public sealed class AgentModel(AgentKind kind, IAgentStore store, AgentHost? host, string computerName) {
    public sealed record Seen(string Host, bool Ok);
    /// <summary>Источник или плагин, который ходит через агента</summary>
    public sealed record Source(string Id, string Name, Seen? Last);

    public AgentKind Kind => kind;
    public AgentStatus Status { get; private set; } = new AgentStatus.Off();
    public AgentInfo? Info { get; private set; }
    public IReadOnlyList<Source>? Sources { get; private set; }
    public bool Busy { get; private set; }
    /// <summary>Уже настроен на другом компьютере: спрашиваем, прежде чем отключить его. Согласился — `TurnOn(true)`</summary>
    public AgentInfo? Asking { get; set; }
    public bool Enabled => Status is not AgentStatus.Off;
    /// <summary>false — приложение собрано без помощника</summary>
    public bool Available => host != null;
    /// <summary>Адрес с http в домашней сети приложению годится, а токену агента — нет</summary>
    public bool Secure => api == null || AgentConfig.Secure(api.Base);
    public bool HomeNetwork { get; private set; }
    public bool ThisComputer { get; private set; }
    /// <summary>Что-то из показанного сменилось</summary>
    public event Action? Changed;

    private readonly (string Paused, string Home, string Computer) key = kind == AgentKind.Own ? ("ownAgentPaused", "ownAgentHomeNetwork", "ownAgentThisComputer") : ("agentPaused", "agentHomeNetwork", "agentThisComputer");
    private readonly Dictionary<string, Seen> seen = [];
    private Api? api;
    private AgentToken? mine;
    private bool hearing;

    /// <summary>Адрес сервера известен: если агент был включён, поднимаем сразу, не дожидаясь экрана</summary>
    public void Attach(Api to) {
        // «Повторить» без связи: агент уже поднят, лишний раз не дёргаем
        var same = Enabled && api?.Base == to.Base;
        api = to;
        if (same) return;
        // Токен прежнего сервера новому не показываем
        if (Enabled) { host?.Stop(); (mine, Info, Sources, Asking, Status) = (null, null, null, null, new AgentStatus.Off()); }
        if (!hearing && host != null) { host.Heard += Hear; hearing = true; }
        (HomeNetwork, ThisComputer) = (store.Flag(key.Home), store.Flag(key.Computer));
        // Вход пропал — токену агента тоже нечего здесь лежать
        if (to.Token == null) store.Keep(kind, to.Base.AbsoluteUri, null);
        else if (store.Token(kind, to.Base.AbsoluteUri) is { } t) { mine = t; Run(); }
        Changed?.Invoke();
    }

    /// <summary>
    /// Вход подтверждён: прав администратора больше нет — общему агенту здесь не место. Личному хватает отказа сервера:
    /// вернут доступ — тот же компьютер подключится снова. На сервере без загрузок делать нечего обоим.
    /// Пока агент включён, спрашивать `/api/me` раз в минуту: роль могли снять, пока окна нет
    /// </summary>
    public void Check(Me me) { if (Enabled && (kind == AgentKind.Shared ? !me.CanShareAgent : !me.Has(f => f.Downloads))) Forget(); }

    /// <summary>Останавливает и стирает токен. Сервер не спрашиваем: зовут и когда вход уже отозван</summary>
    public void Forget() {
        host?.Stop();
        if (api != null) store.Keep(kind, api.Base.AbsoluteUri, null);
        foreach (var k in new[] { key.Paused, key.Home, key.Computer }) store.Flag(k, false);
        (mine, Info, Sources, Asking, HomeNetwork, ThisComputer, Status) = (null, null, null, null, false, false, new AgentStatus.Off());
        seen.Clear();
        Changed?.Invoke();
    }

    /// <summary>Выключили сами: сервер тоже забывает токен — но только наш, а не того, кто нас сменил</summary>
    public async Task TurnOff() {
        var (id, to) = (mine?.Id, api);
        Forget();
        if (id == null || to == null) return;
        // Включат снова раньше ответа — отозвали бы уже новый токен
        await Working(async () => {
            try {
                if (kind == AgentKind.Own) await to.Call("DELETE", $"/api/me/agents/{id}");
                else if ((await to.Get<AgentInfo>("/api/admin/agent", timeout: TimeSpan.FromSeconds(5))).Token?.Id == id) await to.Call("DELETE", "/api/admin/agent/token");
            } catch (ApiError) { }
        });
    }

    /// <summary>Токен приложение просит само. `replacing` — человек согласился отключить другой компьютер. Возвращает, что сказать, если не вышло по делу</summary>
    public async Task<string?> TurnOn(bool replacing = false) {
        if (api is not { Token: not null } to || host == null || Busy) return null;
        if (!Secure) return AgentText.Insecure;
        string? said = null;
        await Working(async () => {
            try {
                // Пока ждали, могли выйти или сменить сервер
                if (await Token(to, replacing) is not { } t || api?.Base != to.Base || api.Token == null) return;
                store.Keep(kind, to.Base.AbsoluteUri, mine = t);
                store.Flag(key.Paused, false);
                Asking = null;
                Run();
            } catch (ApiError e) when (e.IsNotFound) { said = AgentText.OldServer; }
        });
        return said;
    }
    /// <summary>null — сначала вопрос человеку</summary>
    private async Task<AgentToken?> Token(Api to, bool replacing) {
        if (kind == AgentKind.Own) {
            var own = await to.Get<OwnAgents>("/api/me/agents");
            // Доступ забирали и вернули: этот компьютер там уже записан
            return mine != null && own.Computers.Any(c => c.Id == mine.Id) ? mine : await to.Send<AgentToken>("POST", "/api/me/agents", Wire.Body(("name", computerName)));
        }
        Info = await to.Get<AgentInfo>("/api/admin/agent");
        if (Info.Token is { } t && t.Id != mine?.Id && !replacing) { Asking = Info; return null; }
        return await to.Send<AgentToken>("POST", "/api/admin/agent/token");
    }
    private async Task Working(Func<Task> work) { Busy = true; Changed?.Invoke(); try { await work(); } finally { Busy = false; Changed?.Invoke(); } }

    public void Pause(bool on) { if (Enabled) { store.Flag(key.Paused, on); Run(); } }
    public void AllowHomeNetwork(bool on) { store.Flag(key.Home, HomeNetwork = on); Run(); }
    public void AllowThisComputer(bool on) { store.Flag(key.Computer, ThisComputer = on); Run(); }
    /// <summary>Приложение закрывается</summary>
    public Task Quit() => host?.Stop() ?? Task.CompletedTask;

    private void Run() {
        if (mine != null && api != null) {
            if (store.Flag(key.Paused)) { host?.Stop(); Status = new AgentStatus.Paused(); }
            else { Status = new AgentStatus.Connecting(); host?.Start(new(api.Base.AbsoluteUri, mine.Token, HomeNetwork, ThisComputer, computerName)); }
        }
        Changed?.Invoke();
    }

    private void Hear(AgentEvent e) {
        if (!Enabled || Status is AgentStatus.Paused) return;
        if (e is AgentEvent.Request r) {
            seen[r.Source] = new(r.Host, r.Ok);
            Sources = Sources?.Select(s => s.Name == r.Source ? s with { Last = seen[r.Source] } : s).ToArray();
        } else {
            Status = Status.After(e);
            if (Status.IsFinal) host?.Stop();
            if (e is AgentEvent.State { Now: AgentEvent.Link.Online or AgentEvent.Link.Refused } && kind == AgentKind.Shared) _ = Refresh();
        }
        Changed?.Invoke();
    }

    /// <summary>Кто ходит через общего агента. Зовут и при открытии экрана; чего сервер не дал, то остаётся прежним</summary>
    public async Task Refresh() {
        if (kind != AgentKind.Shared || api is not { Token: not null } to) return;
        async Task<T?> Try<T>(string path) where T : struct { try { return await to.Get<T>(path); } catch (ApiError) { return null; } }
        try { Info = await to.Get<AgentInfo>("/api/admin/agent"); } catch (ApiError) { }
        var (indexers, plugins) = (Try<Lossy<AgentSource>>("/api/admin/indexers"), Try<Lossy<AgentSource>>("/api/admin/plugins"));
        var (a, b) = (await indexers, await plugins);
        // Источник из плагина — тот же плагин: показываем один раз
        if ((a != null || b != null) && api == to && Enabled) Sources = [.. (a ?? []).Where(s => s.Kind != "plugin").Concat(b ?? []).Where(s => s.ViaAgent == true).Select(s => new Source(s.Id, s.Name, seen.GetValueOrDefault(s.Name)))];
        Changed?.Invoke();
    }
}
