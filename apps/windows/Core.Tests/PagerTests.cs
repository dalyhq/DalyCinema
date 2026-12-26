namespace DalyCinema.Core.Tests;

public class PagerTests {
    private static IReadOnlyList<int> Range(int from, int count) => [.. Enumerable.Range(from, count)];
    private static Pager<int> New() => new(x => $"{x}");
    /// <summary>Список чисел страницами по `size`, начиная со `start`</summary>
    private static Func<string?, Task<Chunk<int>>> Pages(int size, int total, int start = 0, List<string?>? asked = null) => at => {
        asked?.Add(at);
        var from = int.Parse(at ?? "0");
        return Task.FromResult(new Chunk<int>(Range(start + from, Math.Min(size, total - from)), from + size < total ? $"{from + size}" : null, Found: new(total, true)));
    };

    [Fact]
    public async Task Набирает_на_экран_и_догружает_до_конца() {
        var p = New();
        await p.Load("a", 0, Pages(10, 45));
        Assert.Equal((30, "30", 45), (p.Items.Count, p.Next, p.Found!.N));
        await p.More();
        Assert.Equal((45, null), (p.Items.Count, p.Next));
        await p.More();
        Assert.Equal(Range(0, 45), p.Items);
    }
    [Fact]
    public async Task Повторы_не_показывает_а_пустые_страницы_не_просит_вечно() {
        var (p, asked) = (New(), 0);
        await p.Load("a", 0, at => { asked++; return Task.FromResult(new Chunk<int>([1, 2], $"{asked}")); });
        Assert.Equal([1, 2], p.Items);
        Assert.Equal((7, null), (asked, p.Next));
    }
    [Fact]
    public async Task То_же_самое_не_перезагружает_а_новые_отметки_длину_не_меняют() {
        var (p, asked) = (New(), new List<string?>());
        await p.Load("a", 0, Pages(12, 100, asked: asked));
        await p.More();
        await p.Load("a", 0, Pages(12, 100, asked: asked));
        Assert.Equal((36, 3), (p.Items.Count, asked.Count));
        await p.Load("a", 1, Pages(12, 100, asked: asked));
        Assert.Equal((36, 6), (p.Items.Count, asked.Count));
    }
    [Fact]
    public async Task Опоздавший_ответ_не_затирает_новый_отбор() {
        var (p, slow) = (New(), new TaskCompletionSource<Chunk<int>>());
        var first = p.Load("a", 0, _ => slow.Task);
        await p.Load("b", 0, Pages(10, 10, 500));
        slow.SetResult(new(Range(0, 10), null));
        await first;
        Assert.Equal(500, p.Items[0]);
    }
    [Fact]
    public async Task Вернули_прежний_отбор_раньше_ответа() {
        var (p, slow) = (New(), new TaskCompletionSource<Chunk<int>>());
        await p.Load("a", 0, Pages(10, 10));
        var second = p.Load("b", 0, _ => slow.Task);
        Assert.True(p.Stale);
        await p.Load("a", 0, Pages(10, 10));
        Assert.False(p.Stale);
        slow.SetResult(new(Range(500, 10), null));
        await second;
        Assert.Equal(0, p.Items[0]);
        // И снова второй: он ведь так и не загружен
        await p.Load("b", 0, Pages(10, 10, 700));
        Assert.Equal(700, p.Items[0]);
    }
    [Fact]
    public async Task Долистали_пока_едет_порция() {
        var p = New();
        var slow = new TaskCompletionSource<Chunk<int>>();
        await p.Load("a", 0, at => at switch { null => Task.FromResult(new Chunk<int>(Range(0, 24), "1")), "1" => slow.Task, _ => Task.FromResult(new Chunk<int>(Range(36, 12), null)) });
        var more = p.More();
        await p.More();
        slow.SetResult(new(Range(24, 12), "2"));
        await more;
        Assert.Equal((48, null), (p.Items.Count, p.Next));
    }
    [Fact]
    public async Task Ошибка_не_прячет_показанное_и_повтор_работает() {
        var p = New();
        await p.Load("a", 0, _ => throw new ApiError.Offline("нет связи"));
        Assert.Equal(("нет связи", false), (p.Error, p.Loaded));
        await p.Load("a", 0, Pages(10, 10));
        Assert.Equal((null, 10), (p.Error, p.Items.Count));
        await p.Load("a", 1, _ => throw new ApiError.Offline("нет связи"));
        Assert.Equal(10, p.Items.Count);
        await p.Load("b", 1, _ => throw new ApiError.Offline("нет связи"));
        Assert.Empty(p.Items);
    }
}
