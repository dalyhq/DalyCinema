using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace DalyCinema.Core;

// Плагины глазами человека: пункты меню, страницы из готовых блоков, свои аккаунты. Контракт — apps/web/app/api/types.ts.

[JsonConverter(typeof(Raw))]
public abstract record PluginValue {
    public sealed record Text(string Value) : PluginValue;
    public sealed record Number(double Value) : PluginValue;
    public sealed record Flag(bool Value) : PluginValue;
    public sealed record Many(Lossy<string> Value) : PluginValue;

    private static long? Whole(double n) => n == Math.Floor(n) && Math.Abs(n) < 1e15 ? (long)n : null;
    /// <summary>Как значение стоит в поле: число — текстом, список — строками</summary>
    public string Shown => this switch {
        Text t => t.Value,
        Number n => Whole(n.Value)?.ToString(CultureInfo.InvariantCulture) ?? n.Value.ToString(CultureInfo.InvariantCulture),
        Flag f => f.Value ? "true" : "false",
        Many m => string.Join('\n', m.Value),
        _ => "",
    };
    public JsonNode Json => Wire.Element(this switch { Text t => t.Value, Number n => Whole(n.Value) is { } k ? k : n.Value, Flag f => f.Value, Many m => m.Value, _ => "" })!;

    public sealed class Raw : JsonConverter<PluginValue> {
        public override PluginValue Read(ref Utf8JsonReader r, Type type, JsonSerializerOptions options) => r.TokenType switch {
            JsonTokenType.String => new Text(r.GetString()!),
            JsonTokenType.Number => new Number(r.GetDouble()),
            JsonTokenType.True or JsonTokenType.False => new Flag(r.GetBoolean()),
            JsonTokenType.StartArray => new Many(JsonSerializer.Deserialize(ref r, options.For<Lossy<string>>())),
            _ => throw new JsonException("не значение"),
        };
        public override void Write(Utf8JsonWriter w, PluginValue value, JsonSerializerOptions options) => value.Json.WriteTo(w);
    }
}

public sealed record PluginSetting(
    string Key,
    string Label,
    // Незнакомый вид поля показываем строкой
    string Kind,
    string? Note = null,
    Lossy<PluginSetting.Option>? Options = null,
    PluginValue? Default = null,
    bool? Required = null,
    double? Min = null,
    double? Max = null,
    bool? Many = null,
    PluginWhen? When = null) {
    public sealed record Option(string Value, string Label);
    public string Id => Key;
}
/// <summary>Поле уместно, когда в другом выбрано это</summary>
public sealed record PluginWhen(string Key, PluginValue Is);

/// <summary>Поля формы и то, что из них уйдёт на сервер. Правка — новая форма: `form.Put(key, value)`</summary>
public sealed class PluginForm {
    public IReadOnlyList<PluginSetting> Fields { get; }
    public IReadOnlyDictionary<string, PluginValue> Values { get; }
    private readonly IReadOnlyDictionary<string, PluginValue> was;
    private PluginForm(IReadOnlyList<PluginSetting> fields, IReadOnlyDictionary<string, PluginValue> values, IReadOnlyDictionary<string, PluginValue> was) => (Fields, Values, this.was) = (fields, values, was);
    public PluginForm(IReadOnlyList<PluginSetting> fields, IReadOnlyDictionary<string, PluginValue>? saved = null) {
        PluginValue? Saved(PluginSetting f) => saved?.GetValueOrDefault(f.Key);
        Fields = fields;
        Values = was = fields.DistinctBy(f => f.Key).ToDictionary(f => f.Key, f => f.Kind switch {
            "switch" => Saved(f) ?? f.Default ?? new PluginValue.Flag(false),
            "choice" => Saved(f) ?? f.Default ?? (f.Many == true ? new PluginValue.Many([]) : empty),
            // Сохранённый секрет сервер не отдаёт; у остальных значение по умолчанию — подсказка в пустом поле
            "secret" => empty,
            _ => new PluginValue.Text(Saved(f)?.Shown ?? ""),
        });
    }
    private static readonly PluginValue empty = new PluginValue.Text("");

    public PluginForm Put(string key, PluginValue value) => new(Fields, new Dictionary<string, PluginValue>(Values) { [key] = value }, was);

    /// <summary>Поля, которые сейчас уместны: условие смотрит на выбранное в форме</summary>
    public IReadOnlyList<PluginSetting> Shown => [.. Fields.Where(f => f.When is not { } w || Fields.FirstOrDefault(x => x.Key == w.Key) is not { } other || Values.GetValueOrDefault(w.Key) is not { } now
        || (string.IsNullOrWhiteSpace(now.Shown) ? other.Default ?? now : now).Shown == w.Is.Shown)];
    /// <summary>Первое, что мешает отправить; `kept` — секреты, которые уже сохранены</summary>
    public string? Issue(PluginSetting f, IEnumerable<string>? kept = null) {
        var text = Values.GetValueOrDefault(f.Key)?.Shown.Trim() ?? "";
        if (text.Length == 0) return f.Required == true && f.Default == null && kept?.Contains(f.Key) != true ? L("Заполните поле") : null;
        if (f.Kind != "number") return null;
        return Number(text) is not { } n ? L("Здесь нужно число")
            : n < f.Min ? L("Не меньше %@", new PluginValue.Number(f.Min.Value).Shown) : n > f.Max ? L("Не больше %@", new PluginValue.Number(f.Max.Value).Shown) : null;
    }
    private JsonNode Sent(PluginSetting f) {
        var v = Values.GetValueOrDefault(f.Key) ?? empty;
        var text = v.Shown.Trim();
        return (f.Kind switch {
            "number" => Number(text) is { } n ? new PluginValue.Number(n) : empty,
            "list" when text.Length > 0 => new PluginValue.Many(text.Split('\n').Select(s => s.Trim()).Where(s => s.Length > 0).ToLossy()),
            "switch" or "choice" => v,
            _ => new PluginValue.Text(text),
        }).Json;
    }
    /// <summary>Вся форма: так её ждёт страница плагина</summary>
    public JsonObject All => Of(Shown);
    /// <summary>Только изменённое: пустая строка убирает сохранённое</summary>
    public JsonObject Changes => Of(Shown.Where(f => Values.GetValueOrDefault(f.Key) != was.GetValueOrDefault(f.Key)));
    private JsonObject Of(IEnumerable<PluginSetting> fields) => new(fields.DistinctBy(f => f.Key).Select(f => KeyValuePair.Create(f.Key, (JsonNode?)Sent(f))));
    /// <summary>«2,5» пишут не реже, чем «2.5»</summary>
    private static double? Number(string s) => double.TryParse(s.Replace(',', '.'), NumberStyles.Float, CultureInfo.InvariantCulture, out var n) && double.IsFinite(n) ? n : null;
}

// Меню

public sealed record PluginAction(string PluginId, string Plugin, string Key, string Label, string? Icon = null, string? Confirm = null) {
    public string Id => $"{PluginId}/{Key}";
    public string Symbol => SymbolOf(Icon);
    /// <summary>Имена — как у значков Apple: по ним экран берёт свой рисунок</summary>
    public static string SymbolOf(string? name) => name switch {
        "refresh" => "arrow.clockwise",
        "link" => "arrow.up.right",
        "download" => "arrow.down.circle",
        "star" or "bell" or "trash" => name,
        _ => "puzzlepiece.extension",
    };
}
public sealed record PluginDone(string? Message = null, string? Link = null, bool? Refresh = null);

// Страницы

public sealed record PluginDoor(string PluginId, string Plugin, string Title, string Audience, string? Icon = null) { public string Id => PluginId; }
public sealed record PluginPage(string Title, Lossy<PluginBlock> Blocks = default, string? Message = null, int? RefreshMs = null);
public sealed record PluginSection(string PluginId, string Plugin, string Title, string? Icon = null, Lossy<PluginBlock> Blocks = default) { public string Id => PluginId; }

public sealed record PluginStat(string Label, string Value, string? Note = null);
public sealed record PluginPress(string Label, string Path, string? Icon = null, string? Confirm = null);
/// <summary>Path — место внутри страницы плагина, Link — ссылка наружу</summary>
public sealed record PluginLine(string Title, string? Note = null, string? Path = null, string? Link = null, Lossy<PluginPress>? Buttons = null);
public sealed record PluginTab(string Title, string Path);
public sealed record PluginPoint(string Label, double Value);

/// <summary>Из чего собрана страница. Чего приложение ещё не знает, того на странице просто нет</summary>
[JsonConverter(typeof(Raw))]
public abstract record PluginBlock {
    public sealed record Heading(string Value) : PluginBlock;
    public sealed record Text(string Value) : PluginBlock;
    public sealed record Divider : PluginBlock;
    public sealed record Stats(Lossy<PluginStat> Items) : PluginBlock;
    public sealed record Table(Lossy<string> Columns, Lossy<Lossy<string>> Rows) : PluginBlock;
    public sealed record Lines(Lossy<PluginLine> Items) : PluginBlock;
    public sealed record Cards(string? Title, Lossy<TitleCard> Items) : PluginBlock;
    public sealed record Form(string Path, Lossy<PluginSetting> Fields, string Submit) : PluginBlock;
    public sealed record Button(PluginPress Press) : PluginBlock;
    public sealed record Chart(string Title, string? Unit, Lossy<PluginPoint> Points) : PluginBlock;
    public sealed record Image(string Url, string? Note) : PluginBlock;
    public sealed record Progress(string Label, double Value, double Max, string? Note) : PluginBlock;
    public sealed record Tabs(Lossy<PluginTab> Items, string Current) : PluginBlock;
    public sealed record Search(string Path, string Value, string? Label) : PluginBlock;
    public sealed record Pager(string Path, int Page, int Pages, string Q) : PluginBlock;
    public sealed record Unknown : PluginBlock;

    public sealed class Raw : Reader<PluginBlock> {
        protected override PluginBlock From(JsonElement o) {
            string Text(string k) => o.Must<string>(k);
            string? Some(string k) => o.Maybe<string>(k);
            int Whole(string k) => o.Must<int?>(k)!.Value;
            double Number(string k) => o.Must<double?>(k)!.Value;
            try {
                return Text("kind") switch {
                    "heading" => new Heading(Text("text")),
                    "text" => new Text(Text("text")),
                    "divider" => new Divider(),
                    "stats" => new Stats(o.Rows<PluginStat>("items")),
                    "table" => new Table(o.Rows<string>("columns"), o.Rows<Lossy<string>>("rows")),
                    "list" => new Lines(o.Rows<PluginLine>("items")),
                    "cards" => new Cards(Some("title"), o.Rows<TitleCard>("items")),
                    "form" => new Form(Text("path"), o.Rows<PluginSetting>("fields"), Text("submit")),
                    "button" => new Button(new(Text("label"), Text("path"), Confirm: Some("confirm"))),
                    "chart" => new Chart(Text("title"), Some("unit"), o.Rows<PluginPoint>("points")),
                    "image" => new Image(Text("url"), Some("note")),
                    "progress" => new Progress(Text("label"), Number("value"), Number("max"), Some("note")),
                    "tabs" => new Tabs(o.Rows<PluginTab>("items"), Text("current")),
                    "search" => new Search(Text("path"), Some("value") ?? "", Some("label")),
                    "pager" => new Pager(Text("path"), Whole("page"), Whole("pages"), Some("q") ?? ""),
                    _ => new Unknown(),
                };
            } catch (JsonException) { return new Unknown(); }
        }
    }
}

/// <summary>Место внутри страницы: путь, что ищут, какая по счёту страница</summary>
public sealed record PluginPlace(string Path = "", string? Q = null, int? Page = null);

// Свои аккаунты

public sealed record PluginLogin(string Kind, string? Label = null, string? Note = null, Lossy<string>? Hosts = null) {
    /// <summary>Способы, которые приложение умеет показать</summary>
    public static readonly IReadOnlyList<string> Known = ["password", "cookie", "token", "oauth"];
}
public sealed record PluginSignIn(Lossy<PluginLogin> Ways = default) { public IReadOnlyList<PluginLogin> Shown => [.. Ways.Where(w => PluginLogin.Known.Contains(w.Kind))]; }
/// <summary>State: none, connected, login</summary>
public sealed record PluginAccount(string State, string? Way = null, string? Login = null, string? UserAgent = null, string? Error = null, Date? EndsAt = null);
/// <summary>Ответ на проверку аккаунта и на вход через сайт</summary>
public sealed record PluginTested(bool Ok, string? Error = null);
public sealed record PluginFinished(bool Done);

public enum PluginMood { None, Connected, Login, Soon, Shared, Free, Off }
public sealed record MyPlugin(
    string Id,
    string Name,
    PluginAccount Account,
    string? Key = null,
    // Свой: человек поставил его сам, и работает он только у него. Сервер постарше ни о своих, ни о версиях не знает
    bool? Own = null,
    bool? Enabled = null,
    string? Version = null,
    // Версия новее из каталога: её человек ставит сам
    string? Update = null,
    // Свой плагин ходит через общего домашнего агента; CommonAgent — такой есть и на связи
    bool? ViaAgent = null,
    bool? CommonAgent = null,
    // Без своего входа или настроек у человека не заработает
    bool? NeedsAccount = null,
    string? Icon = null,
    string? Site = null,
    Lossy<string> Hosts = default,
    Lossy<PluginSetting> Settings = default,
    Dictionary<string, PluginValue>? Values = null,
    Lossy<string> HasSecrets = default,
    PluginSignIn? SignIn = null,
    bool? NoOauth = null,
    bool Shared = false,
    // Рассказывать ли о просмотре; null — плагин не просит
    bool? Watching = null,
    bool OwnAgent = false,
    bool HasAgent = false) {
    public Dictionary<string, PluginValue> Values { get; init; } = Values ?? [];

    public PluginMood Mood(Date? now = null) => Enabled == false ? PluginMood.Off : Account.State switch {
        "login" => PluginMood.Login,
        // За три дня до конца уже пора предупредить
        "connected" => Account.EndsAt - (now ?? Date.UtcNow) < TimeSpan.FromDays(3) ? PluginMood.Soon : PluginMood.Connected,
        // Вводить нечего — и подключать нечего
        _ => Own == true ? (NeedsAccount == true ? PluginMood.None : PluginMood.Free) : Shared ? PluginMood.Shared : PluginMood.None,
    };
    /// <summary>Есть ли человеку что заполнить</summary>
    public bool Asks => SignIn?.Shown.Count > 0 || Settings.Count > 0;
}

// Каталог

public sealed record MyCatalog(bool Allowed = false, Lossy<MyCatalog.Item> Plugins = default) {
    public sealed record Item(
        string Key,
        string Name,
        string Description,
        string Version,
        string? Icon = null,
        Lossy<string>? Provides = null,
        // Какая версия стоит у самого человека
        string? Installed = null,
        // Такой же уже работает для всех
        bool? Common = null) {
        public string Id => Key;
        public bool Newer => Installed != null && Installed != Version;
        public string Can => string.Join(", ", (Provides ?? []).Select(s => s switch {
            "indexer" => L("раздачи"),
            "subtitles" => L("субтитры"),
            "shelves" => L("полки"),
            "actions" => L("пункты в\u00A0меню"),
            "pages" => L("своя страница"),
            "watching" => L("отметки о\u00A0просмотре"),
            "section" => L("блок у\u00A0фильма"),
            "metadata" => L("описания"),
            _ => null,
        }).OfType<string>());
    }
}
/// <summary>Плагин перед установкой: сервер уже проверил файл и говорит, куда он ходит и что читает</summary>
public sealed record PluginOffer(
    string Token,
    string Name,
    Lossy<string>? Hosts = null,
    Lossy<string>? Access = null,
    string? Replaces = null,
    Lossy<string>? NewHosts = null,
    Lossy<string>? NewAccess = null) {
    /// <summary>При обновлении спрашиваем, только если он захотел большего</summary>
    public bool Asks => Replaces == null || NewHosts?.Count > 0 || NewAccess?.Count > 0;
    public string Rights {
        get {
            var update = Replaces != null;
            var (sites, reads) = ((update ? NewHosts : Hosts) ?? [], (update ? NewAccess : Access) ?? []);
            var names = string.Join(", ", sites.Take(4).Select(s => s.Replace("*.", "")).Distinct());
            var where = sites.Count == 0 ? (update ? null : L("В\u00A0интернет не\u00A0ходит."))
                : update ? L("Теперь будет ходить и\u00A0на\u00A0%@.", names) : sites.Count > 4 ? L("Ходит на\u00A0%@ и\u00A0ещё %@.", names, sites.Count - 4) : L("Ходит на\u00A0%@.", names);
            return Format.Join("\n", where, reads.Contains("titles") ? L("Видит названия из\u00A0каталога сервера.") : null, update ? null : L("Работать будет только у\u00A0вас.")) ?? "";
        }
    }
    public override string ToString() => $"{nameof(PluginOffer)} {Name}";
}
public sealed record PluginOAuthStart(string State, string Url, string? UserCode = null, string? UrlComplete = null, int? IntervalMs = null) { public override string ToString() => nameof(PluginOAuthStart); }
