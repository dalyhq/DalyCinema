using System.Text;
using System.Text.Json;

namespace DalyCinema.Core;

// Договор с помощником `dalycinema-agent run --stdio`: строка настроек на вход, строки JSON на выход. Та сторона — crates/agent/src.

/// <summary>Токен уходит только в stdin помощника: ни в журнал, ни в командную строку</summary>
public sealed record AgentConfig(string Server, string Token, bool HomeNetwork, bool ThisComputer, string Name) {
    public byte[] Line() => [.. Wire.Write(this), (byte)'\n'];
    public static readonly byte[] Stop = "{\"type\":\"stop\"}\n"u8.ToArray();

    /// <summary>Токен по открытой сети не отправляем; сервер на этом же компьютере — можно</summary>
    public static bool Secure(Uri server) => server.Scheme == Uri.UriSchemeHttps || server.Host.ToLowerInvariant() is "localhost" or "127.0.0.1" or "::1" or "[::1]";
    public override string ToString() => $"{nameof(AgentConfig)} {Server}";
}

public enum AgentReason { BadToken, Replaced, Insecure, Unreachable, OldAgent, OldServer, Unknown }

public abstract record AgentEvent {
    public enum Link { Connecting, Online, Offline, Refused }
    public sealed record State(Link Now, AgentReason? Reason = null) : AgentEvent;
    /// <summary>Источник сходил на сайт. Адресов страниц помощник не сообщает</summary>
    public sealed record Request(string Source, string Host, bool Ok) : AgentEvent;

    /// <summary>Незнакомое пропускаем: помощник может быть новее приложения</summary>
    public static AgentEvent? Of(string line) {
        try {
            using var d = JsonDocument.Parse(line);
            if (d.RootElement is not { ValueKind: JsonValueKind.Object } o) return null;
            string? Text(string k) => o.Soft<string>(k);
            return Text("type") switch {
                "state" => Text("state") switch { "connecting" => Link.Connecting, "online" => Link.Online, "offline" => Link.Offline, "refused" => Link.Refused, _ => (Link?)null } is { } now ? new State(now, Why(Text("reason"))) : null,
                "request" => Text("source") is { } source && Text("host") is { } host && o.Soft<bool?>("ok") is { } ok ? new Request(source, host, ok) : null,
                _ => null,
            };
        } catch (JsonException) { return null; }
    }
    private static AgentReason? Why(string? s) => s switch {
        null => null,
        "bad_token" => AgentReason.BadToken,
        "replaced" => AgentReason.Replaced,
        "insecure" => AgentReason.Insecure,
        "unreachable" => AgentReason.Unreachable,
        "old_agent" => AgentReason.OldAgent,
        "old_server" => AgentReason.OldServer,
        _ => AgentReason.Unknown,
    };
}

/// <summary>Режет поток на строки. Бесконечную строку выбрасывает, а не копит в памяти</summary>
public sealed class LineCutter {
    public const int Limit = 64 * 1024;
    private readonly List<byte> rest = [];
    private bool skipping;

    public IReadOnlyList<string> Add(ReadOnlySpan<byte> data) {
        var o = new List<string>();
        foreach (var b in data) {
            if (b == '\n') {
                if (!skipping && rest.Count > 0) o.Add(Encoding.UTF8.GetString([.. rest]));
                rest.Clear();
                skipping = false;
            } else if (!skipping) {
                rest.Add(b);
                if (rest.Count > Limit) { rest.Clear(); skipping = true; }
            }
        }
        return o;
    }
}

public abstract record AgentStatus {
    public sealed record Off : AgentStatus;
    public sealed record Paused : AgentStatus;
    public sealed record Connecting : AgentStatus;
    public sealed record Online : AgentStatus;
    public sealed record Offline(AgentReason? Reason) : AgentStatus;
    public sealed record Refused(AgentReason Reason) : AgentStatus;

    /// <summary>Нужен человек. Место занял другой агент — не беда: этот вернётся сам, чинить здесь нечего</summary>
    public bool IsTrouble => this is Refused { Reason: not AgentReason.Replaced };
    /// <summary>Само не пройдёт. В остальных случаях помощник раз в минуту пробует снова: место освободится, сервер обновят</summary>
    public bool IsFinal => this is Refused { Reason: AgentReason.BadToken or AgentReason.Insecure or AgentReason.OldAgent };

    /// <summary>Что показать после новости помощника. Он пробует снова и после отказа: отказ виден, пока не ответят иначе</summary>
    public AgentStatus After(AgentEvent e) => this is Off or Paused || e is not AgentEvent.State s ? this : s.Now switch {
        AgentEvent.Link.Connecting => this is Refused ? this : new Connecting(),
        AgentEvent.Link.Online => new Online(),
        AgentEvent.Link.Offline => new Offline(s.Reason),
        _ => new Refused(s.Reason ?? AgentReason.Unknown),
    };
}

// Ответы сервера

/// <summary>GET /api/admin/agent</summary>
public sealed record AgentInfo(
    AgentInfo.Pass? Token = null,
    bool Online = false,
    string? Host = null,
    string? Version = null,
    string? Os = null,
    bool HomeNetwork = false,
    bool ThisComputer = false,
    Date? Since = null,
    int? TookMs = null) {
    public sealed record Pass(string Id, Date CreatedAt, Date? LastSeenAt = null);
}
/// <summary>Свой токен агента: Id отличает его от выданного другому компьютеру</summary>
public sealed record AgentToken(string Id, string Token) { public override string ToString() => $"{nameof(AgentToken)} {Id}"; }
/// <summary>Источник или плагин из админки. Из плагина — Kind: plugin</summary>
public sealed record AgentSource(string Id, string Name, string? Kind = null, bool? ViaAgent = null);

/// <summary>Общий — за всех, у кого нет своего, его ставит администратор. Личный — только за хозяина входа</summary>
public enum AgentKind { Shared, Own }

public static class AgentText {
    public static string Title(AgentKind k) => k == AgentKind.Own ? L("Мой компьютер") : L("Общий агент");
    public static string Use => L("Работать на\u00A0этом компьютере");
    public static string About(AgentKind k) => k == AgentKind.Own
        ? L("Плагины откроют сайты с\u00A0адреса этого компьютера. Через него идут только ваши запросы, видео\u00A0— нет.")
        : L("Выбранные источники и\u00A0плагины ходят через этот компьютер за\u00A0всех, у\u00A0кого нет своего. Видео и\u00A0раздачи качает сам сервер.");
    public static string Missing => L("В\u00A0этой сборке приложения нет агента.");

    public static string Status(AgentStatus s) => s switch {
        AgentStatus.Paused => L("Приостановлен"),
        AgentStatus.Connecting => L("Соединяется"),
        AgentStatus.Online => L("На\u00A0связи"),
        AgentStatus.Offline => L("Не\u00A0на\u00A0связи"),
        AgentStatus.Refused { Reason: AgentReason.Replaced } => L("На\u00A0другом компьютере"),
        AgentStatus.Refused => L("Не\u00A0подключён"),
        _ => L("Выключен"),
    };
    /// <summary>Что случилось и что с этим делать. `host` — какой компьютер работает сейчас</summary>
    public static string? Why(AgentStatus s, string? host = null, bool own = false) => s switch {
        AgentStatus.Offline => L("Сервер не\u00A0отвечает. Агент подключится сам, когда он вернётся."),
        AgentStatus.Refused r => r.Reason switch {
            AgentReason.Replaced => (host == null ? "" : L("Сейчас работает «%@».", host) + " ") + L("Этот компьютер подключится сам, когда место освободится."),
            AgentReason.BadToken => own ? L("Этот компьютер отключили на\u00A0сайте или забрали доступ.") : L("Доступ отозвали на\u00A0сайте или выдали другому компьютеру."),
            AgentReason.Insecure => Insecure,
            AgentReason.OldAgent => L("Сервер новее приложения. Обновите DalyCinema на\u00A0этом компьютере."),
            AgentReason.OldServer => OldServer,
            _ => L("Сервер не\u00A0принял агента."),
        },
        _ => null,
    };
    public static string Insecure => L("Агенту нужен адрес сервера с\u00A0https: по\u00A0http токен ушёл бы по\u00A0сети открытым. Исключение — сервер на\u00A0этом же компьютере.");
    public static string OldServer => L("Сервер ещё не\u00A0умеет работать с\u00A0агентом. Обновите его.");

    public static string Connect => L("Подключить этот компьютер");
    public static string Other(string? host) => host == null ? L("Агент уже настроен на\u00A0другом компьютере") : L("Агент уже работает на\u00A0компьютере «%@»", host);
    public static string OtherNote => L("Он бывает только один: тот компьютер отключится.");

    public static string Through => L("Ходят через этот компьютер");
    public static string Nobody => L("Пока никто. Отметьте источники и\u00A0плагины на\u00A0сайте.");
    public static string Site => L("Открыть источники на\u00A0сайте");
    public static string Failed => L("не\u00A0ответил");

    public static string Access => L("Разрешения");
    public static string Home => L("Домашняя сеть");
    public static string Computer => L("Этот компьютер");
    public static string AccessNote => L("Нужны, только если сам источник стоит у\u00A0вас дома или на\u00A0этом компьютере. Плагину её нужно открыть ещё и\u00A0на\u00A0сайте.");
}
