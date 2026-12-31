namespace DalyCinema;

enum SettingsPart { Watching, Sound, Devices, Account }

/// <summary>Маршрут внутри раздела: `Here&lt;Stack&gt;().Open(new Route.Title(id))`</summary>
abstract record Route {
    /// <summary>Вид экрана без номеров и названий: для сообщения о проблеме</summary>
    public string Kind => this is Part p ? "settings-" + Steps.Word($"{p.Which}") : Steps.Word(GetType().Name);
    public sealed record Title(string Id, TitleCard? Card = null) : Route;
    /// <summary>Тайтл, которого на сервере нет; Releases — сразу открыть раздачи</summary>
    public sealed record Missing(DiscoverItem Item, bool Releases = false) : Route;
    public sealed record Explore(string Id, string Name, Scope Scope) : Route;
    public sealed record Person(string Id, string Name) : Route;
    public sealed record List(string Name, string Query) : Route;
    public sealed record Settings : Route;
    public sealed record Part(SettingsPart Which) : Route;
    public sealed record Blocked : Route;
    public sealed record Problem : Route;
    public sealed record Studios : Route;
    /// <summary>Своя полка целиком и все свои полки</summary>
    public sealed record Own(OwnShelf Shelf) : Route;
    public sealed record Shelves : Route;
    public sealed record Collection(string Id, string Name) : Route;
    public sealed record Saga(string Id, string Name) : Route;
    public sealed record Requests : Route;
    public sealed record Notices : Route;
    public sealed record Friends : Route;
    public sealed record Friend(string Id, string Name) : Route;
    /// <summary>Страница плагина; Path — место внутри неё</summary>
    public sealed record Plugin(string Id, string Name, string Path) : Route;
    /// <summary>Свои аккаунты на сайтах плагинов и один из них</summary>
    public sealed record Plugins : Route;
    public sealed record Account(string Id, string Name) : Route;
    /// <summary>Каталог, откуда человек ставит плагины себе</summary>
    public sealed record PluginCatalog : Route;
    public sealed record Computers : Route;
    /// <summary>Домашний агент на этом компьютере: общий — у администратора, свой — у любого</summary>
    public sealed record Agent(bool Shared) : Route;
    public sealed record Push : Route;
    public sealed record Downloads : Route;
    /// <summary>Импорт и экспорт просмотренного</summary>
    public sealed record Lists : Route;
}

/// <summary>«Напомнить, что было»: тайтл, о котором спросили</summary>
sealed record RecallAsk(string Id, string Title);
/// <summary>«Итоги года»: какой год открыт. Для проверок — с какой карточки начать и не листать самим</summary>
sealed record RecapAsk(int Year, int Card = 0, bool Hold = false);
