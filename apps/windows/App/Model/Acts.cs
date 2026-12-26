namespace DalyCinema;

/// <summary>Заявки, слежение и «сообщить, когда выйдет»: одно и то же со страницы тайтла, из списка заявок и из меню карточки</summary>
static class Acts {
    /// <summary>Дело, после которого меняются страницы: при ошибке говорит о ней сам</summary>
    public static async Task<bool> Act(this AppModel app, string? done, Func<Api, Task> work) {
        if (app.Api is not { } api) return false;
        try { await work(api); } catch (ApiError e) { app.Handle(e); return false; }
        if (done != null) app.Say(done);
        app.Touch();
        return true;
    }
    public static Task<bool> Ask(this AppModel app, string titleId, IReadOnlyCollection<int> seasons, string note) =>
        app.Act(L("Попросили. Ответ появится на\u00A0странице тайтла"), a => a.Call("POST", "/api/requests", Wire.Filled(("titleId", titleId), ("seasons", seasons.Count > 0 ? seasons : null), ("note", note.Length > 0 ? note : null))));
    public static Task<bool> Cancel(this AppModel app, TitleRequest r) => app.Act(L("Заявка отменена"), a => a.Call("DELETE", $"/api/requests/{r.Id}"));
    public static Task<bool> Approve(this AppModel app, TitleRequest r, FollowAction action = FollowAction.Download) => app.Act(L("«%@»: ищем раздачу", r.Title.Title), a => a.Call("POST", $"/api/requests/{r.Id}/approve", Wire.Body(("action", action))));
    public static Task<bool> Decline(this AppModel app, TitleRequest r, string why = "") => app.Act(L("«%@»: заявка отклонена", r.Title.Title), a => a.Call("POST", $"/api/requests/{r.Id}/decline", Wire.Filled(("reason", why.Length > 0 ? why : null))));

    // Профиль выбирают на сайте: здесь его только не теряем
    public static Task<bool> Follow(this AppModel app, string titleId, FollowMode mode, int? season, FollowAction action, string? profile) =>
        app.Act(L("Следим. Найдём и\u00A0добавим сами"), a => a.Call("PUT", $"/api/titles/{titleId}/follow", Wire.Filled(("mode", mode), ("action", action), ("season", mode == FollowMode.Season ? season : null), ("profileId", profile))));
    public static Task<bool> Unfollow(this AppModel app, string titleId) => app.Act(L("Больше не\u00A0следим"), a => a.Call("DELETE", $"/api/titles/{titleId}/follow"));
    public static async Task SearchNow(this AppModel app, string titleId) {
        if (app.Api is not { } api) return;
        try { var r = await api.Send<FollowSearch>("POST", $"/api/titles/{titleId}/follow/search", timeout: Api.Patient); app.Say(r.Message.Length > 0 ? r.Message : L("Поискали")); app.Touch(); } catch (ApiError e) { app.Handle(e); }
    }

    // Сообщить, когда выйдет

    public static bool Waiting(this AppModel app, string? id, Premiere p) => (id != null ? app.Waits[id] : null) ?? p.Waiting;
    /// <summary>Только весть: сам фильм не ищется и не скачивается</summary>
    public static async Task ToggleWait(this AppModel app, string id, Premiere p) {
        var on = !app.Waiting(id, p);
        try {
            if (app.Api is { } api) await api.Call(on ? "PUT" : "DELETE", $"/api/titles/{id}/wait");
            app.Waits[id] = on;
            app.Say(!on ? L("Сообщать не\u00A0будем") : app.Me?.Has(f => f.Downloads) == false ? L("Сообщим, когда выйдет") : L("Сообщим, когда выйдет в\u00A0хорошем качестве. Сам фильм не\u00A0скачается"));
        } catch (ApiError e) { app.Handle(e); }
    }
    public static async Task ToggleWait(this AppModel app, DiscoverItem d) { if (d.Premiere is { } p) try { await app.ToggleWait(await app.Adopt(d), p); } catch (ApiError e) { app.Handle(e); } }
}
