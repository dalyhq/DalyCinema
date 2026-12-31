using System.Text.Json.Nodes;

namespace DalyCinema;

/// <summary>Приложение и система — для сообщения о проблеме</summary>
static class About {
    public static string Version => Built.Version + (Built.Build > 0 ? $" ({Built.Build})" : "");
    public static string System => $"Windows {Environment.OSVersion.Version}";
}

/// <summary>Ошибки приложения уходят своему серверу — если это включил администратор и не выключил человек. Сбой ждёт на диске следующего запуска</summary>
sealed class Crashes {
    /// <summary>Столько разных ошибок за запуск: дальше они уже следствие первых</summary>
    private const int Most = 5;
    private static string Kept => Path.Combine(Places.Home, "crash.json");
    private readonly HashSet<string> seen = [];

    /// <summary>Приложение закрывается: второй сбой здесь только спрятал бы первый</summary>
    public void Fall(Exception e) { try { if (Crash.Of(e, About.Version, About.System, true) is { } c) Keep(c); } catch (Exception) { } }
    /// <summary>Ошибку пережили. Звать можно из любого потока</summary>
    public void Hear(Exception e) {
        try {
            if (Crash.Of(e, About.Version, About.System, false) is not { } c) return;
            lock (seen) if (seen.Count >= Most || !seen.Add(c.Key)) return;
            App.Later(() => Tell(c));
        } catch (Exception) { }
    }
    private static void Keep(Crash c) => File.WriteAllText(Kept, c.Body().ToJsonString(Wire.Json));

    private static async void Tell(Crash c) {
        try {
            var app = App.Now.Model;
            if (app?.Me != null) await Post(app, c.Body());
            // Кто вошёл и можно ли отправлять, ещё не знаем. Сбой прошлого запуска важнее
            else if (!File.Exists(Kept)) Keep(c);
        } catch (Exception) { }
    }
    /// <summary>То, что ждало на диске: можно — отправить, нельзя — забыть</summary>
    public async void Send(AppModel app) {
        try {
            if (app.Me == null || !File.Exists(Kept)) return;
            var text = File.ReadAllText(Kept);
            File.Delete(Kept);
            if (JsonNode.Parse(text) is JsonObject body) await Post(app, body);
        } catch (Exception) { }
    }
    private static async Task Post(AppModel app, JsonObject body) {
        if (app is { Api: { } api, Me.Errors: true } && app.Settings?.ShareProblems != false) await api.Call("POST", "/api/errors", body);
    }
}
