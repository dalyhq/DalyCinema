global using static DalyCinema.Core.Tests.Common;

// Язык приложения — один на всех, поэтому проверки идут по очереди
[assembly: Xunit.v3.Parallelization(Mode = Xunit.Sdk.ParallelMode.None)]

namespace DalyCinema.Core.Tests;

internal static class Common {
    public const string Nb = Format.Nb;
    public static T Read<T>(string json) => Wire.Read<T>(json);
    public static Date At(string s) => Date.Parse(s, System.Globalization.CultureInfo.InvariantCulture);
    /// <summary>По часам этого компьютера: подписи о днях считаются по ним же</summary>
    public static Date Noon(int year, int month, int day, int hour = 12, int minute = 0) => new(new DateTime(year, month, day, hour, minute, 0, DateTimeKind.Local));
    /// <summary>Проверка на другом языке; русский возвращается сам</summary>
    public static IDisposable In(string code) { Lang.Use(code); return new Back(); }
    private sealed class Back : IDisposable { public void Dispose() => Lang.Use("ru"); }
    public static async Task Until(Func<bool> done, int seconds = 10) { for (var i = 0; !done(); i++) { Assert.True(i < seconds * 100, "не дождались"); await Task.Delay(10); } }
}
