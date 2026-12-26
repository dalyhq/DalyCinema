using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Web.Script.Serialization;

namespace DalyCinema.Setup;

/// <summary>Слова — из того же словаря, что у приложений: locales/&lt;язык&gt;/apps.json</summary>
static class Words {
    private static readonly Dictionary<string, object> all = Load();
    private static Dictionary<string, object> Load() {
        var code = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName;
        if (code == "ru") return [];
        foreach (var c in new[] { code, "en" }) {
            using var s = Assembly.GetExecutingAssembly().GetManifestResourceStream($"words/{c}/apps.json") ?? Assembly.GetExecutingAssembly().GetManifestResourceStream($@"words/{c}\apps.json");
            if (s == null) continue;
            using var r = new StreamReader(s);
            return new JavaScriptSerializer { MaxJsonLength = int.MaxValue }.Deserialize<Dictionary<string, object>>(r.ReadToEnd());
        }
        return [];
    }
    public static string L(string text) => all.TryGetValue(text.Replace((char)0xA0, (char)0x20), out var v) && v is string s && s.Length > 0 ? s : text;
}
