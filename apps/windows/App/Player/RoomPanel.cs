using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

/// <summary>Кто в комнате, приглашение, чат и выход</summary>
static class RoomPanel {
    /// <summary>Строка поверх видео: кого ждём или что связь прервалась</summary>
    public static FrameworkElement Note(Together t) => Live(() => {
        if (t.Room == null) return null;
        var text = !t.Linked ? L("Связь прервалась, подключаемся…") : t.Waits.Count > 0 ? L("Ждём: %@", string.Join(", ", t.Waits)) : null;
        return text == null ? null : PlayerScreen.Over(Row(10, Spin(16, Ink.Text1), Txt(text, 14, lines: 1).Max(420)), 0.72);
    }).Center().Top();

    /// <summary>Комнаты ещё нет. Входим — ждём её первое состояние</summary>
    public static FrameworkElement Begin(PlayerModel p) => Live(() => p.Together != null, joining => {
        if (joining) return LoadingView(160);
        var busy = new State<bool>();
        return Column(18, Txt(L("По\u00A0ссылке откроется то же место. Пауза, перемотка и\u00A0скорость — общие для всех."), 14, color: Ink.Text2),
            PlayButton(L("Смотреть вместе"), async () => { busy.Value = true; await p.StartRoom(); busy.Value = false; }, Ic.people).Wide().Wait(() => busy.Value)).Max(420).Left();
    });

    public static FrameworkElement Inside(PlayerModel p) {
        var t = p.Together!;
        // Только что открыли: следующее дело — позвать остальных
        var inviting = new State<bool>(Quiet(() => t.Room?.People.Count < 2 && t.IsHost));
        Effect(() => t.Room?.People.Count > 1, many => { if (many) inviting.Value = false; }, first: false);
        var g = new Grid { RowSpacing = 12, RowDefinitions = { new() { Height = GridLength.Auto }, new() { Height = GridLength.Auto }, new() { Height = GridLength.Auto }, new() { Height = new(1, GridUnitType.Star) } } };
        FrameworkElement[] all = [Top(p, t, inviting), Live(() => inviting.Value, on => on ? Invite(p, t) : null, fade: true), Txt(L("Связь прервалась, подключаемся…"), 13, color: Ink.Text2).ShowIf(() => !t.Linked), Chat.Make(t)];
        for (var i = 0; i < all.Length; i++) { Grid.SetRow(all[i], i); g.Children.Add(all[i]); }
        return g;
    }

    private static FrameworkElement Top(PlayerModel p, Together t, State<bool> inviting) {
        var people = new ScrollViewer {
            Content = Each(() => { var few = t.Room?.People.Count < 3; return (t.Room?.People ?? default).Select(x => (x, few)); }, x => x.x.Id, x => Member(t, x.x, x.few), 10, down: false).Mid(),
            HorizontalScrollMode = ScrollMode.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden, VerticalScrollMode = ScrollMode.Disabled, VerticalScrollBarVisibility = ScrollBarVisibility.Disabled, IsTabStop = false,
        };
        Press more = null!;
        more = SignButton(Ic.more, L("Комната"), () => Menu(more, Choices(p, t), end: true), 20, 40);
        return Row(4, people.Grow(), SignButton(() => Ic.personAdd, () => L("Позвать"), () => inviting.Value = !inviting.Value, () => inviting.Value), more);
    }
    private static IReadOnlyList<Item> Choices(PlayerModel p, Together t) => [
        new Item(L("Чат поверх видео"), Remembered.Lines.Flip) { On = Remembered.Lines.On },
        new Item(L("Стикеры на\u00A0экране"), Remembered.Stickers.Flip) { On = Remembered.Stickers.On },
        new Item(L("Звук стикеров"), Remembered.Loud.Flip) { On = Remembered.Loud.On },
        Item.Line,
        new Item(L("Смотреть отдельно"), p.LeaveRoom, Ic.exit),
        .. t.IsHost ? [new Item(L("Закрыть для всех"), () => Ask(L("Закрыть комнату для всех?"), null, new Item(L("Закрыть для всех"), () => _ = p.CloseRoom()) { Danger = true }), Ic.xCircle) { Danger = true }] : Array.Empty<Item>(),
    ];

    /// <summary>Нажатие на человека — пожаловаться или заблокировать; на себя — нечего</summary>
    private static UIElement Member(Together t, RoomPerson x, bool named) {
        var me = x.Id == t.Me;
        var face = Row(8, Avatar(x.Name, x.AvatarUrl, 28).Fade(x.Ready ? 1 : 0.5), named ? Txt(x.Name, 13, Weight.Medium, x.Ready ? Ink.Text2 : Ink.Text3, 1).Max(110) : null, x.Ready ? null : Spin(14));
        var items = me ? [] : Safety.Items(new Complaint(x.Id, x.Name, t.Id), () => t.Forget(x.Id));
        var label = $"{(me ? L("%@, это вы", x.Name) : x.Name)}, {(x.Ready ? L("на\u00A0месте") : L("загружается"))}";
        if (items.Count == 0) return face.Named(label).Tip(x.Name);
        Press b = null!;
        return b = new Press(() => Menu(b, items), face.Mid()) { MinHeight = 40, Padding = Pads(4, 0), Label = label, More = (e, at) => Menu(e, items, at) }.Tip(x.Name);
    }

    private static UIElement Invite(PlayerModel p, Together t) {
        var app = p.App;
        var (friends, called, busy, copied) = (new LiveList<Friend>(), new LiveList<string>(), new State<bool>(), new State<int>());
        // Друзей может не быть, а ссылка есть всегда
        Launch(async ct => { try { friends.Set((await p.Api.Get<FriendList>("/api/friends", ct: ct)).Sorted.Where(f => f.Here).OrderByDescending(f => f.Online)); } catch (ApiError) { } });
        IReadOnlyList<Friend> Free() => [.. friends.Where(f => t.Room?.People.Any(x => x.Id == f.Id) != true)];
        async void Call(Friend f) {
            if (busy.Value) return;
            busy.Value = true;
            try { await p.Api.Call("POST", $"/api/rooms/{t.Id}/invite", Wire.Body(("userId", f.Id))); called.Add(f.Id); } catch (ApiError e) { if (e is ApiError.Unauthorized) app.Handle(e); else p.Tell(e.Words()); } catch (OperationCanceledException) { }
            busy.Value = false;
        }
        UIElement Line(Friend f) => Row(12, FriendFace(f.Name, f.AvatarUrl, f.Online, 30), Txt(f.Name, 15, Weight.Medium, lines: 1).Grow(), Live(() => called.Contains(f.Id), yes => yes
            ? Row(6, Sign(Ic.check, 14, Ink.Text2), Txt(L("Позвали"), 13, color: Ink.Text2, lines: 1)) : TextButton(L("Позвать"), () => Call(f)).Also(b => { b.Label = L("Позвать: %@", f.Name); b.Margin = new(0); }))).Least(height: 46);
        async void Take() {
            if (t.Room is not { } r || !Chat.Copy(Core.Invite.Link(r, p.Api.Base).AbsoluteUri)) return;
            var own = ++copied.Value;
            await Task.Delay(2000);
            if (copied.Value == own) copied.Value = 0;
        }
        return Column(10, Scroll(Each(Free, f => f.Id, Line)).Max(height: 162).ShowIf(() => Free().Count > 0),
            Live(() => copied.Value > 0, yes => GhostButton(yes ? L("Ссылка скопирована") : L("Скопировать ссылку"), Take, yes ? Ic.check : Ic.link, compact: true)), Hair().As<FrameworkElement>().Margin(top: 2));
    }
    private static T As<T>(this UIElement e) where T : UIElement => (T)e;
}
