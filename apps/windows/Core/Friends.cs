namespace DalyCinema.Core;

// Друзья: контракт — apps/web/app/api/types.ts.

/// <summary>Приглашения и люди, которых на этом сервере нет</summary>
public sealed record FriendBrief(string Id, string Name, Date Since, string? AvatarUrl = null);

public sealed record Friend(
    string Id,
    string Name,
    string? AvatarUrl = null,
    // Открыт ли ему этот сервер
    bool Here = false,
    // Дальше — пусто, если человек это скрыл
    bool Online = false,
    Date? LastSeenAt = null,
    FriendWatching? Watching = null) {
    /// <summary>Что друг делает сейчас</summary>
    public string? Status => !Here ? L("Кинотеатр сейчас не\u00A0открыт")
        : Watching is { } w ? $"{(w.RoomId == null ? L("Смотрит") : L("Смотрит в\u00A0комнате"))}: {Format.Join(" · ", w.Title.Title, w.Episode)}"
        : Online ? L("В\u00A0сети") : LastSeenAt is { } at ? L("В\u00A0сети %@", Format.Ago(at)) : null;
}
/// <summary>RoomId — смотрит в комнате, куда можно войти</summary>
public sealed record FriendWatching(TitleCard Title, string? Episode = null, string? RoomId = null);

/// <summary>Общий ли список с провайдером входа</summary>
public enum SharedFriends { On, Login, Down, Off }

public sealed record FriendList(
    SharedFriends Shared = SharedFriends.Off,
    string? Provider = null,
    // Личная ссылка «добавить в друзья»
    string? Link = null,
    Lossy<Friend> Friends = default,
    Lossy<FriendBrief> Away = default,
    Lossy<FriendBrief> Incoming = default,
    Lossy<FriendBrief> Outgoing = default) {
    public bool IsEmpty => Friends.Count + Away.Count + Incoming.Count + Outgoing.Count == 0;
    /// <summary>Сначала те, кто смотрит, потом кто в сети</summary>
    public IReadOnlyList<Friend> Sorted => [.. Friends.OrderBy(f => f.Watching != null ? 0 : f.Online ? 1 : 2)];
}

public enum FriendRelation { None, Friend, Incoming, Outgoing }
public sealed record FoundPerson(string Id, string Name, FriendRelation Relation, string? AvatarUrl = null);
public sealed record FriendAnswer(FriendRelation Relation);
/// <summary>Open: false — человек скрыл, что смотрит</summary>
public sealed record FriendPage(Friend Friend, bool Open = false, Lossy<TitleCard> Recent = default, Lossy<TitleCard> Loved = default);

public enum FriendState { Watched, Watching, Planned }
/// <summary>Кто из друзей смотрел тайтл</summary>
public sealed record TitleFriend(
    string Id,
    string Name,
    FriendState State,
    int Liked,
    string? AvatarUrl = null,
    TitleFriend.Place? Last = null,
    // 1…10, если друг оценил
    int? Score = null) {
    public sealed record Place(int Season, int Number);

    public string Status => State switch {
        FriendState.Watching => Last == null ? L("смотрит") : L("остановка на\u00A0S%@E%@", Last.Season, Last.Number),
        FriendState.Planned => L("в\u00A0списке"),
        _ => L("просмотрено"),
    };
    /// <summary>Коротко: лица рядом уже есть</summary>
    public static string Brief(IReadOnlyList<TitleFriend> list) => list switch {
        [] => "",
        [var a] => a.Name,
        [var a, var b] => L("%@ и\u00A0%@", a.Name, b.Name),
        [var a, ..] => L("%@ и\u00A0ещё %@", a.Name, list.Count - 1),
    };
    /// <summary>Одна тихая строка на странице тайтла. Отложившие на потом — ещё не зрители</summary>
    public static string Line(IReadOnlyList<TitleFriend> list) => list.Where(f => f.State != FriendState.Planned).ToArray() switch {
        [] => L("В\u00A0списке на\u00A0потом: %@", string.Join(", ", list.Take(3).Select(f => f.Name))),
        [var a] => $"{a.Name}: {a.Status}",
        [var a, var b] => L("Среди зрителей %@ и\u00A0%@", a.Name, b.Name),
        [var a, var b, .. var rest] => L("Среди зрителей %@, %@ и\u00A0ещё %@", a.Name, b.Name, rest.Length),
    };
}

// Чат комнаты

/// <summary>Сообщение: нигде не хранится, вошедший видит последние сто</summary>
public sealed record RoomLine(string Id, string By, string Name, string Text, Date At, string? AvatarUrl = null) {
    /// <summary>Чем отвечают на сцену; другого сервер не передаст</summary>
    public static readonly IReadOnlyList<string> Faces = ["😂", "😮", "😢", "❤️", "🔥", "👏"];
    public const int MaxText = 500;
    /// <summary>После обрыва связи разговор приходит целиком: повторы пропускаем</summary>
    public static Lossy<RoomLine> Adding(IReadOnlyList<RoomLine> more, Lossy<RoomLine> to) {
        var known = to.Select(l => l.Id).ToHashSet();
        var fresh = more.Where(l => !known.Contains(l.Id)).ToList();
        return fresh.Count == 0 ? to : to.Concat(fresh).OrderBy(l => l.Id, StringComparer.Ordinal).TakeLast(200).ToLossy();
    }
    /// <summary>Подряд от одного человека — имя один раз</summary>
    public static bool Starts(IReadOnlyList<RoomLine> list, int n) => n == 0 || list[n].By != list[n - 1].By || (list[n].At - list[n - 1].At).TotalSeconds >= 301;
}
