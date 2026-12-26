using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>«Напомнить, что было»: последние серии перед местом остановки</summary>
static class Recall {
    private static AppModel app => App.Now.Model;

    /// <summary>Пересказ до серии, на которой остановились. О том, что дальше, — только номер серии</summary>
    public static void Open(RecallAsk ask) => People.Apart(() => {
        Panel(ask.Title, s => {
            var recall = Loader.Of((api, ct) => api.Get<Core.Recall>($"/api/titles/{ask.Id}/recall", ct: ct));
            void Play(string? episode) { s.Close(); app.Play(new PlaybackRequest(ask.Id, episode)); }
            return Loadable(recall, r => Column(20, Stopped(r.Target, Play), Last(r, Play), Earlier(r)));
        });
    });
    /// <summary>Пункт меню; вспоминать нечего — null</summary>
    public static Item? Item(PlayTarget? target, string title) => target?.Recall == null ? null : new Item(L("Напомнить, что было"), () => Open(new RecallAsk(target.TitleId, title)), Ic.history);

    private static UIElement Stopped(PlayTarget t, Action<string?> play) {
        var note = Format.Join(" · ", t.EpisodeTitle is { } name && !Spoilers.Hides(t) ? L("«%@»", name) : null, t.Recall is { } at ? Format.LastSeen(at) : null);
        var go = PlayButton(Format.Play(t), () => play(t.EpisodeId), Ic.play, t.State == PlayState.Resume ? Format.Left(t.LeftMs) : null).Wide();
        // Продолжить — то, за чем пришли: Enter сразу включает
        go.Loaded += (_, _) => go.Focus(FocusState.Programmatic);
        return Column(14, Column(4, Txt(Format.Stopped(t), 17, Weight.Semi), note == null ? null : Txt(note, 14, color: Ink.Text2)), go);
    }
    private static UIElement? Last(Core.Recall r, Action<string?> play) {
        if (r.Episodes.Count == 0) return null;
        var e = r.Episodes[0];
        // Высоту по ширине задаём сами: до раскладки берём ту, что выйдет в окне обычной ширины
        var still = Picture(e.Still, 512, radius: Metrics.Radius).Size(height: 288);
        still.SizeChanged += (_, x) => { var h = Math.Round(x.NewSize.Width * 9 / 16); if (Math.Abs(still.Height - h) > 0.5) still.Height = h; };
        return Column(12, still, Name(e, 18), e.Overview is { } o ? Overview(o, 15, 12) : null, e.Available ? TextButton(L("Пересмотреть серию"), () => play(e.Id), Ic.replay, quiet: true) : null);
    }
    private static UIElement? Earlier(Core.Recall r) => r.Episodes.Count < 2 ? null : Column(18, [Head(L("До этого"), 15),
        .. r.Episodes.Skip(1).Select(e => Row(14, Picture(e.Still, 116, radius: Metrics.Radius).Size(116, 65).Top(), Column(4, Name(e, 15), e.Overview is { } o ? Overview(o, 14) : null).Top().Grow()))]);
    private static UIElement Name(Episode e, double size) => Column(2, Txt(L("%@ сезон, %@ серия", e.Season, e.Number), 13, color: Ink.Text3), e.Title is { } t ? Txt(t, size, Weight.Semi) : null);
}
