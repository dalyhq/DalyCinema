using System.Text.Json;

namespace DalyCinema;

/// <summary>Домашний агент на этом компьютере — общий и свой. Вся логика в Core (`AgentModel`), здесь — процесс, хранилище и жизнь вместе с приложением</summary>
sealed class Agents : Model {
    private readonly AppModel app;
    private readonly AgentModel shared, own;
    /// <summary>Включён хоть один: окно закрыли, а приложение остаётся значком у часов</summary>
    public bool On { get => Read(field); private set => Write(ref field, value); }
    /// <summary>AgentModel о переменах сообщает событием: экран следит за этим числом</summary>
    private int Beat { get => Read(field); set => Write(ref field, value); }

    public Agents(AppModel app) {
        this.app = app;
        var store = new Store(app.Prefs);
        AgentModel Make(AgentKind k) => new(k, store, AgentProcess.Exists ? new AgentHost(() => new AgentProcess()) : null, AppModel.DeviceName);
        (shared, own) = (Make(AgentKind.Shared), Make(AgentKind.Own));
        foreach (var a in All) a.Changed += () => { Beat++; On = shared.Enabled || own.Enabled; };
        _ = new Owner(null, () => {
            Effect(() => app.Api, _ => Follow());
            // Роль могли снять, пока окна нет
            Launch(() => On, async (on, ct) => { while (on) { await Task.Delay(60_000, ct); await Recheck(); } });
            // Агента больше нет — запускаться вместе с Windows незачем
            Effect(() => On, on => { if (!on) Startup.Set(false); }, first: false);
        });
    }
    private AgentModel[] All => [shared, own];
    /// <summary>Общий или свой. Прочитано внутри `Live` и `Bind` — обновится само</summary>
    public AgentModel Of(bool common) { _ = Beat; return common ? shared : own; }
    /// <summary>Включённые: их состояние показывает значок у часов</summary>
    public IReadOnlyList<AgentModel> Running { get { _ = Beat; return [.. All.Where(a => a.Enabled)]; } }

    /// <summary>Адрес сервера известен: включённых поднимаем сразу, не дожидаясь экрана и ответа сервера</summary>
    public void Follow() {
        if (app.Api is not { } api) return;
        foreach (var a in All) {
            // Вход пропал: включённый агент сам этого не заметит
            if (api.Token == null && a.Enabled) a.Forget();
            a.Attach(api);
        }
    }
    public void Connected(Me me) { foreach (var a in All) a.Check(me); }
    private async Task Recheck() {
        if (app.Api is not { Token: not null } api) return;
        try { Connected(await api.Get<Me>("/api/me")); } catch (ApiError.Unauthorized e) { app.Handle(e); } catch (ApiError) { }
    }
    /// <summary>Выходим из аккаунта: свои агенты отключаются от сервера</summary>
    public Task Leave() => Task.WhenAll(All.Where(a => a.Enabled).Select(a => a.TurnOff()));
    /// <summary>Приложение закрывается: помощники прощаются с сервером</summary>
    public Task Quit() => Task.WhenAll(All.Select(a => a.Quit()));

    /// <summary>Токены — в хранилище Windows, галочки — в настройках приложения</summary>
    private sealed class Store(Prefs prefs) : IAgentStore {
        private readonly Vault shared = new(" agent"), own = new(" own agent");
        private Vault For(AgentKind k) => k == AgentKind.Own ? own : shared;
        public AgentToken? Token(AgentKind kind, string server) { try { return For(kind).Read(server) is { } s ? Wire.Read<AgentToken>(s) : null; } catch (JsonException) { return null; } }
        public void Keep(AgentKind kind, string server, AgentToken? token) => For(kind).Write(token == null ? null : System.Text.Encoding.UTF8.GetString(Wire.Write(token)), server);
        public bool Flag(string key) => prefs.Flag(key);
        public void Flag(string key, bool on) => prefs[key] = on ? "1" : null;
    }
}
