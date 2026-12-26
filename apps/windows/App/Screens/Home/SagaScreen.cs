using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Сага целиком: сколько посмотрено, какая часть следующая и все части по порядку</summary>
static class SagaScreen {
    public static UIElement Make(string id, string name) {
        var app = App.Now.Model;
        var saga = Loader.Of((a, ct) => a.Get<Saga>($"/api/sagas/{id}", ct: ct), () => app.Revision);
        return Live(() => saga.Value != null, ready => ready
            ? Screen(() => saga.Value!.Name, () => Loadable(saga, SagaParts.All), under: true)
            : Screen(name, () => Loadable(saga, _ => null)));
    }
}

static class SagaParts {
    private static double Share(Saga s) => (double)s.Watched / Math.Max(1, s.Total);
    public static Press Card(Saga saga) {
        var (app, stack) = (App.Now.Model, Here<Stack>());
        var next = saga.Next is { } n ? saga.Begun ? L("дальше «%@»", n.Item.Title) : L("начать «%@»", n.Item.Title) : null;
        void Go() => stack.Open(new Route.Saga(saga.Id, saga.Name));
        return MediaCard(saga.BackdropUrl ?? saga.PosterUrl, Metrics.Still, 16.0 / 9, saga.Name, Format.Join(" · ", saga.Seen, next), Go, Format.Join(". ", saga.Name, saga.Seen, next), more: (e, at) => Menu(e, [
            .. saga.Next?.Item is { Available: true, TitleId: { } id } d ? new[] { new Item(L("Смотреть «%@»", d.Title), () => app.Play(new PlaybackRequest(id)), Ic.play) } : [], new(L("Все части"), Go, Ic.numbers),
        ], at), overlay: saga.Begun ? ProgressLine(Share(saga)).Bottom().Margin(10, 0, 10, 10) : null);
    }

    public static UIElement All(Saga s) {
        var space = Here<Space>();
        // Кадр тот же, что у страницы тайтла; самой саги как тайтла на сервере нет
        var cover = new TitleCard("", Kind.Movie, s.Name, Poster: s.PosterUrl, Backdrop: s.BackdropUrl);
        return Column(16, Slides.Hero(cover, () => space.Height * (space.Compact ? 0.5 : 0.6), Head(s), 52),
            new Amid { Most = 940, Children = { Column(0, (s.Parts ?? []).Index().Select(p => Column(0, p.Index > 0 ? Hair() : null, Row(p.Item, p.Index + 1, p.Index == s.NextIndex)))) } }.Side());
    }
    private static UIElement Head(Saga s) {
        var (app, stack, space) = (App.Now.Model, Here<Stack>(), Here<Space>());
        var said = Kit.Row(14, s.Watched > 0 ? ProgressLine(Share(s)).Size(120, 3) : null, Txt(L("Сага · ") + (s.Next == null ? L("вы\u00A0посмотрели всё, что вышло") : char.ToLower(s.Seen[0]) + s.Seen[1..]), 14, color: Ink.Text2));
        if (s.Next is not { } n || s.NextIndex is not { } i) return said;
        var go = n.Item is { Available: true, TitleId: { } id } ? PlayButton(L("%@ часть %@", n.Progress > 0 ? L("Продолжить") : L("Смотреть"), i + 1), () => app.Play(new PlaybackRequest(id)), Ic.play) : GhostButton(L("Открыть часть %@", i + 1), () => stack.Open(n.Item));
        return Column(14, said, go.Bind(p => p.HorizontalAlignment = space.Compact ? HorizontalAlignment.Stretch : HorizontalAlignment.Left));
    }

    private static UIElement Row(SagaPart part, int number, bool next) {
        var (stack, space) = (Here<Stack>(), Here<Space>());
        var d = part.Item;
        // Когда ждать, если ещё не вышла
        var wait = d.Premiere?.When() ?? (part.Out || part.Date == null ? null : L("Выйдет %@", Premiere.Day(part.Date)));
        var state = part.Watched ? L("просмотрено") : next ? L("следующая") : d.Available || !part.Out ? null : L("нет на\u00A0сервере");
        var glance = new GlanceItem(TitleCard.From(d), d);
        return Live(() => space.Compact, compact => {
            var w = compact ? 60 : 80;
            var art = Box(Picture(d.PosterUrl ?? d.BackdropUrl, w, radius: Metrics.Radius), part.Progress > 0 ? ProgressLine(part.Progress).Bottom().Margin(5, 0, 5, 5) : null).Size(w, w * 1.5).Fade(part.Out ? 1 : 0.6);
            return new Press(() => stack.Open(d), Kit.Row(compact ? 12 : 20, Txt($"{number}", compact ? 17 : 22, Weight.Semi, next ? Ink.Amber : Ink.Text3, 1, digits: true).Least(width: 22).Also(t => t.TextAlignment = TextAlignment.Right), art,
                Column(4, Txt(d.Title, 16, Weight.Semi, lines: 2), Txt(Format.Join(" · ", d.Year?.ToString(), wait ?? (part.Watched ? null : state)) ?? "", 13, color: Ink.Text3, lines: 1), !compact && d.Overview is { } o ? Txt(o, 14, color: Ink.Text2, lines: 2) : null).Grow(),
                part.Watched ? Sign(Ic.checkCircleFill, 22, Ink.Text3) : d.Available ? Sign(Ic.playCircle, 22, next ? Ink.Text1 : Ink.Text3) : null)) {
                Padding = Pads(12, 12), Margin = new(-12, 0, -12, 0), Label = Format.Join(", ", L("Часть %@", number), d.Title, d.Year?.ToString(), wait, state), More = (e, at) => GlanceMenu.Show(e, glance, at),
            };
        });
    }
}
