using Microsoft.UI.Xaml;

namespace DalyCinema.Ui;

static class Screens {
    public static UIElement Of(Route r) => r switch {
        Route.Title t => TitleScreen.Make(t.Id, t.Card),
        Route.Missing m => TitleScreen.Make(m.Item, m.Releases),
        Route.Explore e => ExploreScreen.Make(e.Id, e.Name, e.Scope),
        Route.Person p => PersonScreen.Make(p.Id, p.Name),
        Route.List l => ListScreen.Make(l.Name, l.Query),
        Route.Settings => SettingsScreen.Make(),
        Route.Part p => SettingsScreen.Part(p.Which),
        Route.Blocked => BlockedScreen.Make(),
        Route.Problem => ProblemScreen.Make(),
        Route.Studios => StudiosScreen.Make(),
        Route.Own o => OwnShelfScreen.Make(o.Shelf),
        Route.Shelves => OwnShelfScreen.All(),
        Route.Collection c => CollectionScreen.Make(c.Id, c.Name),
        Route.Saga s => SagaScreen.Make(s.Id, s.Name),
        Route.Requests => RequestsScreen.Make(),
        Route.Notices => NoticesScreen.Make(),
        Route.Friends => FriendsScreen.Make(),
        Route.Friend f => FriendScreen.Make(f.Id, f.Name),
        Route.Plugin p => PluginPageScreen.Make(p.Id, p.Name, p.Path),
        Route.Plugins => MyPluginsScreen.Make(),
        Route.Account a => MyPluginsScreen.One(a.Id, a.Name),
        Route.PluginCatalog => PluginCatalogScreen.Make(),
        Route.Computers => ComputersScreen.Make(),
        Route.Agent a => AgentScreen.Make(a.Shared),
        Route.Push => PushScreen.Make(),
        Route.Downloads => DownloadsScreen.Make(),
        Route.Lists => ListsScreen.Make(),
        _ => throw new ArgumentOutOfRangeException(nameof(r)),
    };
}
