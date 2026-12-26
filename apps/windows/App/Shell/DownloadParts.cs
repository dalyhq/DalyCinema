using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Path = Microsoft.UI.Xaml.Shapes.Path;

namespace DalyCinema.Ui;

/// <summary>Скачать, ход и «скачано» — на странице тайтла, у серии и в списке загрузок</summary>
static class DownloadParts {
    private static AppModel app => App.Now.Model;
    private static Downloads store => app.Downloads;
    private const string Usual = "offlineQuality";
    /// <summary>Окна и меню живут сами по себе: кнопка, из которой их открыли, успеет построиться заново, пока в них выбирают</summary>
    private static void Free(Action work) => new Owner().Do(work);

    /// <summary>Кнопка «Скачать» на странице тайтла: загрузка, ход, скачано. Нельзя — места не занимает</summary>
    public static UIElement Button(TitleModel model, TitleCard card) {
        var (space, stack) = (Here<Space>(), Here<Stack>());
        SavedVideo? Film() => card.Kind == Kind.Movie ? store.Item(card.Id, null) : null;
        IReadOnlyList<Episode> Season() => model.Season is { } n ? model.Episodes[n] ?? [] : [];
        // Серия, на которой остановились, а если она уже здесь — следующая за ней
        var next = Memo(() => {
            var list = Season().Where(e => e.Available).ToList();
            var at = Math.Max(0, list.FindIndex(e => e.Id == model.Value?.Rest.Target?.EpisodeId));
            return list.Skip(at).Concat(list.Take(at)).FirstOrDefault(e => store.Item(card.Id, e.Id) == null);
        });
        // Сезон скачан целиком: дальше — к скачанному
        var full = Memo(() => card.Kind != Kind.Movie && next.Value == null && Season().Any(e => store.Item(card.Id, e.Id) != null));
        string Text() => Film()?.State switch {
            null => full.Value ? L("Загрузки") : L("Скачать"), SavedState.Done => L("Скачано"), SavedState.Failed => L("Не\u00A0вышло"), SavedState.Paused => L("Пауза"), _ => L("Качается"),
        };
        void Run(Press p, Windows.Foundation.Point? at = null) {
            if (Film() is { } d) Free(() => Menu(p, Actions(d), at));
            else if (full.Value) stack.Open(new Route.Downloads());
            else if (card.Kind == Kind.Movie || next.Value != null) Sheet(card, next.Value, Season());
        }
        return Live(() => app.Me?.Offline == true && model.Value?.Available == true ? space.Compact : (bool?)null, k => {
            if (k is not { } compact) return null;
            // Одна кнопка на все состояния: начали качать — фокус остаётся на ней
            var side = compact ? 24 : 20;
            var icon = Box(Sign(Ic.download, side).Center().Mid().ShowIf(() => Film() == null), Ring(Film).ShowIf(() => Film() != null)).Size(24, 24).Center();
            Press p = null!;
            p = compact ? new Press(() => Run(p), Column(5, icon, Txt(Text, 12, Weight.Medium, Ink.Text2, 1, middle: true)).Mid()) { MinHeight = 60 }
                : new Press(() => Run(p), icon.Mid()) { Fill = Ink.Fill2, Radius = 25, Width = 50, Height = 50, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center };
            return p.Bind(x => {
                x.Label = Text(); x.On = Film() != null || card.Kind == Kind.Movie || full.Value || next.Value != null;
                if (!compact) x.Tip(Text());
                AutomationProperties.SetItemStatus(x, Film() is { } d ? Offline.Status(d, store.Held) : "");
            });
        });
    }

    /// <summary>Знак у серии: качается или скачана. Нажали — что с ней сделать; не скачивали — места не занимает</summary>
    public static UIElement Mark(string titleId, Episode episode) => Live(() => store.Item(titleId, episode.Id) != null, on => on ? Mark(SavedVideo.IdOf(titleId, episode.Id)) : null);
    public static Press Mark(string id) {
        Press p = null!;
        void Open(Windows.Foundation.Point? at) { if (store.Find(id) is { } d) Free(() => Menu(p, Actions(d), at, end: at == null)); }
        p = new Press(() => Open(null), Ring(() => store.Find(id)).Center().Mid()) { Radius = 20, Width = 40, Height = 40, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center, More = (_, at) => Open(at) };
        return p.Bind(x => { var s = store.Find(id) is { } d ? Offline.Status(d, store.Held) : ""; x.Label = s; x.Tip(s); });
    }

    /// <summary>Пункт меню серии: «Скачать», а начатую — остановить, продолжить или убрать</summary>
    public static Item? Item(TitleModel model, TitleCard card, Episode e) => app.Me?.Offline != true ? null
        : store.Item(card.Id, e.Id) is { } d ? Actions(d)[0]
        : e.Available ? new Item(L("Скачать"), () => Sheet(card, e, []), Ic.download) : null;

    /// <summary>Что сделать с начатым и скачанным; первым — самое частое</summary>
    public static IReadOnlyList<Item> Actions(SavedVideo d) {
        Item Drop(string text, string icon) => new(text, () => store.Remove([d.Id]), icon) { Danger = true };
        return d.State switch {
            SavedState.Done => [Drop(L("Удалить с\u00A0устройства"), Ic.trash)],
            SavedState.Paused or SavedState.Failed => [new Item(d.State == SavedState.Paused ? L("Продолжить") : L("Попробовать снова"), () => store.Resume(d.Id), Ic.refresh), Drop(L("Отменить"), Ic.close)],
            _ => [new Item(L("Пауза"), () => store.Pause(d.Id), Ic.pause), Drop(L("Отменить"), Ic.close)],
        };
    }

    /// <summary>Кольцо хода; у готового — отметка</summary>
    private static Grid Ring(Func<SavedVideo?> video) {
        const double mid = 12, far = 9.75, thick = 2.5;
        var arc = new ArcSegment { Size = new(far, far), SweepDirection = SweepDirection.Clockwise };
        var line = new Path {
            Data = new PathGeometry { Figures = new() { new PathFigure { StartPoint = new(mid, mid - far), Segments = new() { arc } } } },
            Stroke = Ink.Amber, StrokeThickness = thick, StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round,
        };
        var (whole, inside) = (Sign(Ic.checkCircleFill, 22).Center().Mid(), Sign(Ic.down, 10).Center().Mid());
        var ring = Box(new Ellipse { Width = 22, Height = 22, Stroke = Ink.Fill3, StrokeThickness = thick }.Center().Mid(), line, inside);
        return Box(whole, ring).Size(24, 24).Bind(_ => {
            if (video() is not { } d) return;
            var ended = d.State is SavedState.Done or SavedState.Failed;
            (whole.Visibility, ring.Visibility) = ended ? (Visibility.Visible, Visibility.Collapsed) : (Visibility.Collapsed, Visibility.Visible);
            whole.Icon = d.State == SavedState.Failed ? Ic.alert : Ic.checkCircleFill; whole.Color = d.State == SavedState.Failed ? Ink.Text1 : Ink.Text2;
            inside.Icon = d.State == SavedState.Paused ? Ic.pause : Ic.down;
            // Полный круг дугой не рисуется: начало совпало бы с концом
            var a = Math.Min(d.Fraction, 0.9999) * Math.Tau;
            arc.Point = new(mid + far * Math.Sin(a), mid - far * Math.Cos(a)); arc.IsLargeArc = a > Math.PI;
            line.Visibility = a > 0 ? Visibility.Visible : Visibility.Collapsed;
        });
    }

    /// <summary>Качество и озвучка перед скачиванием: уже отмечены обычные. `season` — предложить и весь сезон</summary>
    private static void Sheet(TitleCard card, Episode? e, IReadOnlyList<Episode> season) => Free(() => {
        var left = season.Where(x => x.Available && store.Item(card.Id, x.Id) == null).ToList();
        Panel(e != null && left.Count <= 1 ? L("Серия %@", e.Number) : card.Title, s => {
            var options = Loader.Of(async (api, ct) => await api.Send<OfflineOptions>("POST", "/api/offline/options", Wire.Node(new OfflineOrder(card.Id, e?.Id, Caps: await store.Caps())), Api.Patient, ct));
            return Live(() => (options.Value, options.Error), k => k.Value is { } o ? Choose(s, card, e, left, o) : k.Error is { } why ? MessageView(Ic.download, L("Скачать пока нельзя"), why.Sentence(), L("Повторить"), options.Again, 240) : LoadingView(240));
        }, 460, scroll: false);
    });
    private static Grid Choose(Sheet s, TitleCard card, Episode? e, List<Episode> left, OfflineOptions o) {
        var usual = Enum.GetValues<Quality>().Where(q => q.Raw() == app.Prefs[Usual]).Select(q => (Quality?)q).FirstOrDefault() ?? app.Settings?.Quality;
        var (whole, size, audio) = (new State<bool>(), new State<OfflineOptions.Size?>(o.Qualities.FirstOrDefault(q => q.Quality == usual) ?? o.Qualities.FirstOrDefault()), new State<string?>(o.AudioTrackId));
        // Заголовок подписан к своим строкам: чтение с экрана ходит по ним
        static Flex Part(string title, params IEnumerable<UIElement> rows) => Column(0, [Head(title, 15).Margin(bottom: 4), .. rows]).Margin(bottom: 18);
        var rows = Column(0,
            e == null || left.Count < 2 ? null : Part(L("Что"), Choice(Format.Heading(Spoilers.Safe(e)), null, () => !whole.Value, () => whole.Value = false), Choice(L("Весь сезон"), Format.Episodes(left.Count), () => whole.Value, () => whole.Value = true)),
            Part(L("Качество"), o.Qualities.Select(q => Choice(q.Quality == Quality.Original ? L("Исходное, %@p", q.Height) : Format.Quality(q.Quality), About(q.SizeBytes), () => size.Value == q, () => size.Value = q))),
            o.Audio.Count < 2 ? null : Part(L("Озвучка"), o.Audio.Select(a => Choice(Format.AudioName(a), Format.AudioMeta(a), () => audio.Value == a.Id, () => audio.Value = a.Id, under: true))));
        var go = Live(() => (many: whole.Value, size.Value), k => PlayButton(k.many ? L("Скачать %@", Format.Episodes(left.Count)) : L("Скачать"), () => {
            if (k.Value is not { } q) return;
            app.Prefs[Usual] = q.Quality.Raw();
            IEnumerable<Episode?> what = k.many ? left : new Episode?[] { e };
            store.Add(card, what, q.Quality, audio.Value);
            s.Close();
        }, note: k.Value == null ? null : About(k.Value.SizeBytes * (k.many ? left.Count : 1))).Wide().Also(p => p.On = k.Value != null));
        // Озвучек бывает много: кнопка остаётся на виду
        var g = new Grid { RowDefinitions = { new() { Height = new(1, GridUnitType.Star) }, new() { Height = GridLength.Auto } } };
        Grid.SetRow(go, 1);
        g.Children.Add(Scroll(rows.Margin(12, 0, 12, 0)).Margin(-12, 0, -12, 0)); g.Children.Add(go.Margin(top: 12));
        return g;
    }
    private static string About(long bytes) => $"≈{Format.Nb}{Format.Size(bytes)}";
    /// <summary>Строка выбора. `under` — подробности длинные и идут второй строкой</summary>
    private static Press Choice(string name, string? meta, Func<bool> on, Action pick, bool under = false) {
        if (meta is "") meta = null;
        var check = Sign(Ic.check, 18, Ink.Amber);
        return new Press(pick, Row(12, Column(1, Txt(name, 15, lines: 2), !under || meta == null ? null : Txt(meta, 13, color: Ink.Text3, lines: 2)).Grow(), under || meta == null ? null : Txt(meta, 14, color: Ink.Text3, lines: 1, digits: true), check).Mid()) { MinHeight = 46, Padding = Pads(12, 6), Margin = new(-12, 0, -12, 0), Label = Format.Join(", ", name, meta) }
            // Место под галочкой постоянное: строки не дёргаются
            .Bind(p => { var x = on(); check.Opacity = x ? 1 : 0; AutomationProperties.SetItemStatus(p, x ? L("Выбрано") : ""); });
    }
}
