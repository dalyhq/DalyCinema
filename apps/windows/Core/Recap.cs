using System.Globalization;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

namespace DalyCinema.Core;

// Итоги года. Слова и порядок карточек — от сервера: новая карточка появляется без обновления приложения.

/// <summary>Приглашение на главной: с середины декабря и весь январь, пока не посмотрели и не закрыли</summary>
public sealed record RecapInvite(int Year, string Title, string Text, string? Art = null);

/// <summary>Season — идёт сезон: чем закончить — полкой `season`</summary>
public sealed record Recap(int Year, string Title, Lossy<RecapCard> Cards = default, string? Season = null) {
    /// <summary>Чем делятся</summary>
    public RecapCard? Finale => Cards.LastOrDefault(c => c.Look == RecapLook.Finale);
}

public enum RecapLook { Cover, Fact, List, Bars, Finale }
public sealed record RecapGuess(string Question, int Answer, Lossy<string> Options = default);

[JsonConverter(typeof(Raw))]
public sealed record RecapCard(
    string Id = "",
    RecapLook Look = RecapLook.Fact,
    string? Top = null,
    string? Value = null,
    string? Text = null,
    string? Art = null,
    Lossy<RecapCard.Item> Items = default,
    Lossy<RecapCard.Bar> Bars = default,
    Lossy<RecapCard.Fact> Facts = default,
    RecapGuess? Guess = null) {
    public sealed record Item(string TitleId, string Title, string? Poster = null, string? Note = null);
    /// <summary>Share — 0…1 от самой длинной</summary>
    public sealed record Bar(string Name, double Share, string Note);
    public sealed record Fact(string Name, string Value);

    /// <summary>Поле, которого нет или которое пусто, просто не показывается</summary>
    public sealed class Raw : Reader<RecapCard> {
        protected override RecapCard From(JsonElement o) {
            string? Text(string k) => o.Soft<string>(k) is { Length: > 0 } s ? s : null;
            return new(Text("id") ?? "", o.Soft<RecapLook?>("look") ?? RecapLook.Fact, Text("top"), Text("value"), Text("text"), Text("art"), o.SoftRows<Item>("items"), o.SoftRows<Bar>("bars"), o.SoftRows<Fact>("facts"),
                // Вопрос без верного ответа не задать
                o.Soft<RecapGuess>("guess") is { Options.Count: > 1, Answer: >= 0 } g && g.Answer < g.Options.Count ? g : null);
        }
    }
}

/// <summary>Где в рассказе человек: какая карточка, угадывал ли, открыт ли ответ. Каждый шаг — новый рассказ: так его держит экран</summary>
public sealed class RecapStory {
    public IReadOnlyList<RecapCard> Cards { get; }
    public int At { get; }
    private readonly IReadOnlyDictionary<int, int> picked;
    /// <summary>Карточки, где ответ уже показан</summary>
    private readonly IReadOnlySet<int> open;
    private RecapStory(IReadOnlyList<RecapCard> cards, int at, IReadOnlyDictionary<int, int> picked, IReadOnlySet<int> open) => (Cards, At, this.picked, this.open) = (cards, at, picked, open);
    public static RecapStory? Of(IReadOnlyList<RecapCard> cards, int at = 0) => cards.Count == 0 ? null : new(cards, Math.Clamp(at, 0, cards.Count - 1), new Dictionary<int, int>(), new HashSet<int>());

    public RecapCard Card => Cards[At];
    public bool Last => At == Cards.Count - 1;
    /// <summary>Сначала вопрос, ответ — сама карточка</summary>
    public RecapGuess? Guess => open.Contains(At) ? null : Card.Guess;
    public int? Choice => picked.TryGetValue(At, out var n) ? n : null;

    public RecapStory Pick(int n) => Guess != null && Choice == null ? new(Cards, At, new Dictionary<int, int>(picked) { [At] = n }, open) : this;
    /// <summary>С вопроса — к ответу, с карточки — к следующей. null — дальше некуда</summary>
    public RecapStory? Next() => Guess != null ? new(Cards, At, picked, new HashSet<int>(open) { At }) : Last ? null : new(Cards, At + 1, picked, open);
    public RecapStory Back() => new(Cards, Math.Max(0, At - 1), picked, open);
}

/// <summary>«214 ч» набегает от нуля. Число с единицей сервер пишет через неразрывный пробел, а «12 лет рабства» — это название, как и «1984»</summary>
public static partial class RecapCount {
    public static bool Counts(string s, bool bare = false) => s.Length is > 0 and <= 14 && char.IsDigit(s[0]) && !s.Contains(' ') && (bare || s.Any(char.IsLetter));
    public static string At(string s, double part) => part >= 1 ? s : Number.Replace(s, m => long.TryParse(m.Value, NumberStyles.None, CultureInfo.InvariantCulture, out var n) ? ((long)(n * Math.Max(0, part))).ToString(CultureInfo.InvariantCulture) : m.Value);
    [GeneratedRegex("[0-9]+")] private static partial Regex Number { get; }
}
