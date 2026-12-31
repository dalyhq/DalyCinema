using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

/// <summary>Друзья: кто чем занят, приглашения и что они видят о нас</summary>
static class FriendsScreen {
    private static AppModel app => App.Now.Model;

    public static UIElement Make() {
        var (place, stack, home) = (Here<Place>(), Here<Stack>(), Owner.Now!);
        var list = new Loader<FriendList>(); var turn = new Turn(); var tries = new State<int>();
        Task Load(CancellationToken ct = default) => list.Load((api, c) => api.Get<FriendList>("/api/friends", ct: c).OrOld(), ct);
        // Кто что смотрит, меняется само. Экрана не видно — не спрашиваем
        Launch(() => place.Shown && App.Now.Window.Front ? (app.Revision, tries.Value) : ((int, int)?)null, async (k, ct) => { while (k != null) { await Load(ct); await Task.Delay(30_000, ct); } });

        // Одно дело за раз, после него список приходит заново
        void Do(Func<Api, Task> work) => turn.Go(async () => { if (app.Api is not { } api) return; await work(api); await Load(); });
        void Accept(FriendBrief p) => Do(async api => { await api.Send<FriendAnswer>("PUT", $"/api/friends/{p.Id}", Wire.Body()); app.Say(L("Теперь вы\u00A0друзья: %@", p.Name)); });
        void Drop(string id) => Do(api => api.Call("DELETE", $"/api/friends/{id}"));
        void Add() => home.Do(() => { AddFriend(list.Value?.Link, list.Value?.Provider).Closed += () => tries.Value++; });
        void Part(FriendBrief p) => home.Do(() => { AskPart(p.Name, list.Value?.Shared, () => Drop(p.Id)); });

        FriendList v() => list.Value!;
        return Screen(L("Друзья"), () => People.Ready(list, () => tries.Value++, () => Column(32,
            Live(() => Note(v()) is { } n ? Txt(n, 14, color: Ink.Text2).Margin(top: 8) : null),
            People.Group(() => v().Incoming, p => p.Id, p => People.Line(p.Name, p.AvatarUrl, note: Format.Ago(p.Since), actions: [
                PlayButton(L("Принять"), () => Accept(p), compact: true).Also(b => b.Label = $"{L("Принять")}: {p.Name}"), Quietly(L("Отклонить"), p.Name, () => Drop(p.Id))]), L("Хотят дружить")),
            Live(() => v().IsEmpty, empty => empty ? MessageView(Ic.people, L("Пока нет друзей"), L("Друзья видят, кто что смотрит, советуют кино и\u00A0зовут посмотреть вместе."), L("Добавить друга"), Add) : null),
            People.Group(() => v().Sorted, f => f.Id, f => People.Line(f.Name, f.AvatarUrl, f.Online, f.Status, f.Watching != null, () => stack.Open(new Route.Friend(f.Id, f.Name)), f.Watching?.RoomId is not { } room ? null
                : GhostButton(L("Присоединиться"), () => app.Go(() => app.Join(room)), compact: true).Also(b => b.Label = L("Присоединиться: %@", f.Name)))),
            People.Group(() => v().Away, p => p.Id, p => People.Line(p.Name, p.AvatarUrl, actions: Quietly(L("Убрать"), p.Name, () => Part(p))), L("Не на\u00A0этом сервере"),
                () => L("Дружите через %@, но\u00A0этот кинотеатр им не\u00A0открыт.", v().Provider ?? L("провайдер входа"))),
            People.Group(() => v().Outgoing, p => p.Id, p => People.Line(p.Name, p.AvatarUrl, note: Format.Ago(p.Since), actions: Quietly(L("Отозвать"), p.Name, () => Drop(p.Id))), L("Ждём ответа")),
            Column(0, Toggle(L("Друзья видят, что я\u00A0смотрю"), () => app.Me?.Settings.FriendsSee ?? true, on => app.Go(() => app.UpdateSettings(Wire.Body(("friendsSee", on)))), L("Что я\u00A0в\u00A0сети, что смотрю сейчас, мои просмотры и\u00A0что мне нравится.")),
                // Старый сервер о ней не знает: включать нечего
                Toggle(L("Приватная сессия"), () => app.Me?.Settings.PrivateSession == true, on => app.Go(() => app.UpdateSettings(Wire.Body(("privateSession", on)))), L("Пока включена, друзья не\u00A0видят, что вы\u00A0смотрите. История и\u00A0«Продолжить» остаются."))
                    .ShowIf(() => app.Me?.Settings.PrivateSession != null)))),
            () => SignButton(Ic.personAdd, L("Добавить друга"), Add).Margin(right: -10).ShowIf(() => list.Value != null), column: Metrics.Column);
    }
    /// <summary>В списке одинаковых кнопок чтению с экрана нужно имя</summary>
    private static Press Quietly(string text, string who, Action run) => TextButton(text, run, quiet: true).Also(b => b.Label = $"{text}: {who}");

    private static string? Note(FriendList v) => v.Shared switch {
        SharedFriends.Login => L("Чтобы друзья были общими с\u00A0другими приложениями, войдите через %@ на\u00A0сайте кинотеатра ещё раз и\u00A0разрешите доступ к\u00A0списку.", v.Provider ?? L("провайдер входа")),
        SharedFriends.Down => L("%@ не\u00A0отвечает, показываем последнее, что знаем.", v.Provider ?? L("провайдер входа")),
        _ => null,
    };
    public static Sheet AskPart(string name, SharedFriends? shared, Action part) => Ask(L("Убрать из друзей: %@?", name),
        (shared == SharedFriends.On ? L("Дружба закончится и\u00A0в\u00A0других приложениях. ") : "") + L("Уведомление об\u00A0этом не\u00A0придёт."), new Item(L("Убрать"), part) { Danger = true });

    /// <summary>Добавить друга: человек с этого сервера — по имени, любой другой — по ссылке</summary>
    private static Sheet AddFriend(string? link, string? provider) => Panel(L("Добавить друга"), _ => {
        var q = new State<string>(""); var found = new State<List<FoundPerson>?>(); var turn = new Turn();
        async Task Find(CancellationToken ct = default) {
            var text = q.Value.Trim();
            if (text.Length < 2 || app.Api is not { } api) return;
            List<FoundPerson> all = [.. await api.Get<Lossy<FoundPerson>>("/api/friends/search", [("q", text)], ct: ct)];
            // Пока отвечали, имя могли дописать
            if (!ct.IsCancellationRequested && text == q.Value.Trim()) found.Value = all;
        }
        Launch(() => q.Value.Trim(), async (text, ct) => { if (text.Length < 2) { found.Value = null; return; } await Task.Delay(250, ct); await Find(ct); });
        void Befriend(FoundPerson p) => turn.Go(async () => {
            if (app.Api is not { } api) return;
            var r = await api.Send<FriendAnswer>("PUT", $"/api/friends/{p.Id}", Wire.Body());
            app.Say(r.Relation == FriendRelation.Friend ? L("Теперь вы\u00A0друзья: %@", p.Name) : L("Запрос отправлен: %@", p.Name));
            await Find();
        });
        UIElement Answer(FoundPerson p) => p.Relation switch {
            FriendRelation.Friend => Txt(L("Уже друзья"), 13, color: Ink.Text3, lines: 1),
            FriendRelation.Outgoing => Txt(L("Ждём ответа"), 13, color: Ink.Text3, lines: 1),
            var r => GhostButton(r == FriendRelation.Incoming ? L("Принять") : L("Дружить"), () => Befriend(p), compact: true).Also(b => b.Label = $"{(r == FriendRelation.Incoming ? L("Принять") : L("Дружить"))}: {p.Name}"),
        };
        return Column(12, FieldLabel(L("Имя человека на\u00A0этом сервере")), Field(q, L("Имя"), plain: true, icon: Ic.search, focus: true),
            Txt(L("Никого с\u00A0таким именем нет"), 14, color: Ink.Text3).ShowIf(() => found.Value is { Count: 0 }),
            People.Group(() => found.Value ?? [], p => p.Id, p => People.Line(p.Name, p.AvatarUrl, actions: Answer(p))),
            link == null ? null : Column(10, FieldLabel(L("Кого здесь нет")), Txt(L("Отправьте ссылку: человек войдёт через %@ и\u00A0станет вашим другом сразу во\u00A0всех приложениях.", provider ?? L("сайт")), 14, color: Ink.Text2),
                GhostButton(L("Скопировать ссылку"), () => app.Say(People.Copy(d => d.SetText(link)) ? L("Ссылка скопирована") : L("Не удалось скопировать")), Ic.copy)).Margin(top: 14));
    }, 520);
}
