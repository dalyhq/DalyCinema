using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;

namespace DalyCinema.Ui;

/// <summary>Скачанное на компьютер</summary>
static class DownloadsScreen {
    private static AppModel app => App.Now.Model;
    private static Downloads store => app.Downloads;

    public static UIElement Make() => Make(false);
    /// <summary>Сервера нет, и кроме этого экрана показать нечего: у него свой стек, как у раздела</summary>
    public static UIElement Alone() {
        var stack = new Stack(() => Make(true)) { Front = true };
        stack.Begin();
        return stack.View.ShowIf(() => app.Player == null);
    }

    private static UIElement Make(bool alone) => Screen(L("Загрузки"), () => Column(0, alone ? Lost() : null, Live(() => store.Listed, any => any ? Column(0, Groups(), Rules())
        : MessageView(Ic.download, L("Здесь будет скачанное"), L("Кнопка «Скачать»\u00A0— на\u00A0странице фильма и\u00A0у\u00A0каждой серии. Смотреть можно и\u00A0без сети.")))), column: Metrics.Column);

    private static Flex Lost() {
        var busy = new State<bool>();
        async Task Try() { busy.Value = true; try { await store.Again(); } finally { busy.Value = false; } }
        // Сервер вернётся — приложение откроется само и на том же месте
        Launch(async ct => { while (true) { await Task.Delay(15_000, ct); await store.Again(); } });
        return Row(10, Sign(Ic.offline, 18, Ink.Text2), Txt(L("Нет связи с\u00A0сервером"), 14, color: Ink.Text2).Grow(), TextButton(L("Повторить"), () => app.Go(Try)).Wait(() => busy.Value)).Least(height: 48);
    }

    /// <summary>Что в списке стоит и как подписано. Ход загрузки сюда не входит: строки не строятся заново от каждого мегабайта</summary>
    private sealed record Part(string Id, string Title, bool Film, int? Season, int Count, bool Apart);
    private static UIElement Groups() => Each(() => {
        var all = new List<Part>();
        foreach (var g in Offline.Groups(store.Items)) {
            var film = g.Items[0].Episode == null;
            // Единственный сезон называем один раз, а не у каждой серии. Фильм после серий — уже не их список
            all.Add(new(g.Id, g.Card.Title, film, g.Items.Select(d => d.Episode?.Season).Distinct().ToList() is [var only] ? only : null, g.Items.Count, film && all.Count > 0 && !all[^1].Film));
        }
        return all;
    }, p => p.Id, p => p.Film ? Line(p.Id, false).Margin(top: p.Apart ? 20 : 0) : Column(0, Title(p), Each(() => Of(p.Id).Select(d => d.Id), id => id, id => Line(id, p.Season == null))));
    private static IEnumerable<SavedVideo> Of(string title) => Offline.Groups(store.Items).FirstOrDefault(g => g.Id == title)?.Items ?? [];

    private static Flex Title(Part p) {
        Press more = null!;
        more = SignButton(Ic.more, L("Удалить все серии"), () => Menu(more, [new Item(L("Удалить все серии"), () => store.Remove(Of(p.Id).Select(d => d.Id)), Ic.trash) { Danger = true }], end: true), color: Ink.Text2);
        return Row(12, Column(2, Head(p.Title, 18, lines: 2), Txt(Format.Join(" · ", p.Season is { } n ? L("%@ сезон", n) : null, Format.Episodes(p.Count))!, 13, color: Ink.Text3)).Grow(), more).Margin(top: 14, bottom: 4);
    }

    /// <summary>`named` — сезонов несколько, и у серии назван свой</summary>
    private static Flex Line(string id, bool named) {
        if (Quiet(() => store.Find(id)) is not { } last) return Column(0);
        // Удалённая строка доживает до перестройки списка со своим последним содержимым
        SavedVideo Now() => last = store.Find(id) ?? last;
        bool Hidden(SavedVideo d) => app.Settings?.NoSpoilers == true && d is { Watched: false, PositionMs: 0, Episode: { Unseen: true } e } && !app.Revealed.Contains(e.Id);
        string Name(SavedVideo d) => d.Episode is { } e ? (named ? $"S{e.Season} · " : "") + Format.Heading(Hidden(d) ? e.Bare : e) : d.Card.Title;
        var film = last.Episode == null;
        var (w, h) = film ? (64d, 96d) : (128d, 72d);
        // Картинка появляется на диске по ходу загрузки: проверяем, когда сменилось состояние, а не на каждый процент
        var face = Memo(() => (Now().State, Hidden(Now())));
        var done = Memo(() => Now().State == SavedState.Done);
        var still = Box(Picture(() => { var (_, hide) = face.Value; return Quiet(() => store.Picture(last, hide)); }, w, radius: Metrics.Radius),
            Plate(Sign(Ic.play, 16, Ink.Snow).Center().Mid(), Ink.Of(Ink.Black(0.5)), 16).Size(32, 32).Center().Mid().ShowIf(() => done.Value),
            Live(() => Math.Round(Now().Progress, 2), p => p <= 0 ? null : ProgressLine(p).Bottom().Margin(6, 0, 6, 6))).Size(w, h);
        var name = Txt("", 15, Weight.Semi, lines: 2).Bind(t => { var d = Now(); t.Text = Name(d); t.Foreground = d is { Watched: true, PositionMs: 0 } ? Ink.Text2 : Ink.Text1; });
        Press p = null!;
        void Open(Windows.Foundation.Point? at) => new Owner().Do(() => Menu(p, DownloadParts.Actions(last), at));
        p = new Press(() => { if (last.State == SavedState.Done) app.Play(new PlaybackRequest(last.Card.Id, last.Episode?.Id)); else Open(null); },
            Row(14, still, Column(3, name, Txt(() => Offline.Status(Now(), store.Held), 13, color: Ink.Text3, lines: 3, digits: true)).Grow())) { Padding = Pads(12, 6), More = (_, at) => Open(at) };
        p.Bind(x => { x.Label = Name(Now()); AutomationProperties.SetItemStatus(x, Offline.Status(Now(), store.Held)); });
        return Row(4, p.Grow(), DownloadParts.Mark(id)).Margin(left: -12, right: -8);
    }

    private static Flex Rules() => Column(0,
        Toggle(L("Удалять просмотренное"), () => store.DropWatched, on => store.DropWatched = on),
        Row(12, Txt(() => Format.Join(" · ", L("Занято %@", Format.Size(store.UsedBytes)), store.FreeBytes is { } free ? L("свободно %@", Format.Size(free)) : null)!, 13, color: Ink.Text3, digits: true).Grow(),
            TextButton(L("Удалить всё"), () => Ask(L("Удалить всё скачанное?"), null, new Item(L("Удалить"), () => store.Remove(store.Items.Select(d => d.Id))) { Danger = true }), quiet: true)).Least(height: 54)).Margin(top: 20);
}
