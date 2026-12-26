using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;

namespace DalyCinema.Ui;

static class NoticesScreen {
    private static AppModel app => App.Now.Model;

    public static UIElement Make() {
        var (inbox, place, stack) = (app.Inbox, Here<Place>(), Here<Stack>());
        var tries = new State<int>();
        Launch(() => place.Shown ? tries.Value : (int?)null, async (k, _) => { if (k != null) await inbox.Refresh(app); });
        void Go(Notice n) {
            app.Go(() => inbox.Read(app, [n.Id]));
            if (app.RouteOf(n.Href, n.Kind) is { } r) { stack.Open(r); return; }
            // Чужой адрес с сервера никуда не ведёт
            if (n.Kind != NoticeKind.Invite && n.Href.StartsWith('/') && !n.Href.StartsWith("//")) OpenPage(app.Api?.Resolve(n.Href)?.AbsoluteUri);
        }
        // Прочитанное меняет только точку: строка остаётся той же, и «назад» возвращает фокус на неё
        bool Fresh(string id) => inbox.Items?.Any(n => n.Id == id && !n.Read) == true;
        return Screen(L("Уведомления"), () => Live(() => inbox.Items != null, here => here
            ? Column(0, Live(() => inbox.Items is { Count: 0 } ? MessageView(Ic.bell, L("Новостей пока нет")) : null), Each(() => (inbox.Items ?? []).Select(n => n with { Read = false }), n => n.Id, n => Line(n, () => Fresh(n.Id), () => Go(n))))
            : Live(() => inbox.Error is { } e ? FailView(e, () => tries.Value++) : LoadingView())),
            () => TextButton(L("Прочитать все"), () => app.Go(() => inbox.Read(app)), quiet: true).ShowIf(() => inbox.Unread > 0), column: Metrics.Column);
    }

    private static UIElement Line(Notice n, Func<bool> fresh, Action open) {
        var title = Txt(n.Title, 15, Weight.Semi);
        var art = n.Image != null ? Picture(n.Image, 44, radius: 4) : Box(Plate(null, Ink.Ink2, 4), Sign(Icon(n.Kind), 22, Ink.Text2).Center().Mid());
        return Column(0, new Press(open, Row(14, art.Size(44, 62).Top(), Column(3, title, n.Text.Length == 0 ? null : Txt(n.Text, 14, color: Ink.Text2), Txt(Format.Ago(n.At), 12, color: Ink.Text3)).Top().Grow(),
            Plate(null, Ink.Amber, 4).Size(8, 8).Top().Margin(top: 6).ShowIf(fresh))) { Label = Format.Join(". ", n.Title, n.Text, Format.Ago(n.At)), Padding = Pads(People.Out, 12), Margin = new(-People.Out, 0, -People.Out, 0) }
            .Bind(p => { var on = fresh(); title.Foreground = on ? Ink.Text1 : Ink.Text2; AutomationProperties.SetItemStatus(p, on ? L("новое") : ""); }), Hair());
    }
    private static string Icon(NoticeKind k) => k switch {
        NoticeKind.Episode => Ic.playCircle, NoticeKind.Available => Ic.checkCircle, NoticeKind.Request => Ic.hand, NoticeKind.Approved => Ic.like, NoticeKind.Declined => Ic.xCircle, NoticeKind.Problem => Ic.alert,
        NoticeKind.Friend => Ic.personAdd, NoticeKind.Invite => Ic.people, NoticeKind.Advice => Ic.send, NoticeKind.Released => Ic.film, _ => Ic.bell,
    };
}
