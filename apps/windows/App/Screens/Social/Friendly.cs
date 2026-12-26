using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Documents;

namespace DalyCinema.Ui;

static class Friendly {
    private static AppModel app => App.Now.Model;

    /// <summary>«Посоветовать другу»: кому и пара слов</summary>
    public static void Advise(TitleCard card) => People.Apart(() => {
        Panel(L("Посоветовать другу"), _ => {
            var list = Loader.Of((api, ct) => api.Get<FriendList>("/api/friends", ct: ct).OrOld());
            var note = new State<string>(""); var sent = new LiveList<string>(); var turn = new Turn();
            void Send(Friend f) {
                if (sent.Contains(f.Id)) return;
                turn.Go(async () => {
                    if (app.Api is not { } api) return;
                    await api.Call("POST", $"/api/friends/{f.Id}/advice", Wire.Filled(("titleId", card.Id), ("note", note.Value.Trim() is { Length: > 0 } s ? s : null)));
                    sent.Add(f.Id);
                });
            }
            return Column(14, Txt(card.Title, 19, Weight.Semi), Live(() => {
                if (list.Value == null) return list.Error is { } e ? FailView(e, list.Again) : LoadingView(120);
                var friends = list.Value.Friends.Where(f => f.Here).ToList();
                return friends.Count == 0 ? Txt(L("Пока некому советовать: добавьте друзей в\u00A0настройках."), 14, color: Ink.Text2)
                    : Column(14, Field(note, L("Записка"), L("Пара слов, если хочется"), 200), Column(0, friends.Select(f => Column(0, Hair(), People.Line(f.Name, f.AvatarUrl, f.Online, actions: SendButton(f, () => sent.Contains(f.Id), () => Send(f)))))));
            }));
        }, 520);
    });
    /// <summary>Одна и та же кнопка до и после: замени её словом — и клавиатура потеряла бы место</summary>
    private static Press SendButton(Friend f, Func<bool> done, Action run) =>
        new Press(run, Row(8, Sign(Ic.check, 16).ShowIf(done), Txt(() => done() ? L("Отправлено") : L("Отправить"), 14, Weight.Semi, lines: 1)).Center().Mid()) { Lit = Lit.Ring, Radius = 10, MinHeight = 38, Padding = Pads(16, 6), VerticalAlignment = VerticalAlignment.Center }
            .Bind(p => { p.Fill = done() ? Ink.Fill1 : Ink.Fill2; p.Label = $"{(done() ? L("Отправлено") : L("Отправить"))}: {f.Name}"; });

    /// <summary>
    /// Кто из друзей смотрел: одна тихая строка на странице тайтла, по нажатию — меню с каждым. Друзья приходят позже страницы,
    /// поэтому строка есть всегда, а пустая не занимает места
    /// </summary>
    public static UIElement? OnTitle(TitleModel model) {
        var stack = Here<Stack>();
        return Live(() => {
            var list = model.Friends;
            if (list.Count == 0) return null;
            var words = Txt("", 14, color: Ink.Text2, lines: 1);
            if (Score.Friends(list) is { } score) {
                words.Inlines.Add(new Run { Text = Format.Rating(score.Value), FontWeight = Weight.Semi, FontFamily = Weight.Face(Weight.Semi), Foreground = Ink.Text1 });
                words.Inlines.Add(new Run { Text = $" {score.Name ?? L("друзья")}" });
            } else words.Text = TitleFriend.Brief(list);
            var faces = Row(-7, list.Take(3).Select(f => Plate(Avatar(f.Name, f.AvatarUrl, 20), Ink.Night, 12, new(1.5))));
            Press p = null!;
            return p = new Press(() => Menu(p, [.. list.Select(f => new Item(Format.Join(", ", $"{f.Name}: {f.Status}", f.Score is { } n ? L("оценка %@", n) : null)!, () => stack.Open(new Route.Friend(f.Id, f.Name)), Icon(f)))]), Row(7, faces, words).Mid()) {
                Label = TitleFriend.Line(list), Radius = 8, MinHeight = 32, Padding = Pads(6, 2), Margin = new(-6, 0, -6, 0), HorizontalAlignment = HorizontalAlignment.Left,
            };
        });
    }
    private static string Icon(TitleFriend f) => f.Liked > 0 ? Ic.like : f.Liked < 0 ? Ic.dislike : f.State switch { FriendState.Planned => Ic.bookmark, FriendState.Watching => Ic.playCircle, _ => Ic.checkCircle };
}
