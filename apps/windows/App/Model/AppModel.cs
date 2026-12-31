using System.Globalization;
using System.Text.Json.Nodes;
using DalyCinema.Ui;
using Windows.Networking.Connectivity;

namespace DalyCinema;

/// <summary>Состояние приложения: сервер, вход, человек, что сейчас играет. Одно на процесс, живёт в потоке окна: `App.Now.Model`</summary>
sealed class AppModel : Model {
    public abstract record Phase {
        public sealed record Launching : Phase;
        public sealed record Server(string? Error) : Phase;
        public sealed record Login(AuthMethods Methods, string? Error) : Phase;
        public sealed record Waiting(Me Me) : Phase;
        public sealed record Offline(string Why) : Phase;
        public sealed record Ready(Me Me) : Phase;
    }
    public Prefs Prefs { get; } = new();
    private readonly Vault vault = new();

    public Phase Now { get => Read(field); private set => Write(ref field, value); } = new Phase.Launching();
    public Api? Api { get => Read(field); private set => Write(ref field, value); }
    public PlayerModel? Player { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Растёт, когда просмотр или отметки изменили главную и страницы тайтлов</summary>
    public int Revision { get => Read(field); private set => Write(ref field, value); }
    public string? Toast { get => Read(field); private set => Write(ref field, value); }
    public Inbox Inbox { get; } = new();
    public OwnShelves Shelves { get; } = new();
    public Downloads Downloads { get; }
    public DevicePush Push { get; }
    public Agents Agents { get; }
    public Updates Updates { get; }
    /// <summary>Куда ведёт нажатое уведомление; забирает главная</summary>
    public Route? Jump { get => Read(field); set => Write(ref field, value); }
    /// <summary>Чужой сайт, открытый ради входа плагина, возвращает сюда одноразовый `state`: dalycinema://plugins?oauth=&lt;state&gt;</summary>
    public TaskCompletionSource<string?>? Site { get; set; }
    /// <summary>Посмотрели или закрыли «Итоги года»: приглашение уходит с главной сразу, не дожидаясь сервера</summary>
    public LiveList<int> Recapped { get; } = new();
    /// <summary>Только что досмотренный тайтл: его страница один раз спросит, понравилось ли</summary>
    public string? Finished { get => Read(field); set => Write(ref field, value); }
    /// <summary>«Без спойлеров»: серии, которые человек открыл сам. До перезапуска</summary>
    public LiveList<string> Revealed { get; } = new();

    public Me? Me => (Now as Phase.Ready)?.Me;
    /// <summary>Без сети — те, что были в последний раз</summary>
    public UserSettings? Settings => Me?.Settings ?? Downloads.Owner?.Settings;
    public string ServerHost => Api?.Base is { } u ? u.IsDefaultPort ? u.Host : $"{u.Host}:{u.Port}" : "";

    public AppModel() {
        (Downloads, Push, Agents, Updates) = (new(this), new(this), new(this), new(this));
        Downloads.Caps = Caps.Now;
        Settle();
    }

    /// <summary>Работа, которую не прерывает уход с экрана</summary>
    public async void Go(Func<Task> work) { try { await work(); } catch (OperationCanceledException) { } catch (Exception e) { Handle(e); } }

    public async Task SeenRecap(int year) {
        if (!Recapped.Contains(year)) Recapped.Add(year);
        // Не дошло — сервер позовёт ещё раз, говорить об этом незачем
        try { if (Api is { } api) await api.Call("PUT", $"/api/recap/{year}/seen"); } catch (ApiError.Unauthorized e) { Handle(e); } catch (ApiError) { }
    }

    // Язык

    /// <summary>Язык приложения. Сменился — всё на экране строится заново</summary>
    public string Language { get => Read(field); private set => Write(ref field, value); } = "ru";
    /// <summary>Выбор в настройках приложения; null — само</summary>
    public string? ChosenLanguage => Prefs["language"];
    public void Speak(string? code) { Prefs["language"] = code; Settle(); }
    private void Settle(string? server = null) {
        if (server != null) Prefs["serverLanguage"] = server;
        IReadOnlyList<string> knows = [.. Windows.System.UserProfile.GlobalizationPreferences.Languages, CultureInfo.CurrentUICulture.Name];
        var code = Lang.Pick(Lang.All, ChosenLanguage, Prefs["serverLanguage"], knows);
        if (code == Lang.Code && code == Language) return;
        Lang.Use(code);
        Language = code;
        Revision++;
    }

    // Подключение

    /// <summary>`debug` — сервер и токен для проверок: `DalyCinema.exe --server http://… --token mock`</summary>
    public async Task Launch((string server, string? token)? debug = null) {
        if (debug is { } d) {
            if (Api.Candidates(d.server) is not [var url, ..]) return;
            Api = new Api(url, d.token);
            await (d.token == null ? ShowLogin() : LoadMe());
            return;
        }
        // «Повторить» зовёт сюда же
        if (!(Now is Phase.Launching && Api == null || Now is Phase.Offline)) return;
        if (Prefs["server"] is not { } kept || !Uri.TryCreate(kept, UriKind.Absolute, out var u)) { Now = new Phase.Server(null); return; }
        Api = new Api(u, vault.Read(u.ToString()));
        await (Api.Token == null ? ShowLogin() : LoadMe());
    }

    /// <summary>Введённый адрес сервера живёт здесь, а не в форме: не подошёл — его правят, а не набирают заново</summary>
    public State<string> Address { get; } = new("");
    public async Task Connect(string input) { if (await Reach(input) is { } m) { Now = new Phase.Login(m, null); Address.Value = ""; } }
    private async Task<AuthMethods?> Reach(string input) {
        var list = Api.Candidates(input);
        if (list.Count == 0) { Now = new Phase.Server(L("Похоже, в адресе опечатка")); return null; }
        string? last = null;
        foreach (var url in list) try {
            var client = new Api(url);
            var methods = await client.First<AuthMethods>("/api/auth/methods");
            Api = client;
            Settle(methods.Language);
            Prefs["server"] = url.ToString();
            return methods;
        } catch (ApiError.BadResponse) { last = L("По этому адресу отвечает не DalyCinema"); } catch (ApiError e) { last ??= e.Message; }
        Now = new Phase.Server(last);
        return null;
    }
    /// <summary>Демо с экрана подключения: сервер вшит в сборку, и сразу гость на нём</summary>
    public async Task TryDemo() {
        if (await Reach(Built.Demo) is not { } methods) return;
        if (methods.Demo != true) { Now = new Phase.Login(methods, null); return; }
        try { await Enter("demo"); } catch (ApiError e) { Now = new Phase.Login(methods, e.Message); }
    }
    /// <summary>Вход без сайта: гостем (`demo`) или по имени и паролю (`local`)</summary>
    public async Task Enter(string way, params (string, object?)[] who) {
        if (Api is not { } api) return;
        await SignedIn((await api.Send<Entered>("POST", $"/api/auth/{way}", Wire.Body([("name", DeviceName), ("platform", Platform), .. who]))).Token);
    }
    public const string Platform = "windows";
    /// <summary>Как человек назвал компьютер</summary>
    public static string DeviceName => Environment.MachineName;

    public async Task ShowLogin(string? error = null) {
        if (Api is not { } api) { Now = new Phase.Server(null); return; }
        try { Now = new Phase.Login(await new Api(api.Base).First<AuthMethods>("/api/auth/methods"), error); } catch (ApiError e) { Now = new Phase.Offline(e.Message); }
    }
    public async Task SignedIn(string token) {
        if (Api is not { } now) return;
        vault.Write(token, now.Base.ToString());
        Api = now.With(token);
        await LoadMe();
    }
    public async Task LoadMe() {
        if (Api is not { } now) return;
        Downloads.Prepare();
        // Сеть есть, а сервер молчит: скачанное не ждёт, пока истечёт весь срок
        using var hurry = new CancellationTokenSource();
        async void Hurry() { try { await Task.Delay(4000, hurry.Token); if (Now is Phase.Launching && Downloads.Owner != null) Now = new Phase.Offline(L("Сервер не отвечает")); } catch (OperationCanceledException) { } }
        Hurry();
        try {
            var me = await now.First<Me>("/api/me");
            Api = now.With(me.Features);
            Settle(me.Language);
            // Прежний вход мог не успеть отправить своё: оно старше выбранного без сети
            if (wishes?.Unsent is { } own) unsent = unsent == null ? own : SettingsChange.Join(own, unsent);
            wishes = new(me.Settings);
            Now = Admitted(me) ? new Phase.Ready(me) : new Phase.Waiting(me);
            Downloads.Connected(me);
            Agents.Connected(me);
            App.Now.Crashes.Send(this);
            if (unsent is { } change) { unsent = null; await UpdateSettings(change); }
        } catch (ApiError.Unauthorized) { ForgetToken(); await ShowLogin(); } catch (ApiError e) { Now = new Phase.Offline(e.Message); } finally { hurry.Cancel(); }
    }

    private static bool Admitted(Me me) => me.Roles.Any(r => r is Role.Viewer or Role.Admin);
    /// <summary>Тихо перечитывает человека: пока приложение спало или связи не было, настройки и доступ могли поменяться</summary>
    private async Task Reread() {
        // Сначала своё, выбранное без сети: иначе прежнее с сервера его затрёт
        await Send();
        if (Me == null || Api is not { } api || wishes is not { } w) return;
        var turn = w.Turn;
        Me me;
        try { me = await api.Get<Me>("/api/me"); } catch (ApiError.Unauthorized e) { Handle(e); return; } catch (ApiError) { return; }
        if (w != wishes || Me == null) return;
        // Пока спрашивали, пришло новее
        if (w.Turn == turn) w.Hear(me.Settings);
        if (me.Features != api.Features) Api = api.With(me.Features);
        Settle(me.Language);
        if (!Admitted(me)) { await ClosePlayer(); Now = new Phase.Waiting(me); return; }
        Wear(me, w);
    }

    /// <summary>Перемены с других устройств — сразу, пока человек вошёл</summary>
    public void Follow() => _ = new Owner(null, () => Flow.Launch(() => Me == null ? null : Api, async (api, ct) => {
        if (api == null) return;
        var news = link = new ChangeLink(api);
        void Network(object _) { if (NetworkInformation.GetInternetConnectionProfile() != null) news.Wake(); }
        NetworkInformation.NetworkStatusChanged += Network;
        try {
            await foreach (var c in news.News(ct)) switch (c) {
                case Change.Settings s when wishes is { } w: w.Hear(s.All); if (Me is { } me) Wear(me, w); break;
                case Change.Title t: Retuned[t.Id]++; break;
                case Change.Access or Change.Back: await Reread(); break;
            }
        } finally { NetworkInformation.NetworkStatusChanged -= Network; }
    }));
    private ChangeLink? link;
    /// <summary>В окно вернулись после перерыва</summary>
    public void Returned() { link?.Wake(); Go(Reread); }
    /// <summary>У какого тайтла сколько раз поменяли выбор, в том числе на других устройствах</summary>
    public LiveMap<string, int> Retuned { get; } = new();

    public async Task SignOut() {
        await ClosePlayer();
        await Agents.Leave();
        try { if (Api is { } api) await api.Call("POST", "/api/auth/logout"); } catch (ApiError) { }
        await Leave();
    }
    /// <summary>На компьютере не остаётся ни входа, ни скачанного</summary>
    private async Task Leave(string? note = null) { Downloads.Wipe(); ForgetToken(); await ShowLogin(note); }
    public async Task DeleteAccount() {
        await ClosePlayer();
        try { if (Api is { } api) await api.Call("DELETE", "/api/me"); } catch (ApiError e) { Handle(e); return; }
        await Agents.Leave();
        await Leave(L("Аккаунт удалён вместе со\u00A0всеми данными"));
    }
    public async Task ChangeServer() {
        await ClosePlayer();
        await Agents.Leave();
        Downloads.Wipe();
        ForgetToken();
        Prefs["server"] = null;
        Api = null;
        Now = new Phase.Server(null);
    }
    private void ForgetToken() {
        Push.Forget();
        Downloads.Halt();
        if (Api is { } api) { vault.Write(null, api.Base.ToString()); Api = new Api(api.Base); }
        (wishes, unsent) = (null, null);
        Retuned.Clear();
        adopted.Clear(); listed.Clear(); Waits.Clear(); rates.Clear();
        Rooms = [];
        Recapped.Clear();
        Inbox.Clear(); Shelves.Clear();
        App.Now.Sheets.Clear();
        Pictures.Wipe();
    }

    /// <summary>Ссылка `dalycinema://…` из браузера или другой программы: место в приложении или приглашение</summary>
    public async Task Open(string link) {
        if (link.StartsWith("dalycinema://plugins")) { Site?.TrySetResult(System.Web.HttpUtility.ParseQueryString(new Uri(link).Query)["oauth"]); return; }
        // Приложение могло запуститься от этого нажатия
        for (var i = 0; i < 50 && Me == null && Now is Phase.Launching; i++) await Task.Delay(100);
        var place = AppLink.Parse(link);
        if (Me == null) { Say(place != null ? L("Войдите, а\u00A0потом откройте ссылку ещё раз") : L("Войдите, а\u00A0потом откройте приглашение ещё раз")); return; }
        var elsewhere = AppLink.Elsewhere(link, Api?.Base);
        switch (place) {
            case AppLink.Play p: if (await Has(p.Id, elsewhere)) Play(new PlaybackRequest(p.Id, p.Episode), at: p.At); return;
            case AppLink.Title t: if (await Has(t.Id, elsewhere)) { await ClosePlayer(); Jump = new Route.Title(t.Id); } return;
        }
        switch (Invite.Parse(link, Api?.Base)) {
            case Invite.Found.Room r: await Join(r.Id, elsewhere); break;
            case Invite.Found.OtherServer: Say(L("Это приглашение на\u00A0другой сервер")); break;
        }
    }

    /// <summary>Адрес в ссылке не наш: свой сервер под другим именем тайтл знает, чужой — нет</summary>
    private async Task<bool> Has(string title, bool elsewhere) {
        if (!elsewhere) return true;
        try { if (Api is { } api) await api.Call("GET", $"/api/titles/{title}"); return true; } catch (ApiError e) { if (e.IsNotFound) Say(L("Эта ссылка на\u00A0другой сервер")); else Handle(e); }
        return false;
    }

    /// <summary>401 посреди работы: вход отозвали на сайте</summary>
    public void Handle(Exception e) {
        if (e is OperationCanceledException) return;
        if (e is ApiError.Unauthorized) { if (Me == null) return; ForgetToken(); Go(async () => { await ClosePlayer(); await ShowLogin(L("Вход на этом устройстве отозван")); }); } else {
            if (e is not (ApiError or DiskError)) App.Log(e);
            Say(e.Words());
        }
    }
    private int said;
    public async void Say(string text) {
        Toast = text;
        var n = ++said;
        await Task.Delay(3500);
        if (n == said) Toast = null;
    }
    /// <summary>Данные поменялись: открытые страницы обновятся</summary>
    public void Touch() => Revision++;

    // Настройки и действия с тайтлами

    private Wishes? wishes;
    /// <summary>По одному: иначе прежний выбор мог бы догнать новый</summary>
    private readonly SemaphoreSlim line = new(1);
    /// <summary>Выбранное без сети: отправим, когда она появится</summary>
    private JsonObject? unsent;

    /// <summary>`change` — только то, что тронули. Видно сразу; сервер отказал — возвращается прежнее, а без сети ждёт связи</summary>
    public async Task UpdateSettings(JsonObject change) {
        if (Me is not { } me || Api == null || wishes is not { } w) {
            if (Downloads.Owner is not { } owner) return;
            unsent = SettingsChange.Join(unsent, change);
            Downloads.Keep(owner with { Settings = owner.Settings.With(change) });
            return;
        }
        w.Ask(change);
        Wear(me, w);
        await Send();
    }
    /// <summary>Отправляет всё, что ждёт, по порядку. Связи нет — остальное остаётся и попробует ещё раз само</summary>
    private async Task Send() {
        var missed = false;
        await line.WaitAsync();
        try {
            while (wishes is { } w && Me != null && Api is { } api && w.Next is { } change) {
                UserSettings? answer = null;
                try { answer = await api.Send<UserSettings>("PATCH", "/api/me/settings", change); } catch (ApiError e) when (e.IsAway) { Later(); return; } catch (ApiError e) { Handle(e); }
                // Пока ждали, человек вышел или вошёл другой
                if (w != wishes || Me is not { } now) return;
                missed |= w.Done(change, answer);
                Wear(now, w);
            }
            lost = 0;
        } finally { line.Release(); }
        if (missed) await Reread();
    }
    private int lost;
    private bool later;
    private async void Later() {
        if (later) return;
        later = true;
        await Task.Delay((int)ChangeLink.DelayMs(lost++));
        later = false;
        Go(Send);
    }
    /// <summary>Человек с настройками, какие они сейчас</summary>
    private void Wear(Me me, Wishes w) {
        var (was, next) = (Me, me with { Settings = w.Now });
        if (next == was) return;
        Now = new Phase.Ready(next);
        Downloads.Keep(next);
        if (was != null && was.Settings != next.Settings) Player?.Heard(was.Settings, next.Settings);
    }
    /// <summary>Возвращает новое состояние; при ошибке — прежнее</summary>
    public async Task<bool> SetInList(string id, bool on) {
        try {
            if (Api is { } api) await api.Call(on ? "PUT" : "DELETE", $"/api/titles/{id}/list");
            listed[id] = on;
            Say(on ? L("Добавлено в «Мой список»") : L("Убрано из «Моего списка»"));
            Revision++;
            return on;
        } catch (ApiError e) { Handle(e); return !on; }
    }
    public async Task<bool> Rate(string id, int value) {
        try { if (Api is { } api) await api.Call("PUT", $"/api/titles/{id}/rating", Wire.Body(("value", value))); rates[id] = value; return true; } catch (ApiError e) { Handle(e); return false; }
    }
    /// <summary>Поставленные отсюда: карточки на полках о них ещё не знают</summary>
    private readonly LiveMap<string, int?> rates = new();
    public bool Liked(string? id, int? known) => ((id != null ? rates[id] : null) ?? known) == 1;
    public async Task ToggleLike(TitleCard card, DiscoverItem? wide, bool now) {
        try { if (await Rate(wide != null ? await Adopt(wide) : card.Id, now ? 0 : 1)) Say(now ? L("Больше не в понравившихся") : L("Запомнили: вам нравится")); } catch (ApiError e) { Handle(e); }
    }
    public async Task<bool> SetScore(string id, int? n) {
        try {
            if (Api is { } api) await api.Call("PUT", $"/api/titles/{id}/score", Wire.Body(("score", n)));
            if (Score.Liked(n) is not 0 and var liked) Say(liked > 0 ? L("Будем советовать больше похожего") : L("Будем советовать такое реже"));
            return true;
        } catch (ApiError e) { Handle(e); return false; }
    }
    public async Task SetWatched(string id, bool on, int? season = null, string? episodeId = null) {
        try { if (Api is { } api) await api.Call("PUT", $"/api/titles/{id}/watched", Wire.Filled(("watched", on), ("season", season), ("episodeId", episodeId))); Revision++; } catch (ApiError e) { Handle(e); }
    }
    public async Task HideFromContinue(string id) { try { if (Api is { } api) await api.Call("DELETE", $"/api/continue/{id}"); Revision++; } catch (ApiError e) { Handle(e); } }

    // Всё кино

    /// <summary>Заведённые отсюда: ответ витрины о них ещё не знает</summary>
    private readonly LiveMap<string, string> adopted = new();
    private readonly Dictionary<string, Task<string>> adopting = [];
    /// <summary>В «Моём списке»; о тайтлах витрины сервер этого не говорит</summary>
    private readonly LiveMap<string, bool?> listed = new();
    /// <summary>О каких фильмах просили сказать только что</summary>
    public LiveMap<string, bool?> Waits { get; } = new();

    public enum Answer { More, Less, Hide }
    /// <summary>Ответ на совет: полки пересчитываются сразу</summary>
    public async Task Reply(DiscoverItem d, Answer value) {
        var word = value.ToString().ToLowerInvariant();
        try {
            if (Api is { } api) await api.Call("PUT", "/api/feedback", TitleId(d) is { } id ? Wire.Body(("value", word), ("titleId", id)) : Wire.Body(("value", word), ("external", Wire.Body(("source", d.Provider), ("id", d.Id), ("kind", d.Kind.Raw())))));
            Say(value switch { Answer.More => L("Будем советовать больше похожего"), Answer.Less => L("Будем советовать такое реже"), _ => L("Больше не покажем") });
            Revision++;
        } catch (ApiError e) { if (e.IsNotFound) Say(L("Сервер старше приложения и этого ещё не умеет")); else Handle(e); }
    }
    public string? TitleId(DiscoverItem d) => d.TitleId ?? adopted[d.Key];
    public bool InList(DiscoverItem d) => TitleId(d) is { } id && listed[id] == true;
    public bool InList(TitleCard c) => listed[c.Id] ?? c.InList;

    /// <summary>Заводит тайтл с описанием и сезонами. Идёт несколько секунд и не прерывается, если со страницы ушли</summary>
    public async Task<string> Adopt(DiscoverItem d) {
        if (TitleId(d) is { } id) return id;
        if (Api is not { } api) throw new OperationCanceledException();
        if (!adopting.TryGetValue(d.Key, out var going)) adopting[d.Key] = going = Work();
        return await going;
        async Task<string> Work() {
            await Task.Yield();
            try {
                var t = await api.Send<DiscoveredTitle>("POST", "/api/discover", Wire.Body(("provider", d.Provider), ("id", d.Id), ("kind", d.Kind.Raw()), ("anime", d.Anime)), Api.Patient);
                adopted[d.Key] = t.Id;
                return t.Id;
            } finally { adopting.Remove(d.Key); }
        }
    }
    public async Task ToggleList(DiscoverItem d) { try { await SetInList(await Adopt(d), !InList(d)); } catch (ApiError e) { Handle(e); } }

    // Плеер

    /// <summary>`at` — с этого места, а не с того, что помнит сервер</summary>
    public void Play(PlaybackRequest request, (string id, bool mine)? room = null, int? at = null) {
        if (Api is not { } api) return;
        // Через пару секунд приложение закроется, чтобы открыться новым
        if (Updates.Now == Updates.Step.Installing) { Say(L("Устанавливаем…")); return; }
        var old = Player;
        var p = new PlayerModel(this, api, request);
        Player = p;
        Steps.Screen("player");
        Go(async () => { if (old != null) await old.Close(); await p.Start(room, at); });
    }
    public void Play(PlayTarget t) => Play(new PlaybackRequest(t.TitleId, t.EpisodeId));
    public async Task ClosePlayer() {
        if (Player is not { } p) return;
        Player = null;
        if (p.Over) Finished = p.Session?.Title.Id;
        await p.Close();
        await Downloads.Closed();
        Revision++;
    }

    /// <summary>Адрес из уведомления — страница сайта: тайтлы, заявки и друзья есть и здесь. null — открыто без экрана или только на сайте</summary>
    public Route? RouteOf(string href, NoticeKind kind) {
        string Tail(string prefix) => new([.. href[prefix.Length..].TakeWhile(c => c is not ('?' or '/'))]);
        if (href.StartsWith("/requests") && Me?.UsesRequests == true) return new Route.Requests();
        if (href.StartsWith("/title/")) return new Route.Title(Tail("/title/"));
        if (href.StartsWith("/friends")) return new Route.Friends();
        if (href == "/settings/plugins") return new Route.Plugins();
        if (href.StartsWith("/plugin/")) return new Route.Plugin(Tail("/plugin/"), "", "");
        if (kind == NoticeKind.Invite && href.Split("room=") is [_, var room]) Go(() => Join(room.Split('&')[0]));
        return null;
    }

    // Смотреть вместе

    /// <summary>Открытые сейчас комнаты: их видит каждый, кому доступен тайтл</summary>
    public IReadOnlyList<Room> Rooms { get => Read(field); private set => Write(ref field, value); } = [];
    // Без комнат тоже можно: о сбое молчим
    public async Task RefreshRooms() { if (Me != null && Api is { } api) try { var r = await api.Get<Lossy<Room>>("/api/rooms"); if (!r.SequenceEqual(Rooms)) Rooms = r; } catch (ApiError) { } }

    /// <summary>Открывает комнату и входит в неё: место в ней наше</summary>
    public async Task OpenRoom(string titleId, string? episode) {
        try { if (Api is { } api) Enter(await api.Send<Room>("POST", "/api/rooms", Wire.Filled(("titleId", titleId), ("episodeId", episode))), true); } catch (ApiError e) { Handle(e); }
    }
    public async Task Join(string id, bool elsewhere = false) {
        // Уже там
        if (Player?.RoomId == id) return;
        try { if (Api is { } api) Enter(await api.Get<Room>($"/api/rooms/{id}"), false); } catch (ApiError e) { if (e.IsNotFound) Say(elsewhere ? L("Это приглашение на\u00A0другой сервер") : L("Комната закрыта")); else Handle(e); }
    }
    private void Enter(Room r, bool mine) => Play(new PlaybackRequest(r.Title.Id, r.Episode?.Id), (r.Id, mine));
}
