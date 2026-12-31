using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

namespace DalyCinema.Core;

// «Смотреть вместе»: часы, место и догоняющая скорость. Перенос apps/web/app/utils/together.ts:
// числа и порядок решений те же, иначе приложение и сайт в одной комнате вели бы себя по-разному.

/// <summary>Время сервера в миллисекундах: строкой или числом</summary>
[JsonConverter(typeof(Raw))]
public readonly record struct ServerTime(double Ms) {
    public static ServerTime? Of(string s) => Date.TryParse(s, CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal, out var d) ? new(Math.Floor((d - Date.UnixEpoch).TotalMilliseconds + 0.5)) : null;
    public sealed class Raw : JsonConverter<ServerTime> {
        public override ServerTime Read(ref Utf8JsonReader r, Type type, JsonSerializerOptions options) => r.TokenType switch {
            JsonTokenType.Number => new(r.GetDouble()),
            JsonTokenType.String when r.GetString()! is var s => double.TryParse(s, NumberStyles.Float, CultureInfo.InvariantCulture, out var n) ? new(n) : Of(s) ?? throw new JsonException("не время"),
            _ => throw new JsonException("не время"),
        };
        public override void Write(Utf8JsonWriter w, ServerTime value, JsonSerializerOptions options) => w.WriteNumberValue(value.Ms);
    }
}

public enum RoomState { Playing, Paused }
public sealed record RoomPerson(string Id, string Name, bool Ready, string? AvatarUrl = null);
public sealed record RoomHost(string Id, string Name);

public sealed record Room(
    string Id,
    TitleCard Title,
    RoomHost Host,
    Lossy<RoomPerson> People,
    RoomState State,
    double PositionMs,
    // Время сервера, на которое верна позиция
    ServerTime At,
    Episode? Episode = null,
    // Озвучка, выбранная для всех
    Room.Sound? Audio = null,
    // Скорость на всех и кто её выбрал
    double? Rate = null,
    string? RateBy = null) {
    public sealed record Sound(string Id, DubType DubType, string By, string? Lang = null, string? Studio = null) {
        /// <summary>Та же озвучка в другой версии или серии; ничего похожего — пусто</summary>
        public AudioTrack? Same(IReadOnlyList<AudioTrack> tracks) =>
            tracks.FirstOrDefault(t => t.Id == Id)
                ?? tracks.FirstOrDefault(t => t.Lang == Lang && !string.IsNullOrEmpty(Studio) && t.Studio == Studio)
                ?? tracks.FirstOrDefault(t => t.Lang == Lang && t.DubType == DubType)
                ?? tracks.FirstOrDefault(t => t.Lang == Lang);
    }

    public double Speed => Rate ?? 1;

    /// <summary>Где сейчас должно быть видео</summary>
    public double Position(double serverNow, double durationMs = double.PositiveInfinity) =>
        Math.Min(Math.Max(PositionMs + (State == RoomState.Playing ? Math.Max(0, serverNow - At.Ms) * Speed : 0), 0), durationMs);
    /// <summary>Кого ждём: имена тех, у кого ещё не загрузилось</summary>
    public IReadOnlyList<string> Waits(string? me) => State == RoomState.Paused ? [.. People.Where(p => !p.Ready && p.Id != me).Select(p => p.Name)] : [];
    /// <summary>Кто пришёл с прошлого состояния комнаты</summary>
    public IReadOnlyList<string> Joined(Room was) => [.. People.Where(p => was.People.All(w => w.Id != p.Id)).Select(p => p.Name)];
}

/// <summary>Разница часов с сервером. Верим самому быстрому ответу: у него меньше всего неизвестного в пути</summary>
public sealed class ServerClock {
    private volatile (double Rtt, double Diff)[] samples = [];
    public bool Known => samples.Length > 0;
    public void Pong(double sent, double now, double got) { if (double.IsFinite(now) && got >= sent) samples = [.. samples.Append((got - sent, now - (sent + got) / 2)).TakeLast(8)]; }
    /// <summary>Который час на сервере</summary>
    public double Now(double local) => local + (samples is { Length: > 0 } s ? s.MinBy(x => x.Rtt).Diff : 0);
    /// <summary>Часы этого компьютера в тех же миллисекундах</summary>
    public static double Local => (Date.UtcNow - Date.UnixEpoch).TotalMilliseconds;
}

/// <summary>
/// Держит видео рядом с комнатой. Расхождение — своё место минус место комнаты: больше нуля — убежали вперёд.
/// Считает в обычном времени: при скорости 2× расхождение вдвое меньше, а скорость и перемотка умножаются на неё
/// </summary>
public sealed class Keeper {
    /// <summary>Больше — перематываем: скоростью догоняли бы дольше десяти секунд</summary>
    public const double FarMs = 250;
    /// <summary>С `startMs` начинаем догонять, на `stopMs` останавливаемся. После перемотки кадру нужно время: сразу мерить и перематывать снова нельзя</summary>
    private const double startMs = 60, stopMs = 20, maxRate = 0.03, settleMs = 500, againMs = 3000;

    /// <summary>Перемотка сама занимает время: сколько прибавлять, чтобы попасть в точку</summary>
    private double lead, seekAt = double.NegativeInfinity;
    /// <summary>`again` — узнали задержку перемотки и один раз поправляемся сразу, не дожидаясь `againMs`</summary>
    private bool learn, chasing, again;

    /// <summary>Seek — на сколько перемотать от места комнаты</summary>
    public readonly record struct Step(double Rate = 1, double? Seek = null);

    public Step Next(double drift, double now) {
        var since = now - seekAt;
        if (since < settleMs) return new(1);
        var far = Math.Abs(drift);
        if (learn) {
            learn = false;
            if (far < 1500) lead = Math.Clamp(lead - drift, 0, 600);
        }
        var fresh = since > againMs;
        if (far > FarMs && (fresh || again)) {
            (again, seekAt, learn, chasing) = (fresh, now, true, false);
            return new(1, lead);
        }
        chasing = far > (chasing ? stopMs : startMs);
        // Вблизи скорость возвращается к обычной плавно, чтобы не проскочить
        return new(chasing ? 1 - Math.Clamp(drift / 3000, -maxRate, maxRate) : 1);
    }
    /// <summary>Только что перемотали сами: человек или комната</summary>
    public void Moved(double now) => (seekAt, learn, chasing, again) = (now, false, false, true);
}

public static class Reconnect {
    /// <summary>Пауза перед новой попыткой связи: 0,5 с, 1, 2… до 8; разброс — чтобы после сбоя не вернулись все разом</summary>
    public static double DelayMs(int n, double? random = null) => Math.Min(8000, 500 * Math.Pow(2, n)) * (0.75 + (random ?? Random.Shared.NextDouble()) / 2);
}

/// <summary>Перемотали мимо нас: пульт, клавиши мультимедиа, окошко «картинки в картинке». Своих перемоток здесь быть не должно</summary>
public sealed class JumpWatch {
    private (double Ms, double At)? last;
    public void Reset() => last = null;
    public bool Jumped(double ms, double now, bool playing, double rate = 1) {
        var before = last;
        last = (ms, now);
        // Долго не смотрели: приложение спало, судить не по чему
        return before is var (was, at) && now - at < 1000 && Math.Abs(ms - was - (playing ? (now - at) * rate : 0)) > 1500;
    }
}

// Сообщения

public abstract record RoomSay {
    public sealed record Play(double Ms) : RoomSay;
    public sealed record Pause(double Ms) : RoomSay;
    public sealed record Seek(double Ms) : RoomSay;
    public sealed record Ready(bool On) : RoomSay;
    public sealed record Episode(string Id) : RoomSay;
    public sealed record Audio(string Id) : RoomSay;
    public sealed record Rate(double Value) : RoomSay;
    public sealed record Chat(string Words) : RoomSay;
    public sealed record React(string Emoji) : RoomSay;
    public sealed record Ping(double T) : RoomSay;
    public sealed record Sticker(string Id, Spot At) : RoomSay;
    public sealed record Gif(Core.Sticker Image, Spot At) : RoomSay;
    /// <summary>Середина, ширина и поворот. Поворота нет — человек не поворачивал</summary>
    public readonly record struct Spot(double X, double Y, double Size, double? Angle = null);

    // Сервер ждёт целые миллисекунды
    private static long Whole(double ms) => (long)Math.Floor(ms + 0.5);
    public JsonObject Json => this switch {
        Play m => Wire.Body(("type", "play"), ("positionMs", Whole(m.Ms))),
        Pause m => Wire.Body(("type", "pause"), ("positionMs", Whole(m.Ms))),
        Seek m => Wire.Body(("type", "seek"), ("positionMs", Whole(m.Ms))),
        Ready m => Wire.Body(("type", "ready"), ("ready", m.On)),
        Episode m => Wire.Body(("type", "episode"), ("episodeId", m.Id)),
        Audio m => Wire.Body(("type", "audio"), ("audioTrackId", m.Id)),
        Rate m => Wire.Body(("type", "rate"), ("rate", m.Value)),
        Chat m => Wire.Body(("type", "chat"), ("text", m.Words)),
        React m => Wire.Body(("type", "react"), ("emoji", m.Emoji)),
        Ping m => Wire.Body(("type", "ping"), ("t", Whole(m.T))),
        Sticker m => Wire.Filled(("type", "sticker"), ("sticker", m.Id), ("x", m.At.X), ("y", m.At.Y), ("size", m.At.Size), ("angle", m.At.Angle)),
        Gif { Image: var i } m => Wire.Filled(("type", "gif"), ("gif", Wire.Filled(("url", i.ImageUrl ?? ""), ("name", i.Name), ("width", i.Width), ("height", i.Height), ("clip", i.ClipUrl), ("voice", i.Voice))), ("x", m.At.X), ("y", m.At.Y), ("size", m.At.Size), ("angle", m.At.Angle)),
        _ => [],
    };
    /// <summary>То, что уходит в сокет</summary>
    public string Text => Json.ToJsonString(Wire.Json);
}

[JsonConverter(typeof(Raw))]
public abstract record RoomHear {
    public sealed record Room(Core.Room Value) : RoomHear;
    public sealed record Pong(double T, ServerTime Now) : RoomHear;
    /// <summary>Новые сообщения, а сразу после подключения — все прежние</summary>
    public sealed record Chat(Lossy<RoomLine> Messages) : RoomHear;
    public sealed record React(string By, string Emoji) : RoomHear;
    public sealed record Sticker(StickerThrow Thrown) : RoomHear;
    /// <summary>Писали слишком часто: текст не отправлен</summary>
    public sealed record Hush(string Text) : RoomHear;
    /// <summary>Сервер новее приложения</summary>
    public sealed record Unknown : RoomHear;

    public sealed class Raw : Reader<RoomHear> {
        protected override RoomHear From(JsonElement o) => o.Must<string>("type") switch {
            "room" => new Room(o.Must<Core.Room>("room")),
            "pong" => new Pong(o.Must<double?>("t")!.Value, o.Must<ServerTime>("now")),
            "chat" => new Chat(o.Must<Lossy<RoomLine>>("messages")),
            "react" => new React(o.Must<string>("by"), o.Must<string>("emoji")),
            "sticker" => new Sticker(o.To<StickerThrow>()),
            "hush" => new Hush(o.Must<string>("text")),
            _ => new Unknown(),
        };
    }
}

// Приглашение

/// <summary>Ссылка та же, что даёт сайт: у кого нет приложения, посмотрит в браузере</summary>
public static partial class Invite {
    public const string Scheme = "dalycinema";
    [GeneratedRegex(@"^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}\z")] private static partial Regex Uuid { get; }

    public static Uri Link(Room room, Uri @base) => new(@base, $"watch/{Uri.EscapeDataString(room.Title.Id)}?room={Uri.EscapeDataString(room.Id)}");

    public abstract record Found {
        public sealed record Room(string Id) : Found;
        public sealed record OtherServer : Found;
    }
    /// <summary>null — это не приглашение. `dalycinema://watch/…?room=…` адреса сервера не несёт: комната — на своём</summary>
    public static Found? Parse(string text, Uri? @base) {
        var s = text.Trim();
        var own = s.StartsWith(Scheme + "://", StringComparison.OrdinalIgnoreCase);
        // Наша ссылка устроена как обычная: разбираем её так же
        if (!Uri.TryCreate(own ? "http" + s[Scheme.Length..] : s, UriKind.Absolute, out var url) || !Api.IsWeb(url)) return null;
        var id = url.Query.TrimStart('?').Split('&').Select(p => p.Split('=', 2)).FirstOrDefault(p => p is ["room", _])?[1];
        if (id == null || !Uuid.IsMatch(id = Uri.UnescapeDataString(id))) return null;
        if (own) return new Found.Room(id);
        if (!url.AbsolutePath.StartsWith("/watch/", StringComparison.Ordinal)) return null;
        // Порт по умолчанию — не порт: http и https одного сервера — один и тот же сервер
        static int Port(Uri u) => u.IsDefaultPort ? 0 : u.Port;
        return @base != null && url.Host == @base.Host && Port(url) == Port(@base) ? new Found.Room(id) : new Found.OtherServer();
    }
}
