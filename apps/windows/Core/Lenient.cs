using System.Collections;
using System.Runtime.CompilerServices;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;

namespace DalyCinema.Core;

// Приложение обновляется реже сервера, поэтому разбор терпимый: незнакомое значение перечисления становится запасным,
// сломанный элемент списка пропускается, пропавший список — пустой. `null` в ответе — то же, что нет поля: их убирает Wire.

/// <summary>Перечисление, которое не роняет разбор на новом значении сервера. Без запасного незнакомое — ошибка</summary>
public sealed class LenientEnum<E>(E? fallback = null) : JsonConverter<E> where E : struct, Enum {
    private readonly Dictionary<string, E> all = Enum.GetValues<E>().ToDictionary(e => e.Raw());

    public override E Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) =>
        reader.TokenType != JsonTokenType.String ? throw new JsonException("не строка") : all.TryGetValue(reader.GetString()!, out var e) ? e : fallback ?? throw new JsonException("незнакомое значение");
    public override void Write(Utf8JsonWriter writer, E value, JsonSerializerOptions options) => writer.WriteStringValue(value.Raw());
}

public static class EnumNames {
    /// <summary>Имя значения у сервера: `Kind.Movie` → movie, `Quality.P1080` → 1080</summary>
    public static string Raw(this Enum value) {
        var s = value.ToString();
        return s.Length > 1 && s[0] == 'P' && char.IsAsciiDigit(s[1]) ? s[1..] : char.ToLowerInvariant(s[0]) + s[1..];
    }
}

/// <summary>
/// Список в моделях: элемент, который не разобрался, пропускается, а не портит весь ответ. Сравнивается по содержимому,
/// `default` — пустой. Пишется просто: `Genres: ["Драма"]`; готовые `List` и массив превращаются в него сами
/// </summary>
[CollectionBuilder(typeof(Lossy), nameof(Lossy.Create))]
public readonly struct Lossy<T> : IReadOnlyList<T>, IEquatable<Lossy<T>> {
    private readonly T[]? items;
    internal Lossy(T[] items) => this.items = items;
    private T[] Items => items ?? [];

    public int Count => Items.Length;
    public T this[int i] => Items[i];
    public IEnumerator<T> GetEnumerator() => ((IEnumerable<T>)Items).GetEnumerator();
    IEnumerator IEnumerable.GetEnumerator() => Items.GetEnumerator();
    public ReadOnlySpan<T> AsSpan() => Items;

    public bool Equals(Lossy<T> other) => ReferenceEquals(items, other.items) || Items.AsSpan().SequenceEqual(other.Items, EqualityComparer<T>.Default);
    public override bool Equals(object? o) => o is Lossy<T> l && Equals(l);
    public override int GetHashCode() { var h = new HashCode(); foreach (var x in Items) h.Add(x); return h.ToHashCode(); }
    public static bool operator ==(Lossy<T> a, Lossy<T> b) => a.Equals(b);
    public static bool operator !=(Lossy<T> a, Lossy<T> b) => !a.Equals(b);
    public override string ToString() => $"[{string.Join(", ", Items)}]";

    public static implicit operator Lossy<T>(T[] items) => new(items);
    public static implicit operator Lossy<T>(List<T> items) => new([.. items]);
}
public static class Lossy {
    public static Lossy<T> Create<T>(ReadOnlySpan<T> items) => new(items.ToArray());
    public static Lossy<T> ToLossy<T>(this IEnumerable<T> items) => new(items.ToArray());
}

/// <summary>Без записи в `Wire.Lists` список такого вида не разберётся: создавать обобщённое на ходу обрезанное приложение не умеет</summary>
internal sealed class LossyConverter<T> : JsonConverter<Lossy<T>> {
    public override Lossy<T> Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) {
        if (reader.TokenType != JsonTokenType.StartArray) throw new JsonException("не список");
        var of = options.For<T>();
        var all = new List<T>();
        while (reader.Read() && reader.TokenType != JsonTokenType.EndArray) {
            var next = reader;
            next.Skip();
            try { if (JsonSerializer.Deserialize(ref reader, of) is { } x) all.Add(x); } catch (JsonException) { }
            reader = next;
        }
        return new([.. all]);
    }
    public override void Write(Utf8JsonWriter writer, Lossy<T> value, JsonSerializerOptions options) {
        var of = options.For<T>();
        writer.WriteStartArray();
        foreach (var x in value) JsonSerializer.Serialize(writer, x, of);
        writer.WriteEndArray();
    }
}

/// <summary>Модель, которую собирают из объекта руками: вид одного поля зависит от другого. Обратно на сервер такие не уходят</summary>
public abstract class Reader<T> : JsonConverter<T> {
    protected abstract T From(JsonElement o);
    public override T Read(ref Utf8JsonReader reader, Type type, JsonSerializerOptions options) {
        using var d = JsonDocument.ParseValue(ref reader);
        return d.RootElement.ValueKind == JsonValueKind.Object ? From(d.RootElement) : throw new JsonException("не объект");
    }
    public override void Write(Utf8JsonWriter writer, T value, JsonSerializerOptions options) => throw new NotSupportedException("только чтение");
}

internal static class Fields {
    public static JsonTypeInfo<T> For<T>(this JsonSerializerOptions options) => (JsonTypeInfo<T>)options.GetTypeInfo(typeof(T));
    public static T To<T>(this JsonElement e) => e.Deserialize(Wire.Json.For<T>()) ?? throw new JsonException("пусто");

    public static T Must<T>(this JsonElement o, string key) => o.TryGetProperty(key, out var v) && v.ValueKind != JsonValueKind.Null ? v.To<T>() : throw new JsonException($"нет {key}");
    /// <summary>Число и флаг — с вопросом: `o.Maybe&lt;bool?&gt;("more")`, иначе вместо «нет» будет ноль</summary>
    public static T? Maybe<T>(this JsonElement o, string key) => o.TryGetProperty(key, out var v) && v.ValueKind != JsonValueKind.Null ? v.To<T>() : default;
    /// <summary>Украшение страницы: сломанное — всё равно что нет</summary>
    public static T? Soft<T>(this JsonElement o, string key) { try { return o.Maybe<T>(key); } catch (JsonException) { return default; } }
    public static Lossy<T> Rows<T>(this JsonElement o, string key) => o.Maybe<Lossy<T>>(key);
    public static Lossy<T> SoftRows<T>(this JsonElement o, string key) => o.Soft<Lossy<T>>(key);
}
