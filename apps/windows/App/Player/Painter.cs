namespace DalyCinema;

/// <summary>Сеть на видеокарте: слои по очереди, потом картинка в размер экрана</summary>
sealed unsafe class Painter : IDisposable {
    private readonly Gpu gpu;
    private readonly Net net;
    private readonly IReadOnlyList<int> places;
    private readonly Com[][] layers;
    private readonly Com cover, picture, edges, look;
    private readonly Gpu.Tex?[] rooms;
    private (int w, int h) size;

    public static byte[] File(string name) => System.IO.File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Assets", "upscale", name + ".nn"));
    /// <summary>Шейдеры собираются до секунды: звать не в потоке окна</summary>
    public Painter(Gpu gpu, string file) {
        (this.gpu, net) = (gpu, Net.Parse(File(file)));
        places = net.Places();
        rooms = new Gpu.Tex?[places.Max() + 1];
        // Проходов до полутора десятков, каждый собирается заметное время: делим между ядрами
        var texts = net.Layers.Select(l => net.Shaders(l, gpu.Half).ToArray()).ToArray();
        layers = [.. texts.Select(t => new Com[t.Length])];
        Parallel.ForEach(texts.SelectMany((t, i) => t.Select((text, j) => (text, i, j))), x => layers[x.i][x.j] = gpu.Compute(x.text));
        (cover, picture) = (gpu.Vertex(Net.Cover), gpu.Pixel(net.Picture));
        (edges, look) = (gpu.Numbers<int>([0, 0, 0, 0]), gpu.Numbers<float>(new float[8]));
    }

    /// <summary>Сколько памяти занято слоями, байт</summary>
    public long Bytes => rooms.Select((r, i) => r == null ? 0L : (long)r.Width * r.Height * 8 * net.Layers[places.ToList().IndexOf(i)].Quads).Sum();

    /// <summary>Все слои для нового кадра. Последний остаётся: из него можно рисовать снова, пока кадр тот же</summary>
    public void Think(Gpu.Tex frame) {
        if (size != (frame.Width, frame.Height)) {
            Forget();
            for (var i = 0; i < places.Count; i++) rooms[places[i]] ??= gpu.Layer(frame.Width, frame.Height, net.Layers[i].Quads);
            gpu.Put<int>(edges, [frame.Width - 1, frame.Height - 1, 0, 0]);
            size = (frame.Width, frame.Height);
        }
        Span<nint> from = stackalloc nint[16];
        for (var i = 0; i < layers.Length; i++) {
            var (l, n) = (net.Layers[i], 0);
            foreach (var x in l.In) from[n++] = (nint)(void*)(x < 0 ? frame.Read : rooms[places[x]]!.Read);
            if (l.Add is { } add) from[n++] = (nint)(void*)rooms[places[add]]!.Read;
            gpu.Compute(layers[i], from[..n], rooms[places[i]]!, edges);
        }
    }
    /// <summary>`x`, `y`, `w`, `h` — какая часть кадра видна, в его долях</summary>
    public void Draw(Gpu.Tex frame, Com target, int width, int height, double x = 0, double y = 0, double w = 1, double h = 1) {
        var (wide, tall) = (frame.Width * 2.0, frame.Height * 2.0);
        gpu.Put<float>(look, [(float)(x * wide), (float)(y * tall), (float)(w * wide / width), (float)(h * tall / height), (float)wide, (float)tall, 0, 0]);
        gpu.Draw(cover, picture, [(nint)(void*)frame.Read, (nint)(void*)rooms[places[^1]]!.Read], target, width, height, look);
    }
    private void Forget() { for (var i = 0; i < rooms.Length; i++) { rooms[i]?.Dispose(); rooms[i] = null; } size = default; }
    public void Dispose() {
        Forget();
        foreach (var c in (Com[])[.. layers.SelectMany(l => l), cover, picture, edges, look]) c.Dispose();
    }

    /// <summary>Байты RGB → нужный размер, на настоящей видеокарте: сверка с tools/upscale/samples и замеры</summary>
    public static (byte[] rgb, double ms, long bytes) Try(Gpu gpu, string file, byte[] rgb, int w, int h, int outW, int outH, int times = 1) {
        using var p = new Painter(gpu, file);
        var px = new byte[w * h * 4];
        for (var i = 0; i < w * h; i++) (px[i * 4], px[i * 4 + 1], px[i * 4 + 2], px[i * 4 + 3]) = (rgb[i * 3 + 2], rgb[i * 3 + 1], rgb[i * 3], 255);
        using var frame = gpu.Frame(w, h, px);
        using var ready = gpu.Frame(outW, outH);
        var all = new List<double>();
        for (var i = 0; i < times; i++) { gpu.Begin(); p.Think(frame); p.Draw(frame, ready.Draw!, outW, outH); if (gpu.End() is { } ms) all.Add(ms); }
        var o = gpu.Bytes(ready);
        var back = new byte[outW * outH * 3];
        for (var i = 0; i < outW * outH; i++) (back[i * 3], back[i * 3 + 1], back[i * 3 + 2]) = (o[i * 4 + 2], o[i * 4 + 1], o[i * 4]);
        all.Sort();
        return (back, all.Count > 0 ? all[all.Count / 2] : 0, p.Bytes);
    }
}
