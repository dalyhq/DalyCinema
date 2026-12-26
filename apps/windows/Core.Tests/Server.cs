using System.Collections.Concurrent;
using System.Net;
using System.Net.WebSockets;
using System.Text;

namespace DalyCinema.Core.Tests;

/// <summary>Настоящий HTTP-сервер на этом же компьютере: отвечает тем, что скажет проверка</summary>
internal sealed class Server : IDisposable {
    private readonly HttpListener listener = new();
    private readonly Func<HttpListenerContext, Task> answer;
    public Uri Base { get; }
    /// <summary>Что спрашивали, по порядку: «GET /api/me»</summary>
    public ConcurrentQueue<string> Asked { get; } = new();

    public Server(Func<HttpListenerContext, Task> answer) {
        this.answer = answer;
        using (var free = new System.Net.Sockets.TcpListener(IPAddress.Loopback, 0)) { free.Start(); Base = new($"http://127.0.0.1:{((IPEndPoint)free.LocalEndpoint).Port}/"); }
        listener.Prefixes.Add(Base.AbsoluteUri);
        listener.Start();
        _ = Serve();
    }
    private async Task Serve() {
        while (listener.IsListening) {
            HttpListenerContext x;
            try { x = await listener.GetContextAsync(); } catch (Exception) { return; }
            Asked.Enqueue($"{x.Request.HttpMethod} {x.Request.RawUrl}");
            // Та сторона может уйти посреди ответа: её и проверяем
            _ = Task.Run(async () => { try { await answer(x); } catch (Exception) { } });
        }
    }
    public void Dispose() => listener.Close();
}

internal static class Answers {
    public static Task Json(this HttpListenerContext x, string json, int status = 200, string type = "application/json") {
        var b = Encoding.UTF8.GetBytes(json);
        (x.Response.StatusCode, x.Response.ContentType, x.Response.ContentLength64) = (status, type, b.Length);
        x.Response.OutputStream.Write(b);
        x.Response.Close();
        return Task.CompletedTask;
    }
    /// <summary>Бросить трубку посреди ответа</summary>
    public static Task Drop(this HttpListenerContext x) { x.Response.ContentLength64 = 100; x.Response.OutputStream.Write("{"u8); x.Response.Abort(); return Task.CompletedTask; }
    public static string Path(this HttpListenerContext x) => x.Request.Url!.AbsolutePath;
    public static async Task Say(this WebSocket ws, string text) => await ws.SendAsync(Encoding.UTF8.GetBytes(text), WebSocketMessageType.Text, true, CancellationToken.None);
    public static async Task<string?> Hear(this WebSocket ws) {
        var b = new byte[4096];
        var r = await ws.ReceiveAsync(b, CancellationToken.None);
        return r.MessageType == WebSocketMessageType.Close ? null : Encoding.UTF8.GetString(b, 0, r.Count);
    }
}
