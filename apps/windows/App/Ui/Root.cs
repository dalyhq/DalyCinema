using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace DalyCinema.Ui;

enum Tab { Home, Movies, Series, Anime, List, Downloads, Friends, Requests, Search, Settings }

/// <summary>Разделы сбоку и экраны рядом; поверх — плеер. До входа — экраны подключения</summary>
sealed class Root {
    public Grid View { get; } = new();
    public UIElement Toast { get; }
    private readonly AppModel app;
    private readonly State<Tab> tab = new();
    private Dictionary<Tab, Stack> stacks = [];
    /// <summary>Окно хоть раз показывали. Запустила сама Windows — экранов нет, пока их не попросят: значку у часов они ни к чему</summary>
    private readonly State<bool> built = new();
    public void Build() => built.Value = true;

    public Root(AppModel app, Sheets sheets) {
        this.app = app;
        _ = new Owner(null, () => {
            // Сменился язык или человек — всё строится заново
            Effect(() => (app.Me?.Id, app.Language, Built: built.Value), k => {
                View.Children.Clear();
                stacks = [];
                if (!k.Built) return;
                View.Children.Add(k.Id == null ? Gate.Make() : Tabs());
                View.Children.Add(Live(() => app.Player, p => p == null ? null : PlayerScreen.Make(p), fade: true));
            });
            Launch(() => (app.Me?.Id, App.Now.Window.Front), async (k, ct) => {
                while (k.Id != null && k.Front) { await app.Inbox.Refresh(app); await Task.Delay(60_000, ct); }
            });
            Effect(() => built.Value ? app.Jump : null, r => { if (r == null) return; app.Jump = null; Go(Tab.Home); Open(r); }, first: false);
        });
        Toast = new Owner().Do(() => Live(() => app.Toast is { } t ? Plate(Txt(t, 14, Weight.Medium), Ink.Ink3, 10, Pads(18, 11), Ink.Line).Center().Bottom().Margin(24, 0, 24, 40).Also(p => { p.IsHitTestVisible = false; AutomationProperties.SetLiveSetting((TextBlock)p.Child, AutomationLiveSetting.Polite); }).FadeIn(160, 8) : null));
    }

    private static (string word, string icon, string on) Look(Tab t) => t switch {
        Tab.Home => (L("Главная"), Ic.home, Ic.homeFill), Tab.Movies => (L("Фильмы"), Ic.film, Ic.filmFill), Tab.Series => (L("Сериалы"), Ic.tv, Ic.tvFill), Tab.Anime => (L("Аниме"), Ic.sparkle, Ic.sparkleFill),
        Tab.List => (L("Мой список"), Ic.bookmark, Ic.bookmarkFill), Tab.Downloads => (L("Загрузки"), Ic.download, Ic.downloadFill), Tab.Friends => (L("Друзья"), Ic.people, Ic.peopleFill),
        Tab.Requests => (L("Заявки"), Ic.hand, Ic.handFill), Tab.Search => (L("Поиск"), Ic.search, Ic.searchFill), _ => (L("Настройки"), Ic.gear, Ic.gearFill),
    };
    private static UIElement Section(Tab t) => t switch {
        Tab.Home => HomeScreen.Make(), Tab.Movies => SectionScreen.Make(Scope.Movies), Tab.Series => SectionScreen.Make(Scope.Series), Tab.Anime => SectionScreen.Make(Scope.Anime), Tab.List => MyListScreen.Make(),
        Tab.Downloads => DownloadsScreen.Make(), Tab.Friends => FriendsScreen.Make(), Tab.Requests => RequestsScreen.Make(), Tab.Search => SearchScreen.Make(), _ => SettingsScreen.Make(),
    };
    private bool Has(Tab t) => t switch {
        Tab.Anime => app.Me?.Has(f => f.Anime) == true, Tab.Requests => app.Me?.UsesRequests == true,
        // Пока ничего не скачано, лишней строки нет: на экран ведут и настройки
        Tab.Downloads => app.Downloads.Listed, _ => true,
    };

    private Grid Tabs() {
        var body = new Grid();
        foreach (var t in Enum.GetValues<Tab>()) { var s = new Stack(() => Section(t)); stacks[t] = s; body.Children.Add(s.View); }
        Effect(() => tab.Value, now => {
            Steps.Screen(Steps.Word(now.ToString()));
            foreach (var (t, s) in stacks) { if (t == now) s.Begin(); s.View.Visibility = t == now ? Visibility.Visible : Visibility.Collapsed; s.Front = t == now; }
        });
        // Плеер закрывает всё: под ним ничего не перечитывается и Tab туда не ходит
        Effect(() => app.Player != null, p => { foreach (var (t, s) in stacks) s.Front = !p && t == Quiet(() => tab.Value); body.Visibility = p ? Visibility.Collapsed : Visibility.Visible; });
        var g = new Grid { ColumnDefinitions = { new() { Width = GridLength.Auto }, new() { Width = new(1, GridUnitType.Star) } } };
        Grid.SetColumn(body, 1);
        g.Children.Add(body);
        g.Children.Add(Rail(g).ShowIf(() => app.Player == null));
        return g;
    }

    /// <summary>Широкое окно — имена рядом со значками, узкое — одни значки с подсказками</summary>
    private Border Rail(FrameworkElement whole) {
        var wide = new State<bool>(true);
        whole.SizeChanged += (_, e) => wide.Value = e.NewSize.Width >= 1080;
        var list = Column(2).Also(c => { foreach (var t in Enum.GetValues<Tab>()) c.Children.Add(Row(t, wide).ShowIf(() => Has(t))); });
        var logo = Live(() => wide.Value ? Logo(16).Margin(left: 10) : Glyph(28).Center());
        return Plate(Column(18, logo.Size(height: 40), Scroll(list).Grow()), Ink.Ink1, pad: new(10, Metrics.Cap, 10, 12)).Bind(b => b.Width = wide.Value ? 214 : 68);
    }
    private Press Row(Tab t, State<bool> wide) {
        var (word, icon, on) = Look(t);
        var sign = Sign(icon, 20);
        var text = Txt(word, 14, Weight.Medium, lines: 1);
        var count = Txt("", 13, Weight.Semi, Ink.Amber, 1, digits: true);
        var row = Kit.Row(14, sign, text.Grow(), count);
        // На углу значка, а не на углу строки
        var dot = Plate(null, Ink.Amber, 4).Size(7, 7).Left().Mid().Margin(left: 16, right: -3, bottom: 18);
        var p = new Press(() => { if (tab.Value == t) stacks[t].Home(); else Go(t); }, Box(row.Mid(), dot)) { MinHeight = 42, Label = word };
        return p.Bind(x => {
            var (now, w, badge, fresh) = (tab.Value == t, wide.Value, t == Tab.Requests ? app.Inbox.Pending : 0, t == Tab.Settings ? app.Updates.Version : null);
            x.Fill = now ? Ink.Fill2 : null; x.Padding = w ? new(12, 0, 12, 0) : new(14, 0, 14, 0);
            sign.Icon = now ? on : icon; sign.Color = now ? Ink.Text1 : Ink.Text2; text.Foreground = now ? Ink.Text1 : Ink.Text2;
            text.Visibility = w ? Visibility.Visible : Visibility.Collapsed;
            count.Text = $"{badge}"; count.Visibility = w && badge > 0 ? Visibility.Visible : Visibility.Collapsed;
            dot.Visibility = !w && badge > 0 || fresh != null ? Visibility.Visible : Visibility.Collapsed;
            if (w) ToolTipService.SetToolTip(x, null); else x.Tip(word);
            AutomationProperties.SetItemStatus(x, badge > 0 ? $"{badge}" : fresh != null ? L("Вышла версия\u00A0%@", fresh) : "");
        });
    }

    public void Go(Tab t) { if (stacks.Count > 0) tab.Value = Has(t) ? t : Tab.Home; }
    /// <summary>Открыть экран в текущем разделе — из уведомления, окна или значка у часов</summary>
    public void Open(Route r) { if (stacks.TryGetValue(tab.Value, out var s)) s.Open(r); }
    /// <summary>Раздел, который сейчас перед человеком</summary>
    public Stack? Stack => stacks.GetValueOrDefault(tab.Value);
    public bool Back() {
        if (App.Now.Sheets.Back()) return true;
        if (stacks.Count == 0 || app.Player != null) return false;
        if (stacks[tab.Value].Back()) return true;
        if (tab.Value == Tab.Home) return false;
        tab.Value = Tab.Home;
        return true;
    }
}
