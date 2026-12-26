namespace DalyCinema.Ui;

static class Safety {
    private static AppModel app => App.Now.Model;

    /// <summary>
    /// «Пожаловаться» и «Заблокировать» для меню человека, реплики и стикера; старый сервер не умеет или это мы сами — пусто.
    /// `done` — человека заблокировали: пора убрать его с экрана
    /// </summary>
    public static IReadOnlyList<Item> Items(Complaint about, Action? done = null) => app.Me is not { Safety: true } me || about.UserId == me.Id ? [] : [
        new Item(L("Пожаловаться…"), () => People.Apart(() => { Report(about); }), Ic.report),
        new Item(L("Заблокировать…"), () => People.Apart(() => { Block(about, done); }), Ic.block) { Danger = true },
    ];

    private static Sheet Report(Complaint c) => Ask(L("Пожаловаться: %@", c.Name), L("Жалобу увидит администратор сервера."), [.. Enum.GetValues<ComplaintReason>().Select(r => new Item(Complaint.Title(r), () => app.Go(async () => {
        if (app.Api is not { } api) return;
        await api.Call("POST", "/api/reports", c.Body(r));
        app.Say(L("Жалоба отправлена администратору"));
    })))]);
    private static Sheet Block(Complaint c, Action? done) => Ask(L("Заблокировать: %@?", c.Name), L("Вы\u00A0не\u00A0увидите его сообщений, а\u00A0он не\u00A0сможет дружить и\u00A0звать вас. Вернуть можно в\u00A0настройках аккаунта."), new Item(L("Заблокировать"), () => app.Go(async () => {
        if (app.Api is not { } api) return;
        await api.Call("PUT", $"/api/blocks/{c.UserId}");
        app.Say(L("Заблокировано: %@", c.Name));
        done?.Invoke();
    })) { Danger = true });
}
