using System.Globalization;
using System.Text.RegularExpressions;

namespace DalyCinema.Core;

/// <summary>Ссылка `dalycinema://…` на место в приложении: из DalyHub, откуда угодно. Приглашение в комнату разбирает `Invite`. Формат один на все платформы: docs/app-links.md</summary>
public abstract partial record AppLink {
    public sealed record Title(string Id) : AppLink;
    /// <summary>`At` — с какого места, мс; null — с того, что помнит сервер</summary>
    public sealed record Play(string Id, string? Episode = null, int? At = null) : AppLink;

    // Ссылку может прислать кто угодно, а части уходят в адреса сервера
    [GeneratedRegex(@"^[A-Za-z0-9_-]+\z")] private static partial Regex Plain { get; }

    // Наша ссылка устроена как обычная: разбираем её так же
    private static Uri? Read(string link) => link.StartsWith(Invite.Scheme + "://", StringComparison.OrdinalIgnoreCase) && Uri.TryCreate("http" + link[Invite.Scheme.Length..], UriKind.Absolute, out var u) ? u : null;
    private static string? Value(Uri u, string name) => u.Query.TrimStart('?').Split('&').Select(p => p.Split('=', 2)).FirstOrDefault(p => p.Length == 2 && p[0] == name) is [_, var v] ? Uri.UnescapeDataString(v) : null;

    public static AppLink? Parse(string link) {
        if (Read(link) is not { } u || u.AbsolutePath.Split('/', StringSplitOptions.RemoveEmptyEntries) is not [var id] || !Plain.IsMatch(id)) return null;
        switch (u.Host) {
            case "title": return new Title(id);
            case "play":
                var episode = Value(u, "episode");
                if (episode != null && !Plain.IsMatch(episode)) return null;
                // Место бессмысленное — играем с того, что помнит сервер
                return new Play(id, episode, int.TryParse(Value(u, "t"), NumberStyles.None, CultureInfo.InvariantCulture, out var t) && t < 1_000_000 ? t * 1000 : null);
            default: return null;
        }
    }
    /// <summary>Ссылка названа для другого адреса. Это ещё не чужой сервер: дома к своему ходят и по домашнему адресу</summary>
    public static bool Elsewhere(string link, Uri? @base) {
        if (Read(link) is not { } u || Value(u, "server") is not { } server) return false;
        // Порт по умолчанию — не порт: http и https одного сервера — один и тот же сервер
        static (string, int) Place(Uri x) => (x.Host, x.IsDefaultPort ? 0 : x.Port);
        return @base == null || !Uri.TryCreate(server, UriKind.Absolute, out var s) || !Api.IsWeb(s) || Place(s) != Place(@base);
    }
}
