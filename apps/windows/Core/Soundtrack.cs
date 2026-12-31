namespace DalyCinema.Core;

/// <summary>Саундтрек тайтла, найденный в DalyWave. Контракт — apps/web/app/api/types.ts</summary>
public sealed record Soundtrack(
    string Id,
    string Title,
    // Плейлист, а не альбом
    bool Playlist = false,
    string? Artist = null,
    int? Year = null,
    int? TrackCount = null,
    string? AppUrl = null,
    string? WebUrl = null) {
    /// <summary>Ответ GET /api/titles/{id}/soundtrack: без DalyHub и без найденного альбома внутри пусто</summary>
    public sealed record Answer(Soundtrack? Soundtrack = null);

    // Адреса собрал другой сервер: открываем только приложение DalyWave и обычную страницу
    public Uri? App => Link(AppUrl, "dalywave");
    public Uri? Web => Link(WebUrl, "https", "http");
    private static Uri? Link(string? s, params string[] schemes) => Uri.TryCreate(s, UriKind.Absolute, out var u) && schemes.Contains(u.Scheme) && u.Host.Length > 0 ? u : null;

    /// <summary>Какой альбом откроется</summary>
    public string Name => Format.Join(" — ", Title, Artist)!;
}
