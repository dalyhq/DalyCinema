using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml.Media;
using Windows.UI;
using Windows.UI.Text;

namespace DalyCinema.Ui;

/// <summary>Токены «Темноты»: design/directions/a/styles.css. Кисти общие: заводятся один раз, менять их нельзя</summary>
static class Ink {
    public static Color White(double alpha) => Color.FromArgb((byte)(alpha * 255), 255, 255, 255);
    public static Color Black(double alpha) => Color.FromArgb((byte)(alpha * 255), 0, 0, 0);
    private static Color Text(double alpha) => Color.FromArgb((byte)(alpha * 255), 0xF3, 0xF1, 0xEC);
    private static readonly Dictionary<Color, SolidColorBrush> made = [];
    public static SolidColorBrush Of(Color c) => made.TryGetValue(c, out var b) ? b : made[c] = new SolidColorBrush(c);
    public static SolidColorBrush Hex(uint rgb) => Of(Color.FromArgb(255, (byte)(rgb >> 16), (byte)(rgb >> 8), (byte)rgb));

    public static SolidColorBrush Clear => Of(Colors.Transparent);
    public static SolidColorBrush Night => Of(Colors.Black);
    public static SolidColorBrush Snow => Of(Colors.White);
    public static SolidColorBrush Ink1 => Hex(0x0A0A0B);
    public static SolidColorBrush Ink2 => Hex(0x121213);
    public static SolidColorBrush Ink3 => Hex(0x1C1C1E);
    /// <summary>Тёплый белый</summary>
    public static SolidColorBrush Text1 => Hex(0xF3F1EC);
    public static SolidColorBrush Text2 => Of(Text(0.72));
    public static SolidColorBrush Text3 => Of(Text(0.56));
    public static SolidColorBrush Text4 => Of(Text(0.34));
    public static SolidColorBrush Hair => Of(White(0.08));
    public static SolidColorBrush Line => Of(White(0.16));
    public static SolidColorBrush Fill1 => Of(White(0.07));
    public static SolidColorBrush Fill2 => Of(White(0.12));
    public static SolidColorBrush Fill3 => Of(White(0.18));
    /// <summary>Человек сейчас в сети</summary>
    public static SolidColorBrush Online => Hex(0x7FC791);
    /// <summary>Только главное действие, прогресс и активный выбор</summary>
    public static SolidColorBrush Amber => Hex(0xF7A43A);
    public static SolidColorBrush OnAmber => Hex(0x1A1104);
    public static SolidColorBrush Danger => Hex(0xFF6B5E);
}

/// <summary>Размеры — как у Mac: экран так же далеко от глаз и так же управляется мышью</summary>
static class Metrics {
    public const double Still = 300, Poster = 170, Gap = 12, Radius = 6;
    /// <summary>Полоса под кнопками окна: за неё окно двигают</summary>
    public const double Cap = 32;
    /// <summary>Шапка экрана вместе с полосой окна</summary>
    public const double Top = Cap + 52;
    /// <summary>Шире строка не читается: название и значение теряют друг друга</summary>
    public const double Column = 680;
}

/// <summary>Место под экран — без боковой панели. `Compact` — окно сузили до телефонной ширины</summary>
sealed class Space : Model {
    public double Width { get => Read(field); set => Write(ref field, value); } = 1000;
    public double Height { get => Read(field); set => Write(ref field, value); } = 700;
    public bool Compact => Memo(ref compact, () => Width < 640);
    /// <summary>Поле экрана слева и справа</summary>
    public double Pad => Memo(ref pad, () => Width < 640 ? 20 : Width < 1000 ? 28 : 40);
    // Ширина меняется с каждым движением края окна, а раскладке важны только переходы
    private State<bool>? compact; private State<double>? pad;
    private readonly Owner owner = new();
    private T Memo<T>(ref State<T>? s, Func<T> work) { s ??= owner.Do(() => Flow.Memo(work)); return s.Value; }
}

static class Weight {
    public static FontWeight Normal => FontWeights.Normal;
    public static FontWeight Medium => FontWeights.Medium;
    public static FontWeight Semi => FontWeights.SemiBold;
    public static FontWeight Bold => FontWeights.Bold;
    private static readonly Dictionary<ushort, FontFamily> faces = [];
    public static FontFamily Face(FontWeight w) {
        if (!faces.TryGetValue(w.Weight, out var f)) faces[w.Weight] = f = new FontFamily($"ms-appx:///Assets/fonts/onest_{w.Weight switch { >= 700 => "bold", >= 600 => "semibold", >= 500 => "medium", _ => "regular" }}.ttf#Onest");
        return f;
    }
}
