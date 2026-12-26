using System.Reflection;
using System.Text.Json;
using Windows.Security.Credentials;

namespace DalyCinema;

/// <summary>Где на диске лежит своё. Удаляется вместе с приложением</summary>
static class Places {
    private static readonly string? asked = Environment.GetEnvironmentVariable("DALYCINEMA_HOME") is { Length: > 0 } h ? h : null;
    /// <summary>Проверка или разработчик: своя папка, свои токены и свой экземпляр рядом с настоящим. В записи Windows такое приложение не лезет</summary>
    public static bool Apart { get; } = asked != null || Environment.GetCommandLineArgs().Any(a => a is "--steps" or "--server");
    public static string Home { get; } = Made(asked ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "DalyCinema", Apart ? "checks" : ""));
    /// <summary>Имя экземпляра: по нему второй запуск находит первый, под ним лежат токены</summary>
    public static string Name { get; } = Apart ? "DalyCinema-" + Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(Path.GetFullPath(Home).ToLowerInvariant())))[..8] : "DalyCinema";
    public static string Cache { get; } = Made(Path.Combine(Home, "cache"));
    private static string Made(string dir) { Directory.CreateDirectory(dir); return dir; }
}

/// <summary>Что вшито при сборке: `dotnet publish -p:Version=1.1 -p:Build=202612241830 -p:Demo=https://…`</summary>
static class Built {
    private static readonly Assembly me = typeof(Built).Assembly;
    private static string Meta(string key) => me.GetCustomAttributes<AssemblyMetadataAttribute>().FirstOrDefault(a => a.Key == key)?.Value ?? "";
    public static string Version { get; } = me.GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion ?? "";
    /// <summary>Номер сборки — дата и время; 0 — собрано у разработчика</summary>
    public static long Build { get; } = long.TryParse(Meta("Build"), out var n) ? n : 0;
    /// <summary>Демо-сервер для экрана подключения; пусто — кнопки «Попробовать демо» нет</summary>
    public static string Demo { get; } = Meta("Demo");
}

/// <summary>Мелочи, которые помнит само приложение: адрес сервера, громкость, размер окна. Секретов здесь нет — они в Vault</summary>
sealed class Prefs {
    private readonly string file = Path.Combine(Places.Home, "prefs.json");
    private readonly Dictionary<string, string> all = [];
    public Prefs() {
        try { foreach (var (k, v) in JsonSerializer.Deserialize<Dictionary<string, string>>(File.ReadAllText(file)) ?? []) all[k] = v; } catch (Exception e) when (e is IOException or JsonException or UnauthorizedAccessException) { }
    }
    /// <summary>null убирает запись</summary>
    public string? this[string key] {
        get => all.GetValueOrDefault(key);
        set {
            if (all.GetValueOrDefault(key) == value) return;
            if (value == null) all.Remove(key); else all[key] = value;
            try { File.WriteAllText(file + ".part", JsonSerializer.Serialize(all)); File.Move(file + ".part", file, true); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }
    }
    public bool Flag(string key, bool other = false) => all.TryGetValue(key, out var v) ? v == "1" : other;
    public void Flag(string key, bool? value, bool _ = false) => this[key] = value switch { true => "1", false => "0", null => null };
    public double Number(string key, double other) => double.TryParse(this[key], System.Globalization.CultureInfo.InvariantCulture, out var n) ? n : other;
    public void Number(string key, double value, bool _) => this[key] = value.ToString(System.Globalization.CultureInfo.InvariantCulture);
}

/// <summary>Токены в диспетчере учётных данных Windows: свои у каждого сервера, на диск открытым текстом не попадают. `suffix` — чей токен: пусто — вход</summary>
sealed class Vault(string suffix = "") {
    private readonly string kind = Places.Name + suffix;
    private readonly PasswordVault vault = new();
    public string? Read(string server) {
        try { var c = vault.Retrieve(kind, server); c.RetrievePassword(); return c.Password; } catch (Exception e) when (e is System.Runtime.InteropServices.COMException or FileNotFoundException) { return null; }
    }
    public void Write(string? token, string server) {
        try { vault.Remove(vault.Retrieve(kind, server)); } catch (Exception e) when (e is System.Runtime.InteropServices.COMException or FileNotFoundException) { }
        if (token != null) vault.Add(new PasswordCredential(kind, server, token));
    }
    /// <summary>Перед удалением приложения: хранилище общее на все программы, берём только своё</summary>
    public static void Wipe() { var v = new PasswordVault(); foreach (var c in v.RetrieveAll().Where(c => c.Resource.StartsWith(Places.Name, StringComparison.Ordinal))) v.Remove(c); }
}
