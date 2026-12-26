namespace DalyCinema.Core.Tests;

public class PluginTests {
    /// <summary>Блок из будущего и блок с ошибкой пропускаются, остальная страница видна</summary>
    [Fact] public void UnknownBlocksAreSkipped() {
        var p = Read<PluginPage>("""{"title":"Т","blocks":[{"kind":"heading","text":"А"},{"kind":"hologram","x":1},{"kind":"image"},{"kind":"pager","path":"","page":2,"pages":3,"q":""},{"kind":"table","columns":["а"],"rows":[["1"],["2"]]}],"refreshMs":5000}""");
        Assert.Equal([new PluginBlock.Heading("А"), new PluginBlock.Unknown(), new PluginBlock.Unknown(), new PluginBlock.Pager("", 2, 3, ""), new PluginBlock.Table(["а"], [["1"], ["2"]])], p.Blocks);
        Assert.Equal(5000, p.RefreshMs);
    }
    [Fact] public void FormsSendOnlyWhatChanged() {
        var f = Read<Lossy<PluginSetting>>("""[{"key":"n","label":"","kind":"number","min":1,"max":5},{"key":"pin","label":"","kind":"secret","required":true},{"key":"on","label":"","kind":"switch","default":true},{"key":"x","label":"","kind":"text","when":{"key":"on","is":false}}]""");
        var form = new PluginForm(f, new Dictionary<string, PluginValue> { ["n"] = new PluginValue.Number(2) });
        Assert.Empty(form.Changes);
        Assert.Equal(["n", "pin", "on"], form.Shown.Select(s => s.Key));
        Assert.True(form.Issue(f[1]) != null && form.Issue(f[1], ["pin"]) == null);
        form = form.Put("n", new PluginValue.Text("2,5")).Put("on", new PluginValue.Flag(false));
        Assert.Equal("""{"n":2.5,"on":false}""", form.Changes.ToJsonString());
        Assert.True(form.Shown.Count == 4 && form.Issue(f[0]) == null && form.All.Count == 4);
        Assert.Equal("Не больше 5", form.Put("n", new PluginValue.Text("7")).Issue(f[0]));
    }
    [Fact] public void Values() {
        var v = Read<Dictionary<string, PluginValue>>("""{"a":"12","b":12,"c":true,"d":["x","y"]}""");
        Assert.Equal([new PluginValue.Text("12"), new PluginValue.Number(12), new PluginValue.Flag(true), new PluginValue.Many(["x", "y"])], v.Values);
        Assert.Equal("""{"a":"12","b":12,"c":true,"d":["x","y"]}""", Wire.Node(v).ToJsonString());
    }

    private static MyPlugin Mine(string extra = "", string state = "none", string ends = "null", bool shared = false, string settings = "[]") =>
        Read<MyPlugin>($$"""{"id":"1","name":"","hosts":[],"settings":{{settings}},"values":{},"hasSecrets":[],"account":{"state":"{{state}}","endsAt":{{ends}}},"shared":{{(shared ? "true" : "false")}},"watching":null,"ownAgent":false,"hasAgent":false{{extra}}}""");
    [Fact] public void Moods() {
        static PluginMood Mood(string state, string ends = "null", bool shared = false) => Mine(state: state, ends: ends, shared: shared).Mood(At("2026-12-23T00:00:00Z"));
        Assert.Equal([PluginMood.None, PluginMood.Shared, PluginMood.Login], [Mood("none"), Mood("none", shared: true), Mood("login")]);
        Assert.Equal([PluginMood.Connected, PluginMood.Soon], [Mood("connected"), Mood("connected", "\"2026-12-25T00:00:00Z\"")]);
    }
    /// <summary>Сервер постарше о своих плагинах не знает: такой плагин общий и включён</summary>
    [Fact] public void OwnPlugins() {
        var old = Mine();
        Assert.True(old.Update == null && Mine(""","own":true,"version":"1.0.0","update":"1.1.0" """).Update == "1.1.0");
        Assert.True(old.Own != true && old.Enabled != false && old.Mood() == PluginMood.None && !old.Asks);
        const string field = """[{"key":"password","label":"Пароль","kind":"secret"}]""";
        Assert.Equal(PluginMood.Free, Mine(""","own":true,"enabled":true""").Mood());
        Assert.Equal(PluginMood.None, Mine(""","own":true,"enabled":true,"needsAccount":true""", settings: field).Mood());
        Assert.Equal(PluginMood.Off, Mine(""","own":true,"enabled":false""", "connected").Mood());
        Assert.Equal(PluginMood.Shared, Mine(""","own":false,"enabled":true,"needsAccount":true""", shared: true, settings: field).Mood());
        Assert.True(Mine(state: "connected", settings: field).Mood() == PluginMood.Connected && Mine(settings: field).Asks);
    }
    [Fact] public void Catalog() {
        var c = Read<MyCatalog>("""{"allowed":true,"plugins":[{"key":"a","name":"А","description":"","author":"","version":"1.1.0","url":"","sha256":"","catalog":"","installed":"1.0.0","provides":["indexer","hologram"],"common":false},{"key":"b","name":"Б","description":"","version":"1.0.0"}]}""");
        Assert.True(c.Allowed && c.Plugins[0].Newer && c.Plugins[0].Can == "раздачи");
        Assert.True(c.Plugins[1] is { Newer: false, Installed: null, Common: not true, Can: "" });
    }
    /// <summary>Перед установкой спрашиваем всегда, при обновлении — только о новых правах</summary>
    [Fact] public void Offers() {
        var fresh = Read<PluginOffer>("""{"token":"t","name":"А","hosts":["*.a.org","a.org"],"access":["titles"],"newHosts":[]}""");
        Assert.True(fresh.Asks);
        Assert.Equal("Ходит на\u00A0a.org.\nВидит названия из\u00A0каталога сервера.\nРаботать будет только у\u00A0вас.", fresh.Rights);
        var same = Read<PluginOffer>("""{"token":"t","name":"А","hosts":["a.org"],"replaces":"1.0.0","newHosts":[]}""");
        var wide = Read<PluginOffer>("""{"token":"t","name":"А","hosts":["a.org","b.org"],"replaces":"1.0.0","newHosts":["b.org"]}""");
        Assert.True(!same.Asks && wide.Asks && wide.Rights == "Теперь будет ходить и\u00A0на\u00A0b.org.");
    }
    [Fact] public void SilentSources() {
        var f = Read<Lossy<ReleaseList.Failure>>("""[{"indexer":"А","error":""},{"indexer":"Б","error":"","code":"plugin_account"},{"indexer":"В","error":"","code":"agent_offline"}]""");
        Assert.Equal([false, true, false], f.Select(x => x.Mine));
        Assert.Null(f[0].Code);
    }
}
