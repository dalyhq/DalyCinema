using System.Net;
using System.Net.Http.Headers;
using System.Net.Security;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

namespace DalyCinema.Core;

/// <summary>Что пошло не так, уже словами для человека: `Message` показывают как есть</summary>
public abstract class ApiError(string message) : Exception(message) {
    public sealed class Unauthorized() : ApiError(L("Нужно войти заново"));
    public sealed class Server(int status, string code, string message) : ApiError(message) { public int Status => status; public string Code => code; }
    public sealed class BadResponse() : ApiError(L("Сервер ответил непонятно. Возможно, приложение или сервер пора обновить"));
    public sealed class Offline(string why) : ApiError(why);

    /// <summary>Раздача отвечает, но медленно: скачанное не пропадает, и такой же запрос продолжит ждать</summary>
    public bool IsTorrentSlow => this is Server { Code: "torrent_slow" };
    /// <summary>Плагину нужен аккаунт самого человека</summary>
    public bool IsPluginAccount => this is Server { Code: "plugin_account" or "plugin_login" };
    public bool IsNotFound => this is Server { Status: 404 };
    /// <summary>До сервера не дошло: нет связи или он перезапускается, и отвечает только прокси</summary>
    public bool IsAway => this is Offline or Server { Status: 502 or 503 or 504 };

    /// <summary>Отказ сервера словами самого сервера</summary>
    internal static ApiError Refusal(int status, string path, byte[] data) {
        // Неверный пароль — не отозванный вход: сервер сам скажет, что не так
        if (status == 401 && !path.StartsWith("/api/auth/", StringComparison.Ordinal)) return new Unauthorized();
        Failure.E? e = null;
        try { e = Wire.Read<Failure>(data).Error; } catch (JsonException) { }
        return new Server(status, e?.Code ?? "unknown", e?.Message ?? L("Ошибка сервера (%@)", status));
    }
    internal sealed record Failure(Failure.E Error) { public sealed record E(string Code, string Message); }

    /// <summary>Причина словами. Отмена остаётся отменой</summary>
    internal static Exception Lost(Exception e, CancellationToken asked) => e switch {
        ApiError or DiskError => e,
        OperationCanceledException when asked.IsCancellationRequested => e,
        OperationCanceledException or TimeoutException => new Offline(L("Сервер не отвечает")),
        HttpRequestException { HttpRequestError: HttpRequestError.NameResolutionError } => new Offline(L("Такого адреса нет")),
        HttpRequestException { HttpRequestError: HttpRequestError.SecureConnectionError } => new Offline(L("Не удалось проверить сертификат сервера")),
        HttpRequestException { InnerException: SocketException { SocketErrorCode: SocketError.TimedOut } } => new Offline(L("Сервер не отвечает")),
        HttpRequestException { HttpRequestError: HttpRequestError.ConnectionError } => new Offline(L("Не удалось подключиться к серверу")),
        WebSocketException { InnerException: HttpRequestException inner } => Lost(inner, asked),
        _ => new Offline(L("Не удалось связаться с сервером")),
    };
}

public sealed partial class Api(Uri @base, string? token = null, Features? features = null, HttpClient? http = null) {
    public static HttpClient Client { get; } = Made(DecompressionMethods.All);
    /// <summary>Для больших файлов: сжатие система просила бы сама, а с ним не продолжить с места</summary>
    private static readonly HttpClient plain = Made(DecompressionMethods.None);
    internal HttpClient Files => ReferenceEquals(Http, Client) ? plain : Http;
    private static HttpClient Made(DecompressionMethods packed) => new(new SocketsHttpHandler {
        ConnectTimeout = Quiet, AutomaticDecompression = packed, UseCookies = false, EnableMultipleHttp2Connections = true,
        // Сервер мог переехать: адрес спрашиваем заново
        PooledConnectionLifetime = TimeSpan.FromMinutes(5),
    }) { Timeout = Timeout.InfiniteTimeSpan, DefaultRequestVersion = HttpVersion.Version20, DefaultVersionPolicy = HttpVersionPolicy.RequestVersionOrLower };
    /// <summary>Сколько ждём соединения и сколько терпим тишину посреди ответа</summary>
    private static TimeSpan Quiet => TimeSpan.FromSeconds(20);
    /// <summary>Ответы, которых ждут от чужих серверов и участников раздачи: до минуты с запасом</summary>
    public static TimeSpan Patient => TimeSpan.FromSeconds(75);

    public Uri Base => @base;
    public string? Token => token;
    public Features? Features => features;
    public HttpClient Http { get; } = http ?? Client;

    public Api With(string? token) => new(Base, token, Features, Http);
    public Api With(Features? features) => new(Base, Token, features, Http);

    /// <summary>«cinema.local:8500» → сначала http, «cinema.example.com» → сначала https. Варианты по порядку попыток</summary>
    public static IReadOnlyList<Uri> Candidates(string input) {
        var s = input.Trim().TrimEnd('/');
        if (s.Length == 0) return [];
        static Uri[] Origin(string x) => Uri.TryCreate(x, UriKind.Absolute, out var u) && IsWeb(u) && u.Host.Length > 0 ? [new(u.GetLeftPart(UriPartial.Authority) + "/")] : [];
        if (s.StartsWith("http://", StringComparison.OrdinalIgnoreCase) || s.StartsWith("https://", StringComparison.OrdinalIgnoreCase)) return Origin(s);
        if (s.Contains("://") || s.EndsWith(':')) return [];
        var name = s.Split('/')[0].Split(':')[0];
        var local = !name.Contains('.') || name.EndsWith(".local", StringComparison.Ordinal) || name.All(c => char.IsAsciiDigit(c) || c == '.');
        string[] ways = local ? ["http://", "https://"] : ["https://", "http://"];
        return [.. ways.SelectMany(w => Origin(w + s))];
    }
    internal static bool IsWeb(Uri u) => u.Scheme == Uri.UriSchemeHttp || u.Scheme == Uri.UriSchemeHttps;

    /// <summary>Адрес из ответа сервера: относительный путь или полный URL</summary>
    public Uri? Resolve(string path) => Uri.TryCreate(Base, path, out var u) && IsWeb(u) ? u : null;
    internal static Uri With(Uri u, IEnumerable<(string, object?)> query) {
        var q = new StringBuilder(u.Query);
        foreach (var (k, v) in query) if (v != null) q.Append(q.Length > 0 ? '&' : '?').Append(Uri.EscapeDataString(k)).Append('=').Append(Uri.EscapeDataString(Wire.Element(v)!.ToString()));
        return new UriBuilder(u) { Query = q.ToString() }.Uri;
    }

    /// <summary>Картинка не уже `width` точек экрана. Размер умеют выбирать свой сервер и TMDB; остальное — как есть</summary>
    public string? Image(string? path, int width) {
        if (path == null || Resolve(path) is not { } url) return null;
        // `q` меняется вместе со сжатием на сервере: адрес с прежним хранится год
        if (path.StartsWith("/api/images/", StringComparison.Ordinal)) return With(url, [("w", width), ("q", 2)]).AbsoluteUri;
        if (Tmdb.Match(path) is not { Success: true } m) return url.AbsoluteUri;
        int[] sizes = [342, 500, 780, 1280];
        return m.Groups[1].Value + (sizes.FirstOrDefault(w => w >= width) is var w and > 0 ? $"w{w}" : "original") + m.Groups[2].Value;
    }
    [GeneratedRegex(@"^(https://image\.tmdb\.org/t/p/)(?:w(?:342|500|780|1280)|original)(/.+\.jpg)\z")] private static partial Regex Tmdb { get; }
    /// <summary>Значок плагина. SVG рисует сервер</summary>
    public string? Icon(string? path) => path == null || Resolve(path) is not { } u ? null : (path.StartsWith("/api/", StringComparison.Ordinal) ? With(u, [("png", 192)]) : u).AbsoluteUri;

    // Вопросы и ответы. Виды ответов перечислены в WireContext: новый добавляют туда же

    public async Task<T> Get<T>(string path, (string, object?)[]? query = null, TimeSpan? timeout = null, CancellationToken ct = default) => Decode<T>(await Raw("GET", path, query, timeout: timeout, ct: ct).ConfigureAwait(false));
    /// <summary>То же, когда сервер вправе ответить `null`</summary>
    public async Task<T?> Find<T>(string path, (string, object?)[]? query = null, CancellationToken ct = default) where T : class {
        var data = await Raw("GET", path, query, ct: ct).ConfigureAwait(false);
        try { return Wire.ReadOrNull<T>(data); } catch (JsonException) { throw new ApiError.BadResponse(); }
    }
    public async Task<T> Send<T>(string method, string path, JsonNode? body = null, TimeSpan? timeout = null, CancellationToken ct = default) => Decode<T>(await Raw(method, path, body: body, timeout: timeout, ct: ct).ConfigureAwait(false));
    public Task Call(string method, string path, JsonNode? body = null, CancellationToken ct = default) => Raw(method, path, body: body, ct: ct);
    /// <summary>Файл с сервера: картинка или звук за входом</summary>
    public Task<byte[]> Data(string path, CancellationToken ct = default) => Raw("GET", path, ct: ct);
    public async Task<T> Upload<T>(string path, byte[] file, (string, object?)[]? query = null, CancellationToken ct = default) => Decode<T>(await Raw("POST", path, query, file: file, timeout: Patient, ct: ct).ConfigureAwait(false));

    /// <summary>Первый вопрос серверу. Соединение изредка зависает, хотя сервер жив: ждём недолго и спрашиваем ещё раз</summary>
    public async Task<T> First<T>(string path, CancellationToken ct = default) {
        try { return await Get<T>(path, timeout: TimeSpan.FromSeconds(6), ct: ct).ConfigureAwait(false); } catch (ApiError.Offline) { }
        await Task.Delay(400, ct).ConfigureAwait(false);
        return await Get<T>(path, ct: ct).ConfigureAwait(false);
    }
    public static T Decode<T>(byte[] data) { try { return Wire.Read<T>(data); } catch (JsonException) { throw new ApiError.BadResponse(); } }

    /// <summary>Чужому адресу вход не показываем</summary>
    private bool IsOwn(Uri u) => u.Host.Equals(Base.Host, StringComparison.OrdinalIgnoreCase) && u.Port == Base.Port;
    public HttpRequestMessage Request(string method, string path, (string, object?)[]? query = null, HttpContent? body = null) {
        var url = With(Resolve(path) ?? throw new ApiError.BadResponse(), query ?? []);
        var r = new HttpRequestMessage(new(method), url) { Version = Http.DefaultRequestVersion, VersionPolicy = Http.DefaultVersionPolicy, Content = body ?? (method is "GET" or "HEAD" ? null : new ByteArrayContent([])) };
        r.Headers.Accept.Add(new("application/json"));
        r.Headers.AcceptLanguage.Add(new(Lang.Code));
        if (Token != null && IsOwn(url)) r.Headers.Authorization = new("Bearer", Token);
        return r;
    }

    public async Task<byte[]> Raw(string method, string path, (string, object?)[]? query = null, JsonNode? body = null, byte[]? file = null, TimeSpan? timeout = null, CancellationToken ct = default) {
        using var r = Request(method, path, query, body != null ? new StringContent(body.ToJsonString(Wire.Json), Encoding.UTF8, "application/json") : file != null ? new ByteArrayContent(file) { Headers = { ContentType = new("application/octet-stream") } } : null);
        using var watch = CancellationTokenSource.CreateLinkedTokenSource(ct);
        watch.CancelAfter(timeout ?? Quiet);
        try {
            using var a = await Http.SendAsync(r, HttpCompletionOption.ResponseHeadersRead, watch.Token).ConfigureAwait(false);
            using var from = await a.Content.ReadAsStreamAsync(watch.Token).ConfigureAwait(false);
            using var to = new MemoryStream();
            var part = new byte[1 << 16];
            // Свой срок — на весь ответ; без него терпим любой длинный, лишь бы шёл
            for (int n; (n = await from.ReadAsync(part, watch.Token).ConfigureAwait(false)) > 0; to.Write(part, 0, n)) if (timeout == null) watch.CancelAfter(Quiet);
            var data = to.ToArray();
            if (a.IsSuccessStatusCode) return data;
            Steps.Api(method, path, (int)a.StatusCode);
            throw ApiError.Refusal((int)a.StatusCode, path, data);
        } catch (Exception e) when (e is not ApiError) {
            var why = ApiError.Lost(e, ct);
            // Отменили сами — это не отказ
            if (why is ApiError) Steps.Api(method, path, 0);
            throw why;
        }
    }

    /// <summary>Живой ответ (SSE): имя события и его JSON. Перестали слушать — сервер бросает работу</summary>
    public async IAsyncEnumerable<(string Name, string Data)> Events(string path, (string, object?)[]? query = null, [EnumeratorCancellation] CancellationToken ct = default) {
        using var r = Request("GET", path, query);
        r.Headers.Accept.Clear();
        r.Headers.Accept.Add(new MediaTypeWithQualityHeaderValue("text/event-stream"));
        using var watch = CancellationTokenSource.CreateLinkedTokenSource(ct);
        async Task<T> Patiently<T>(Func<CancellationToken, Task<T>> work) {
            watch.CancelAfter(Patient);
            try { return await work(watch.Token).ConfigureAwait(false); } catch (Exception e) { throw ApiError.Lost(e, ct); }
        }
        using var a = await Patiently(t => Http.SendAsync(r, HttpCompletionOption.ResponseHeadersRead, t)).ConfigureAwait(false);
        // Сервер постарше отвечает на незнакомый адрес страницей сайта
        if (a.StatusCode != HttpStatusCode.OK || a.Content.Headers.ContentType?.MediaType != "text/event-stream") throw new ApiError.BadResponse();
        using var lines = new StreamReader(await Patiently(a.Content.ReadAsStreamAsync).ConfigureAwait(false), Encoding.UTF8);
        var name = "";
        while (await Patiently(t => lines.ReadLineAsync(t).AsTask()).ConfigureAwait(false) is { } line) {
            if (line.StartsWith("event:", StringComparison.Ordinal)) name = line[6..].Trim();
            if (line.StartsWith("data:", StringComparison.Ordinal)) yield return (name, line[5..].Trim());
        }
    }

    /// <summary>Связь с комнатой или чатом: `await using var s = await api.OpenSocket(…)`, дальше `s.Messages()` и `s.Send(…)`</summary>
    public async Task<Socket> OpenSocket(string path, CancellationToken ct = default) {
        var url = Resolve(path) ?? throw new ApiError.BadResponse();
        var ws = new ClientWebSocket();
        // Собеседник, пропавший без прощания, сам не отзовётся
        ws.Options.KeepAliveInterval = ws.Options.KeepAliveTimeout = Quiet;
        ws.Options.CollectHttpResponseDetails = true;
        ws.Options.SetRequestHeader("Accept-Language", Lang.Code);
        if (Token != null && IsOwn(url)) ws.Options.SetRequestHeader("Authorization", $"Bearer {Token}");
        using var watch = CancellationTokenSource.CreateLinkedTokenSource(ct);
        watch.CancelAfter(Quiet);
        try { await ws.ConnectAsync(new UriBuilder(url) { Scheme = url.Scheme == Uri.UriSchemeHttps ? "wss" : "ws" }.Uri, watch.Token).ConfigureAwait(false); } catch (Exception e) {
            var status = (int)ws.HttpStatusCode;
            ws.Dispose();
            throw status is 0 or 101 ? ApiError.Lost(e, ct) : new ApiError.Server(status, "socket", L("Ошибка сервера (%@)", status));
        }
        return new(ws);
    }
}

/// <summary>Двусторонняя связь: сообщения приходят потоком, пока не закроют</summary>
public sealed class Socket : IAsyncDisposable {
    private readonly ClientWebSocket ws;
    private readonly CancellationTokenSource over = new();
    /// <summary>Отправлять можно только по одному</summary>
    private readonly System.Threading.Channels.Channel<string> queue = System.Threading.Channels.Channel.CreateUnbounded<string>(new() { SingleReader = true });
    private readonly Task sending;
    internal Socket(ClientWebSocket ws) { this.ws = ws; sending = Pump(); }

    private async Task Pump() {
        try {
            await foreach (var text in queue.Reader.ReadAllAsync(over.Token).ConfigureAwait(false)) await ws.SendAsync(Encoding.UTF8.GetBytes(text), WebSocketMessageType.Text, true, over.Token).ConfigureAwait(false);
        } catch (Exception e) when (e is OperationCanceledException or WebSocketException or ObjectDisposedException or IOException) { queue.Writer.TryComplete(); }
    }
    /// <summary>false — связи уже нет</summary>
    public bool Send(string text) => ws.State == WebSocketState.Open && queue.Writer.TryWrite(text);

    /// <summary>Кончается, когда связь закрыли; обрыв — ApiError.Offline</summary>
    public async IAsyncEnumerable<string> Messages([EnumeratorCancellation] CancellationToken ct = default) {
        using var both = CancellationTokenSource.CreateLinkedTokenSource(ct, over.Token);
        var part = new byte[1 << 14];
        using var whole = new MemoryStream();
        while (true) {
            ValueWebSocketReceiveResult r;
            try { r = await ws.ReceiveAsync(part.AsMemory(), both.Token).ConfigureAwait(false); } catch (Exception e) {
                if (over.IsCancellationRequested && !ct.IsCancellationRequested) yield break;
                throw ApiError.Lost(e, ct);
            }
            if (r.MessageType == WebSocketMessageType.Close) yield break;
            whole.Write(part, 0, r.Count);
            if (!r.EndOfMessage) continue;
            var text = r.MessageType == WebSocketMessageType.Text ? Encoding.UTF8.GetString(whole.GetBuffer(), 0, (int)whole.Length) : null;
            whole.SetLength(0);
            if (text != null) yield return text;
        }
    }
    public async ValueTask DisposeAsync() {
        queue.Writer.TryComplete();
        using var soon = new CancellationTokenSource(TimeSpan.FromSeconds(1));
        try {
            // Сказанное напоследок уходит, но держать закрытие оно не должно
            await sending.WaitAsync(soon.Token).ConfigureAwait(false);
            if (ws.State is WebSocketState.Open or WebSocketState.CloseReceived) await ws.CloseOutputAsync(WebSocketCloseStatus.NormalClosure, null, soon.Token).ConfigureAwait(false);
        } catch (Exception e) when (e is OperationCanceledException or WebSocketException or IOException) { }
        await over.CancelAsync().ConfigureAwait(false);
        ws.Dispose();
    }
}
