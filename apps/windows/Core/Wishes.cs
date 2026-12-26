using System.Text.Json;
using System.Text.Json.Nodes;

namespace DalyCinema.Core;

/// <summary>
/// Настройки аккаунта на этом устройстве. Выбор виден сразу, а сервер подтверждает его следом: отказал — возвращается прежнее.
/// Пока просьба в пути, присланное с других устройств не подставляем: оно ещё не знает о нашем выборе.
/// Без сети просьба остаётся первой в очереди и ждёт связи
/// </summary>
public sealed class Wishes(UserSettings known) {
    private UserSettings known = known;
    private UserSettings? heard;
    private readonly List<JsonObject> going = [];

    /// <summary>То, что видит человек: подтверждённое и поверх него своё</summary>
    public UserSettings Now => going.Aggregate(known, (s, change) => s.With(change));
    /// <summary>Растёт с каждой переменой: ответ, который спрашивали до неё, уже устарел</summary>
    public int Turn { get; private set; }

    /// <summary>Что отправлять: просьбы уходят по одной и по порядку, поэтому у поля остаётся последнее выбранное</summary>
    public JsonObject? Next => going.FirstOrDefault();
    /// <summary>Всё, о чём сервер ещё не знает, одной переменой</summary>
    public JsonObject? Unsent => going.Aggregate((JsonObject?)null, SettingsChange.Join);

    public void Ask(JsonObject change) { Turn++; going.Add(change); }
    /// <summary>`answer` — настройки от сервера; null — отказ. true — пока ждали, что-то пришло и с другого устройства: пора перечитать</summary>
    public bool Done(JsonObject change, UserSettings? answer) {
        Turn++;
        going.Remove(change);
        if (answer != null) known = answer;
        if (going.Count > 0) return false;
        var missed = heard != null && heard != known;
        heard = null;
        return missed;
    }
    /// <summary>Сервер прислал настройки целиком</summary>
    public void Hear(UserSettings all) {
        Turn++;
        if (going.Count > 0) heard = all; else known = all;
    }
}

public static class SettingsChange {
    /// <summary>То же, что сделает сервер: меняются только названные поля, на любой глубине</summary>
    public static UserSettings With(this UserSettings s, JsonObject change) {
        var all = (JsonObject)Wire.Node(s);
        Merge(all, change);
        return Wire.Read<UserSettings>(all.ToJsonString());
    }
    /// <summary>Две перемены одной</summary>
    public static JsonObject Join(JsonObject? first, JsonObject then) { var all = (JsonObject?)first?.DeepClone() ?? []; Merge(all, then); return all; }
    private static void Merge(JsonObject into, JsonObject change) {
        foreach (var (k, v) in change) {
            if (v is not JsonObject part) into[k] = v?.DeepClone();
            else { if (into[k] is not JsonObject inner) into[k] = inner = []; Merge(inner, part); }
        }
    }
    /// <summary>Пропуск заставок в открытой серии: меняется то, что шло за общей настройкой, а выбранное для самого тайтла остаётся</summary>
    public static SkipSettings Follow(this SkipSettings own, SkipSettings was, SkipSettings now) => new(
        own.Recap == was.Recap ? now.Recap : own.Recap, own.Opening == was.Opening ? now.Opening : own.Opening,
        own.Ending == was.Ending ? now.Ending : own.Ending, own.Credits == was.Credits ? now.Credits : own.Credits);
}
