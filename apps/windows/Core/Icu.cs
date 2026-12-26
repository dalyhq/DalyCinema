using System.Runtime.InteropServices;

namespace DalyCinema.Core;

/// <summary>
/// Слова, которые знает сама система, а .NET не отдаёт: «5 минут назад», названия языков и стран не на языке процесса, правила множественного числа.
/// ICU есть в Windows 10 с версии 1903; на Mac — своя, там идут проверки. Нет библиотеки — null, и вызывающий обходится без неё.
/// </summary>
internal static partial class Icu {
    private const string lib = "icu";
    private const int day = 4, hour = 5, minute = 6;
    private static readonly bool here;

    static Icu() {
        NativeLibrary.SetDllImportResolver(typeof(Icu).Assembly, (name, _, _) => name == lib && Open(out var h) ? h : 0);
        here = Open(out _);
    }
    private static bool Open(out nint h) => OperatingSystem.IsWindows()
        ? NativeLibrary.TryLoad("icu.dll", typeof(Icu).Assembly, DllImportSearchPath.System32, out h) : NativeLibrary.TryLoad("/usr/lib/libicucore.dylib", out h);

    private delegate int Call(Span<ushort> to, int size, out int error);
    private static string? Text(Call call) {
        if (!here) return null;
        Span<ushort> to = stackalloc ushort[200];
        try { var n = call(to, to.Length, out var e); return e <= 0 && n > 0 && n <= to.Length ? new(MemoryMarshal.Cast<ushort, char>(to[..n])) : null; } catch (EntryPointNotFoundException) { return null; }
    }

    public static string? Language(string code, string by) => Text((to, n, out e) => { e = 0; return uloc_getDisplayLanguage(code, by, to, n, ref e); });
    public static string? Country(string code, string by) => Text((to, n, out e) => { e = 0; return uloc_getDisplayCountry("und_" + code, by, to, n, ref e); });
    public static string? Plural(string code, int k) => Text((to, n, out e) => {
        e = 0;
        var rules = uplrules_open(code, ref e);
        try { return e > 0 ? 0 : uplrules_select(rules, k, to, n, ref e); } finally { uplrules_close(rules); }
    });
    /// <summary>«5 минут назад», «2 дня назад», а вчерашнее — «вчера»</summary>
    public static string? Ago(string code, int k, TimeSpan unit) => Text((to, n, out e) => {
        e = 0;
        // 0 — полными словами, 256 — без правил о заглавной
        var f = ureldatefmt_open(code, 0, 0, 256, ref e);
        var u = unit == TimeSpan.FromDays(1) ? day : unit == TimeSpan.FromHours(1) ? hour : minute;
        try { return e > 0 ? 0 : u == day && k == 1 ? ureldatefmt_format(f, -k, u, to, n, ref e) : ureldatefmt_formatNumeric(f, -k, u, to, n, ref e); } finally { ureldatefmt_close(f); }
    });

    [LibraryImport(lib, StringMarshalling = StringMarshalling.Utf8)] private static partial int uloc_getDisplayLanguage(string code, string by, Span<ushort> to, int size, ref int error);
    [LibraryImport(lib, StringMarshalling = StringMarshalling.Utf8)] private static partial int uloc_getDisplayCountry(string code, string by, Span<ushort> to, int size, ref int error);
    [LibraryImport(lib, StringMarshalling = StringMarshalling.Utf8)] private static partial nint uplrules_open(string code, ref int error);
    [LibraryImport(lib)] private static partial int uplrules_select(nint rules, double n, Span<ushort> to, int size, ref int error);
    [LibraryImport(lib)] private static partial void uplrules_close(nint rules);
    [LibraryImport(lib, StringMarshalling = StringMarshalling.Utf8)] private static partial nint ureldatefmt_open(string code, nint numbers, int width, int context, ref int error);
    [LibraryImport(lib)] private static partial int ureldatefmt_format(nint f, double n, int unit, Span<ushort> to, int size, ref int error);
    [LibraryImport(lib)] private static partial int ureldatefmt_formatNumeric(nint f, double n, int unit, Span<ushort> to, int size, ref int error);
    [LibraryImport(lib)] private static partial void ureldatefmt_close(nint f);
}
