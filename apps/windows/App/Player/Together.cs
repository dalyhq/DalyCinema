using Microsoft.UI.Dispatching;
using Windows.Networking.Connectivity;

namespace DalyCinema;

/// <summary>Комната в плеере: общее место, готовность и разговор. Пока она есть, управление плеера идёт сюда. Связь и часы — в RoomLink; логика — apps/web/app/composables/useTogether.ts</summary>
sealed class Together(PlayerModel player, string id, bool leading) : Model {
    /// <summary>Короткую подгрузку после перемотки не объявляем: из-за неё остановились бы все</summary>
    private const double notReadyMs = 400;

    public string Id => id;
    public Room? Room { get => Read(field); private set => Write(ref field, value); }
    public bool Linked { get => Read(field); private set => Write(ref field, value); }
    public string? Me => player.App.Me?.Id;
    /// <summary>Кого ждём</summary>
    public IReadOnlyList<string> Waits => Room?.Waits(Me) ?? [];
    public bool IsHost => Room != null && Room.Host.Id == Me;
    /// <summary>Комнату создали здесь: место в ней задаём мы, а не она нам</summary>
    public bool Leading => leading;

    private readonly RoomLink link = new(player.Api, id);
    private readonly Keeper keeper = new();
    private readonly JumpWatch jumps = new();
    private readonly CancellationTokenSource stop = new();
    private readonly TaskCompletionSource first = new();
    private DispatcherQueueTimer? beat;
    private bool? told;
    private double? doubtSince;
    private bool closed;
    private static double Local => ServerClock.Local;

    /// <summary>Место комнаты</summary>
    public double Position => Room is { } r ? link.Position(r, player.DurationMs > 0 ? player.DurationMs : double.PositiveInfinity) : 0;
    /// <summary>На сколько убежали от комнаты вперёд, мс — для журнала передачи</summary>
    public double? Drift { get; private set; }

    // Вход и выход

    /// <summary>Ждём первое состояние комнаты, но не вечно: фильм важнее</summary>
    public async Task Join() {
        _ = Listen();
        beat = DispatcherQueue.GetForCurrentThread().CreateTimer();
        beat.Interval = TimeSpan.FromMilliseconds(250);
        beat.Tick += (_, _) => { if (closed) return; Tick(); TellReady(); };
        beat.Start();
        NetworkInformation.NetworkStatusChanged += Network;
        await Task.WhenAny(first.Task, Task.Delay(5000));
    }
    private void Network(object sender) { if (NetworkInformation.GetInternetConnectionProfile() != null) link.Online(); }
    private async Task Listen() {
        try {
            await foreach (var news in link.News(stop.Token)) {
                if (closed) return;
                switch (news) {
                    case RoomNews.Link l: Linked = l.On; (told, doubtSince) = (null, null); break;
                    case RoomNews.Heard { Message: var m }: Hear(m); break;
                    case RoomNews.Closed: player.RoomClosed(); return;
                }
            }
        } catch (OperationCanceledException) { } catch (Exception e) { App.Log(e); }
    }
    public void Leave() {
        if (closed) return;
        closed = true;
        stop.Cancel();
        beat?.Stop();
        NetworkInformation.NetworkStatusChanged -= Network;
        first.TrySetResult();
        Linked = false;
        Room = null;
        Stuck.Clear();
        Hand = null;
    }
    /// <summary>Знаем и комнату, и который час на сервере — можно вставать на место</summary>
    private void Arrived() { if (Room != null && link.Clock.Known) first.TrySetResult(); }

    private void Hear(RoomHear m) {
        switch (m) {
            case RoomHear.Pong: Arrived(); break;
            case RoomHear.Room { Value: var r }: Take(r); break;
            case RoomHear.Chat { Messages: var more }: Heard(more); break;
            case RoomHear.React f: Fly(f.By, f.Emoji); break;
            case RoomHear.Sticker { Thrown: var s }: Stick(s); break;
            case RoomHear.Hush { Text: var text }: if (Draft.Value.Length == 0) Draft.Value = text; player.Tell(L("Слишком часто, подождите пару секунд")); break;
        }
    }
    private void Take(Room r) {
        var was = Room;
        if (was != null && r.Joined(was) is { Count: > 0 } names) player.Tell(L("Теперь с\u00A0вами: %@", string.Join(", ", names)));
        // С новой серией сервер ждёт всех заново: прежнее «на месте» больше не считается
        if (was != null && was.Episode?.Id != r.Episode?.Id) told = false;
        Room = r;
        Pace(r, was);
        Arrived();
        if (was != null && r.Episode is { } e && was.Episode?.Id != e.Id) player.Follow(e);
        Tick();
    }

    // Общее место

    // Своё действие видно сразу, сервер его подтвердит
    public void Play() => Command(RoomState.Playing, Position, ms => new RoomSay.Play(ms));
    public void Pause() => Command(RoomState.Paused, player.ExactMs, ms => new RoomSay.Pause(ms));
    public void Seek(double ms) { Place(ms); Command(null, ms, x => new RoomSay.Seek(x)); }
    public void Episode(string episode) { if (Room?.Episode?.Id != episode) link.Say(new RoomSay.Episode(episode)); }

    private void Command(RoomState? state, double ms, Func<double, RoomSay> message) {
        if (Room is not { } r) return;
        Room = r with { State = state ?? r.State, PositionMs = ms, At = new(link.Clock.Now(Local)) };
        link.Say(message(ms));
        Tick();
    }
    private void Place(double ms) { player.Place((int)Math.Round(ms), true); keeper.Moved(Local); }

    /// <summary>Своя скорость, которую сервер ещё не подтвердил</summary>
    private (double rate, double until)? askedRate;
    public void SetRate(double rate) {
        if (Room is not { } r) return;
        askedRate = (rate, Local + 3000);
        // Дальше место считается с новой скоростью, поэтому сначала закрепляем нынешнее
        Room = r with { PositionMs = Position, At = new(link.Clock.Now(Local)), Rate = rate };
        player.Pace(rate);
        link.Say(new RoomSay.Rate(rate));
    }
    /// <summary>Скорость комнаты. Создатель приносит свою</summary>
    private void Pace(Room r, Room? was) {
        if (leading) return;
        if (askedRate is var (rate, until) && (rate == r.Speed || Local > until)) askedRate = null;
        if (askedRate != null || player.Rate == r.Speed) return;
        player.Pace(r.Speed);
        if (was != null && r.People.FirstOrDefault(p => p.Id == r.RateBy) is { } by) player.Tell(L("%@: скорость %@", by.Name, Format.Speed(player.Rate)));
    }

    /// <summary>Своя озвучка, которую сервер ещё не подтвердил: его прежний ответ её не отменяет</summary>
    private (string id, double until)? asked;
    /// <summary>Уже включённая здесь озвучка комнаты</summary>
    private (Room.Sound sound, string session)? tuned;
    public void Voice(string audio) { asked = (audio, Local + 3000); link.Say(new RoomSay.Audio(audio)); }
    /// <summary>Озвучка общая: включаем такую же у себя. Нет похожей — остаётся своя</summary>
    private void Tune(Room r) {
        if (r.Audio is not { } want || player.Session is not { } s) return;
        if (asked is var (id, until) && (id == want.Id || Local > until)) asked = null;
        if (asked != null || tuned is var (sound, session) && sound == want && session == s.Id) return;
        var again = tuned?.sound == want;
        tuned = (want, s.Id);
        if (want.Same(s.Version.Audio) is not { } a || a.Id == player.AudioId) return;
        player.Choose(a, true);
        if (!again) player.Tell(L("%@: озвучка «%@»", want.By, a.Studio ?? Format.Tongue(a.Lang, a.LangName)));
    }

    private bool Settled => player.Ready && player.Session is { } s && Room is { } r && s.Episode?.Id == r.Episode?.Id;

    private void Tick() {
        if (closed || Room is not { } r) return;
        if (!Settled) {
            jumps.Reset();
            // Серию сменили, пока открывалась прежняя
            if (player.Ready && r.Episode is { } e) player.Follow(e);
            return;
        }
        var now = Local;
        if (leading) {
            // Комната только что создана: приводим её к своему месту
            if (!Linked) return;
            leading = false;
            var here = player.Seeking ? player.PositionMs : player.ExactMs;
            Command(null, here, ms => new RoomSay.Seek(ms));
            Command(RoomState.Playing, here, ms => new RoomSay.Play(ms));
            if (player.AudioId is { } audio) Voice(audio);
            if (player.Rate != r.Speed) SetRate(player.Rate);
            return;
        }
        Tune(r);
        if (player.Seeking) { jumps.Reset(); return; }
        var mine = player.ExactMs;
        if (Outside(r, mine, now)) return;

        // Дальше просим сами: прежние просьбы человека комната уже знает
        if (r.State == RoomState.Playing && !player.Halted) player.Agree();

        var want = Position;
        // Последние полсекунды плеер не перематывает: там серия уже кончилась
        var last = player.DurationMs > 0 ? player.DurationMs - 500 : double.PositiveInfinity;
        if (r.State == RoomState.Paused) {
            player.Halt();
            if (Math.Abs(mine - Math.Min(want, last)) > 120) Place(Math.Min(want, last));
            return;
        }
        if (player.AtEnd || want >= last) return;
        if (player.Halted) { player.Run(); return; }
        if (!player.Running || !link.Clock.Known) return;
        Drift = mine - want;
        var step = keeper.Next((mine - want) / r.Speed, now);
        if (step.Seek is { } seek) player.Place((int)Math.Round(want + seek * r.Speed), true);
        player.Chase(step.Rate);
    }

    /// <summary>Остановили, пустили или перемотали мимо нас: Windows отобрала звук, выдернули наушники</summary>
    private bool Outside(Room r, double mine, double now) {
        // Своё действие плеер выполняет не мгновенно
        if (now - player.AskedAt <= 700) { jumps.Reset(); return false; }
        if (jumps.Jumped(mine, now, player.Running, r.Speed)) { keeper.Moved(now); Command(null, mine, ms => new RoomSay.Seek(ms)); return true; }
        if (player.Asked && player.Halted && !player.AtEnd && r.State == RoomState.Playing) { player.Agree(); Pause(); return true; }
        if (!player.Asked && !player.Halted && r.State == RoomState.Paused) { player.Agree(); Play(); return true; }
        return false;
    }

    private void TellReady() {
        if (!Linked) return;
        var ready = Settled && player.CanRun;
        if (ready == told) { doubtSince = null; return; }
        if (!ready && told == true) {
            doubtSince ??= Local;
            if (Local - doubtSince < notReadyMs) return;
        }
        doubtSince = null;
        told = ready;
        link.Say(new RoomSay.Ready(ready));
    }

    // Разговор

    public sealed record Face(int Id, string Emoji, string Name);
    public Lossy<RoomLine> Chat { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Недописанное переживает закрытие панели</summary>
    public State<string> Draft { get; } = new("");
    /// <summary>Панель с чатом открыта: непрочитанного нет, и поверх видео ничего не показываем</summary>
    public bool Reading { get => Read(field); set { Write(ref field, value); ReadAll(); if (value) Latest.Clear(); } }
    /// <summary>Последние сообщения поверх видео и реакции, пока летят</summary>
    public LiveList<RoomLine> Latest { get; } = new();
    public LiveList<Face> Faces { get; } = new();
    private string Seen { get => Read(field); set => Write(ref field, value); } = "";
    private bool talked;
    private int flown;

    public int Unread => Reading ? 0 : Chat.Count(l => string.CompareOrdinal(l.Id, Seen) > 0 && l.By != Me);
    /// <summary>Заблокировали: новое сервер уже не пришлёт, а прежнее убираем сами</summary>
    public void Forget(string person) { Chat = Chat.Where(l => l.By != person).ToLossy(); Latest.RemoveAll(l => l.By == person); Stuck.RemoveAll(s => s.By == person); }
    public void Write() {
        var text = Draft.Value.Trim();
        if (!Linked || text.Length == 0) return;
        if (link.Say(new RoomSay.Chat(text))) Draft.Value = "";
    }
    public void React(string emoji) => link.Say(new RoomSay.React(emoji));

    private void ReadAll() { if (Chat.LastOrDefault() is { } l) Seen = l.Id; }
    private void Heard(Lossy<RoomLine> more) {
        var was = Chat.Select(l => l.Id).ToHashSet();
        Chat = RoomLine.Adding(more, Chat);
        // Разговор до нашего прихода — не новость
        var before = !talked;
        talked = true;
        if (before || Reading) { ReadAll(); return; }
        if (Chat.Where(l => !was.Contains(l.Id) && l.By != Me).TakeLast(3).ToList() is not { Count: > 0 } now) return;
        Latest.Set(Latest.Concat(now).TakeLast(3));
        Later(7, () => Latest.RemoveAll(now.Contains));
    }
    private void Fly(string by, string emoji) {
        var f = new Face(++flown, emoji, Room?.People.FirstOrDefault(p => p.Id == by)?.Name ?? "");
        Faces.Set(Faces.Append(f).TakeLast(12));
        Later(2.6, () => Faces.Remove(f));
    }
    private async void Later(double seconds, Action work) { await Task.Delay(TimeSpan.FromSeconds(seconds)); if (!closed) work(); }

    // Стикеры

    public LiveList<StickerThrow> Stuck { get; } = new();
    /// <summary>Что держим в руке: на кадре виден предпросмотр, щелчок приклеит его туда</summary>
    public Sticker? Hand { get => Read(field); set { if (value?.Id != field?.Id) Turn = null; Write(ref field, value); Sent = false; } }
    /// <summary>Видео крупнее: у каждого вида свой размер</summary>
    public double HandSize { get => sizes[Hand?.ClipUrl == null ? 0 : 1].Value; set { sizes[Hand?.ClipUrl == null ? 0 : 1].Value = Math.Clamp(value, Sticker.Smallest, Sticker.Biggest); Sent = false; } }
    private readonly State<double>[] sizes = [new(Sticker.StartSize), new(Sticker.ClipSize)];
    /// <summary>Куда прилетит, в долях картинки</summary>
    public Picture.Point Spot { get => Read(field); set { Write(ref field, value); Sent = false; } } = new(0.5, 0.42);
    /// <summary>null — человек не поворачивал: тогда мем чуть наклонится сам</summary>
    public double? Turn { get => Read(field); set { Write(ref field, value is { } a ? Math.IEEERemainder(a, 360) : null); Sent = false; } }
    /// <summary>Только что бросили: предпросмотр не закрывает прилетевшее, пока его снова не тронут</summary>
    public bool Sent { get => Read(field); private set => Write(ref field, value); }
    /// <summary>Вместо ленты чата открыт выбор стикеров</summary>
    public bool TrayOpen { get => Read(field); set { Write(ref field, value); if (!value) Hand = null; } }
    private readonly Throttle throttle = new();

    private async void Stick(StickerThrow s) {
        if (!Ui.Remembered.Stickers.On) return;
        // Гифку сначала загружаем: пустое место никого не насмешит. Опоздала на весь срок — уже не к месту
        var since = Local;
        if (s.Sticker.ClipUrl is { } film) {
            var whole = await StickerStore.Prepare(s.Id, player.Api.Resolve(film));
            if (closed || Local - since > Sticker.Stick.TotalMilliseconds) { StickerStore.Forget(s.Id); return; }
            // Видео не открылось — останется немая картинка
            s = whole > 0 ? s with { Life = Math.Min(Sticker.ClipLong, whole) + 0.3 } : s with { Sticker = s.Sticker with { ClipUrl = null } };
        } else if (s.Sticker.Foreign) {
            if (await StickerStore.Data(s.Sticker, null) == null || closed || Local - since > Sticker.Stick.TotalMilliseconds) return;
        }
        Stuck.Set(Stuck.Append(s).TakeLast(10));
        Later(s.Life, () => { Stuck.RemoveAll(x => x.Id == s.Id); StickerStore.Forget(s.Id); });
    }
    public void Hurl() {
        if (Hand is not { } s || !Linked) return;
        if (!throttle.Allows(Local)) { player.Tell(L("Слишком часто, подождите пару секунд")); return; }
        Sent = true;
        var at = new RoomSay.Spot(Spot.X, Spot.Y, HandSize, Turn is { } a ? Math.Round(a) : null);
        if (s.Gif == null) { link.Say(new RoomSay.Sticker(s.Id, at)); return; }
        link.Say(new RoomSay.Gif(s, at));
        _ = GifSearch.Shared(s, player.Api);
    }
}
