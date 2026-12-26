using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

/// <summary>Озвучка и субтитры в плеере. Версия файла здесь не повторяется: она в «Качестве»</summary>
static class PlayerTracks {
    public static UIElement Make(PlayerModel p, Func<bool> columns) => Live(columns, two => {
        if (!two) return Column(24, Voices(p), Texts(p));
        var g = new Grid { ColumnSpacing = 32, ColumnDefinitions = { new() { Width = new(1, GridUnitType.Star) }, new() { Width = new(1, GridUnitType.Star) } } };
        var texts = Texts(p);
        Grid.SetColumn(texts, 1);
        g.Children.Add(Voices(p)); g.Children.Add(texts);
        return g;
    });
    private static FrameworkElement Voices(PlayerModel p) => Column(0, Head(L("Озвучка"), 15).Margin(bottom: 8),
        Each(() => p.Session?.Version.Audio ?? [], a => a.Id, a => Option(Format.AudioName(a), Format.AudioMeta(a), () => p.AudioId == a.Id, () => p.Choose(a))),
        // Выбранная рукой уже основная; подобранную сервером можно закрепить
        Live(() => p.Session?.Version.Audio.Count > 1 ? p.AudioKept : null, kept => kept switch {
            null => null,
            true => Row(8, Sign(Ic.check, 16, Ink.Amber), Txt(L("Основная для всех серий"), 13, Weight.Medium, Ink.Text2)).Margin(top: 14),
            _ => GhostButton(L("Сделать основной для всех серий"), p.KeepAudio, Ic.pin, compact: true).Margin(top: 14),
        }));
    private static FrameworkElement Texts(PlayerModel p) => Column(0, Head(L("Субтитры"), 15).Margin(bottom: 8),
        Option(L("Выключены"), null, () => p.SubtitleId == null, () => p.Choose((SubtitleTrack?)null)),
        Each(() => p.Session?.Subtitles ?? [], s => s.Id, s => Option(Format.SubtitleName(s), Format.SubtitleMeta(s), () => p.SubtitleId == s.Id, () => p.Choose(s))),
        Live(() => p.CanShift, on => on ? Offset(p).Margin(top: 14) : null));

    /// <summary>Строка выбора: название, подробности, янтарная галочка</summary>
    private static UIElement Option(string name, string? meta, Func<bool> on, Action pick) {
        var word = Txt(name, 15, Weight.Medium);
        var mark = Sign(Ic.check, 18, Ink.Amber);
        var b = new Press(pick, Row(14, Column(2, word, string.IsNullOrEmpty(meta) ? null : Txt(meta, 13, color: Ink.Text3)).Grow(), mark).Mid()) { MinHeight = 56, Padding = Pads(12, 8), Margin = new(-12, 0, -12, 0), Label = Format.Join(", ", name, meta) };
        return Column(0, Hair(), b.Bind(x => { var now = on(); mark.Opacity = now ? 1 : 0; word.Foreground = now ? Ink.Text1 : Ink.Text2; AutomationProperties.SetItemStatus(x, now ? L("Выбрано") : ""); }));
    }

    /// <summary>Шаг 50 мс; удержание шагает дальше</summary>
    private static FrameworkElement Offset(PlayerModel p) {
        FrameworkElement Step(int by, string label) {
            var b = new Microsoft.UI.Xaml.Controls.Primitives.RepeatButton { Delay = 450, Interval = 70, Content = Sign(by < 0 ? Ic.minus : Ic.plus, 16).Center().Mid() };
            Press.Bareness(b);
            b.Background = Ink.Fill2; b.Width = 44; b.Height = 38;
            b.PointerEntered += (_, _) => b.Background = Ink.Fill3; b.PointerExited += (_, _) => b.Background = Ink.Fill2;
            b.Click += (_, _) => p.Shift(p.SubtitleOffset + by);
            return b.Named(label).Tip(label);
        }
        var value = Txt(() => Format.Offset(p.SubtitleOffset), 15, Weight.Medium, lines: 1, middle: true, digits: true).Least(width: 82);
        AutomationProperties.SetLiveSetting(value, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        return Column(8, Row(10, Txt(L("Сдвиг"), 15, Weight.Medium, Ink.Text2).Grow(), Step(-50, L("Субтитры раньше на 50 мс")), value, Step(50, L("Субтитры позже на 50 мс"))),
            Row(16, Txt(L("Плюс — позже, минус — раньше. Только для\u00A0вас."), 13, color: Ink.Text3).Grow(), TextButton(L("Сбросить"), () => p.Shift(0), quiet: true).ShowIf(() => p.SubtitleOffset != 0)).Least(height: 44));
    }
}

/// <summary>Серии нынешнего сезона. Без сервера — те, что скачаны</summary>
sealed class PlayerEpisodes {
    public UIElement View { get; }
    public PlayerEpisodes(PlayerModel p) {
        var app = p.App;
        var loader = new Loader<EpisodeList>();
        (string title, int season)? Ask() => app.Me != null && p.Session is { Episode: { } e } s ? (s.Title.Id, e.Season) : null;
        async Task Load((string title, int season)? k, CancellationToken ct) {
            if (k is var (title, season)) await loader.Load(async (api, stop) => new(await api.Get<Lossy<Episode>>($"/api/titles/{title}/episodes", [("season", season)], ct: stop)), ct);
        }
        Launch(Ask, Load);
        IReadOnlyList<Episode>? Saved() => (app.Me == null || loader.Error != null) && p.Session is { IsLocal: true } s
            ? Offline.Groups([.. app.Downloads.Items.Where(d => d.State == SavedState.Done && d.Card.Id == s.Title.Id)]).FirstOrDefault()?.Items.Select(d => d.Episode).OfType<Episode>().Where(e => e.Season == s.Episode?.Season).ToList() : null;
        FrameworkElement? now = null;
        ScrollViewer view = null!;
        view = Stage.Rolled(Live(() => {
            if ((loader.Value?.Items ?? Saved()) is { } list) return Column(0, list.Select(e => { var row = Line(p, e); if (e.Id == Quiet(() => p.Session?.Episode?.Id)) now = row; return row; }));
return loader.Error is { } why ? FailView(why, () => app.Go(() => Load(Ask(), default))) : LoadingView(200);
        }));
        // Нынешняя серия — сразу перед глазами
        view.LayoutUpdated += Center;
        void Center(object? s, object x) {
            if (now is not { ActualHeight: > 0 } row || view.ViewportHeight <= 0) return;
            view.LayoutUpdated -= Center;
            view.ChangeView(null, Math.Max(0, row.TransformToVisual((UIElement)view.Content).TransformPoint(default).Y - (view.ViewportHeight - row.ActualHeight) / 2), null, true);
        }
        View = view;
    }
    private static FrameworkElement Line(PlayerModel p, Episode source) {
        // Кадр и название прячет «Без спойлеров», и открывают их прямо здесь
        return Column(0, Hair(), Live(() => {
            var (e, hidden, current) = (Spoilers.Safe(source), Spoilers.Hides(source), p.Session?.Episode?.Id == source.Id);
            var still = Box(Picture(source.Still, 136, radius: Metrics.Radius, veiled: () => hidden), e.Watched ? Plate(null, Ink.Of(Ink.Black(0.45)), Metrics.Radius) : null,
                current ? Sign(Ic.play, 22, Ink.Snow).Center().Mid() : null, e.Watched && !current ? Sign(Ic.checkCircleFill, 18, Ink.Snow).Right().Top().Margin(top: 6, right: 6) : null,
                e.Progress > 0 && !current ? ProgressLine(e.Progress).Bottom().Margin(8, 0, 8, 8) : null).Size(136, 76);
            var note = !source.Available ? L("ещё нет на\u00A0сервере") : current ? L("сейчас") : source.DurationMs is { } ms ? Format.Runtime(ms) : null;
            var row = new Press(() => p.Play(source), Row(14, still, Column(4, Txt(Format.Heading(e), 15, Weight.Semi, e.Watched && !current ? Ink.Text2 : Ink.Text1, 2), note == null ? null : Txt(note, 12, color: current ? Ink.Amber : Ink.Text3, lines: 1)).Mid().Grow()).Mid()) {
                Padding = Pads(12, 10), Margin = new(-12, 0, -12, 0), Label = Format.Join(", ", Format.Heading(e), note), Busy = current, More = Spoilers.RevealItem(source) is { } open ? (x, at) => Menu(x, [open], at) : null,
            };
            row.On = source.Available;
            return row;
        }));
    }
}
/// <summary>Список сам по себе — не класс, а загрузчик держит только классы</summary>
sealed record EpisodeList(Lossy<Episode> Items);
