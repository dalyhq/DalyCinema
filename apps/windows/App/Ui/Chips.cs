using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Media;

namespace DalyCinema.Ui;

static partial class Kit {
    /// <summary>Метка: выбранная — светлая с тёмным текстом. `text`, `on` читаются живьём. `tail` — значок в конце, у меню — Ic.down</summary>
    public static Press Chip(Func<string> text, Action run, Func<bool>? on = null, string? icon = null, string? tail = null, Func<string>? label = null, bool quiet = false) {
        var (words, lead, end) = (Txt("", 14, Weight.Medium, lines: 1).Max(280), icon == null ? null : Sign(icon, 16), tail == null ? null : Sign(tail, 12).Fade(0.55));
        return new Press(run, Row(7, lead, words, end).Mid()) { Lit = Lit.Ring, Radius = 18, MinHeight = 36, Padding = Pads(14, 0), HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center }.Bind(p => {
            var picked = on?.Invoke() == true;
            Brush ink = picked ? Ink.Night : quiet ? Ink.Text2 : Ink.Text1;
            p.Fill = picked ? Ink.Text1 : quiet ? null : Ink.Fill1;
            words.Text = text(); words.Foreground = ink;
            words.Visibility = words.Text.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            if (lead != null) lead.Color = ink;
            if (end != null) end.Color = ink;
            p.Label = label?.Invoke() ?? words.Text;
            AutomationProperties.SetItemStatus(p, picked ? L("Выбрано") : "");
        });
    }
    /// <summary>Выбор меткой с меню. `any` — пункт «не выбрано», `face` — что написано на метке, пока так; `several` — вместо выбранного, когда выбрано не одно</summary>
    public static Press FilterMenu<V>(string name, Func<IReadOnlyList<(V Value, string Name)>> options, Func<V?> value, string any, Action<V?> set, string? face = null, Func<string?>? several = null) where V : struct {
        string Shown() => several?.Invoke() ?? (value() is { } v && options().FirstOrDefault(o => o.Value.Equals(v)).Name is { } n ? n : face ?? any);
        Press p = null!;
        return p = Chip(Shown, () => Menu(p, [new Item(any, () => set(null)) { On = value() == null && several?.Invoke() == null }, .. options().Select(o => new Item(o.Name, () => set(o.Value)) { On = value() is { } v && v.Equals(o.Value) })]),
            () => value() != null || several?.Invoke() != null, tail: Ic.down, label: () => Shown() == name ? name : $"{name}: {Shown()}");
    }

    /// <summary>Лицо друга; точка — он сейчас в сети</summary>
    public static UIElement FriendFace(string name, string? url, bool online = false, double size = 40) => Box(Avatar(name, url, size), online ? Plate(Plate(null, Ink.Online, size), Ink.Night, size, new(2)).Size(size * 0.3, size * 0.3).Right().Bottom() : null).Size(size, size);
    /// <summary>Что не получилось, строкой под полем</summary>
    public static UIElement Problem(string text) => Txt(text, 14, color: Ink.Danger).Margin(top: 6);
}
