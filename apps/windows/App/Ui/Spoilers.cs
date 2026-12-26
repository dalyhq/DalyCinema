namespace DalyCinema.Ui;

/// <summary>«Без спойлеров»: у серии, которую ещё не видели, нет кадра, названия и описания, пока человек сам её не откроет</summary>
static class Spoilers {
    private static AppModel app => App.Now.Model;
    private static bool Strict => app.Me?.Settings.NoSpoilers == true;
    public static bool Hides(Episode e) => Strict && e.Unseen && !app.Revealed.Contains(e.Id) && e.Id != app.Player?.Session?.Episode?.Id;
    public static bool Hides(PlayTarget t) => Strict && t.Unseen && !app.Revealed.Contains(t.EpisodeId!);
    /// <summary>Серия, какой её можно показать</summary>
    public static Episode Safe(Episode e) => Hides(e) ? e.Bare : e;
    public static void Reveal(Episode e) { if (!app.Revealed.Contains(e.Id)) app.Revealed.Add(e.Id); }
    /// <summary>Пункт меню серии; серия и так открыта — его нет</summary>
    public static Item? RevealItem(Episode e) => Hides(e) ? new Item(L("Показать серию"), () => Reveal(e), Ic.eye) : null;
    /// <summary>Глазок поверх размытого кадра</summary>
    public static Press Eye(Episode e) => SignButton(Ic.eye, L("Показать серию %@", e.Number), () => Reveal(e), side: 48, color: Ink.Snow, fill: Ink.Of(Ink.Black(0.45)));
}
