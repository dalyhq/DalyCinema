using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using static DalyCinema.Ui.TitleParts;

namespace DalyCinema.Ui;

/// <summary>Озвучка, субтитры, версия до запуска; выбор помнится для всего тайтла</summary>
static class TrackSheet {
    public static Sheet Open(TitleModel model) {
        var app = App.Now.Model;
        return Panel(L("Озвучка и\u00A0субтитры"), _ => Column(28,
            Column(0, Top(L("Озвучка")),
                Each(() => model.Version?.Audio ?? [], a => a.Id, a => Option(Format.AudioName(a), Format.AudioMeta(a), () => model.Audio?.Id == a.Id, () => app.Go(() => model.Choose(a)))),
                Keep(model)),
            Column(0, Top(L("Субтитры")),
                Option(L("Выключены"), null, () => model.Subtitle == null, () => app.Go(() => model.ChooseSubtitle(null))),
                Each(() => model.Version?.Subtitles ?? [], s => s.Id, s => Option(Format.SubtitleName(s), Format.SubtitleMeta(s), () => model.Subtitle?.Id == s.Id, () => app.Go(() => model.ChooseSubtitle(s))))),
            Column(0, Top(L("Версия")),
                Each(() => model.Value?.Rest.Versions ?? [], v => v.Id, v => Option(v.Label, Format.VersionMeta(v), () => model.Version?.Id == v.Id, () => app.Go(() => model.Choose(v))))).ShowIf(() => model.Value?.Rest.Versions.Count > 1)), width: 480);
    }
    private static UIElement Top(string text) => Head(text, 15).Margin(bottom: 8);

    /// <summary>Озвучка для всех серий: выбранная рукой уже основная, подобранную сервером можно закрепить</summary>
    private static UIElement Keep(TitleModel model) => Live(() => model.Version?.Audio.Count > 1 ? model.AudioKept : null, kept => kept switch {
        null => null,
        true => Row(8, Sign(Ic.check, 16, Ink.Amber), Txt(L("Основная для всех серий"), 13, Weight.Medium, Ink.Text2)).Margin(top: 14),
        _ => GhostButton(L("Сделать основной для всех серий"), model.KeepAudio, Ic.pin, compact: true).Margin(top: 14),
    });

    /// <summary>Строка выбора: название, подробности, янтарная галочка</summary>
    private static UIElement Option(string name, string? meta, Func<bool> on, Action pick) {
        var word = Txt(name, 15, Weight.Medium);
        var p = new Press(pick, Row(14, Column(2, word, string.IsNullOrEmpty(meta) ? null : Txt(meta, 13, color: Ink.Text3)).Grow(), Sign(Ic.check, 18, Ink.Amber).ShowIf(on)).Mid()) {
            MinHeight = 56, Padding = Pads(12, 8), Margin = new(-12, 0, -12, 0), Label = Format.Join(", ", name, meta),
        };
        return Column(0, Hair(), p.Bind(x => { var now = on(); word.Foreground = now ? Ink.Text1 : Ink.Text2; AutomationProperties.SetItemStatus(x, now ? L("Выбрано") : ""); }));
    }

    /// <summary>Озвучка, субтитры и версия одной строкой без рамки. `page` — от чьего имени жить окну</summary>
    public static UIElement Line(TitleModel model, Owner page) {
        string?[] Parts() => [model.Audio is { } a ? Format.AudioName(a) : L("Озвучка"), model.Subtitle is { } s ? L("субтитры: %@", Format.SubtitleName(s).Inside()) : L("без субтитров"), model.Version?.Label];
        return new Press(() => page.Do(() => Open(model)), Box(Row(8, Sign(Ic.captions, 18, Ink.Text3), Txt(() => Format.Join(" · ", Parts()) ?? "", 14, color: Ink.Text2, lines: 1).Margin(right: 20)), Sign(Ic.down, 12, Ink.Text3).Right().Mid()).Mid()) {
            MinHeight = 44, Radius = 8, Padding = Pads(10, 0), Margin = new(-10, 0, 0, 0), HorizontalAlignment = HorizontalAlignment.Left,
        }.Bind(p => p.Label = $"{L("Озвучка и\u00A0субтитры")}: {Format.Join(", ", Parts())}").ShowIf(() => model.Version?.Audio.Count > 0);
    }
}
