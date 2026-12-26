namespace DalyCinema.Core.Tests;

public class UpscaleTests {
    private static byte[] Read(string name) => File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "upscale", name));
    private static readonly float[] luma = [0.2126f, 0.7152f, 0.0722f];

    /// <summary>То же, что делает видеокарта, — по разобранному файлу и на процессоре. Не совпало — порядок весов понят неверно</summary>
    private static byte[] Run(Net net, byte[] rgb, int w, int h) {
        float C(int x, int y, int c) => rgb[(Math.Clamp(y, 0, h - 1) * w + Math.Clamp(x, 0, w - 1)) * 3 + c] / 255f;
        var frame = new float[w * h * 4];
        for (var i = 0; i < w * h; i++) for (var c = 0; c < 3; c++) if (net.Luma) frame[i * 4] += rgb[i * 3 + c] / 255f * luma[c]; else frame[i * 4 + c] = rgb[i * 3 + c] / 255f;
        var done = new List<float[]>();
        foreach (var l in net.Layers) {
            // Вход целиком: четвёрки по порядку, у crelu — сперва плюсы слоя, потом минусы
            var quads = new List<(float[] from, int q, int sign)>();
            foreach (var n in l.In) {
                var (from, count) = n < 0 ? (frame, 1) : (done[n], net.Layers[n].Quads);
                foreach (var sign in l.Act == Net.Act.Crelu ? (int[])[1, -1] : [1]) for (var q = 0; q < count; q++) quads.Add((from, q, sign));
            }
            Assert.Equal(net.Inputs(l), quads.Count);
            var (o, taps, bias) = (new float[w * h * l.Out], l.Side * l.Side, l.At + net.Size(l) - l.Out);
            Parallel.For(0, h, y => {
                for (var x = 0; x < w; x++) for (var c = 0; c < l.Out; c++) {
                    var sum = net.Weights[bias + c];
                    for (var i = 0; i < quads.Count; i++) for (var t = 0; t < taps; t++) {
                        var at = Math.Clamp(y + t / l.Side - l.Side / 2, 0, h - 1) * w + Math.Clamp(x + t % l.Side - l.Side / 2, 0, w - 1);
                        var (from, q, sign) = quads[i];
                        var wide = from.Length / (w * h);
                        for (var k = 0; k < 4; k++) {
                            var v = from[at * wide + q * 4 + k] * sign;
                            if (l.Act != Net.Act.None) v = Math.Max(v, 0);
                            sum += v * net.Weights[l.At + ((c / 4 * quads.Count + i) * taps + t) * 16 + k * 4 + c % 4];
                        }
                    }
                    o[(y * w + x) * l.Out + c] = sum + (l.Add is { } a ? done[a][(y * w + x) * l.Out + c] : 0);
                }
            });
            done.Add(o);
        }
        var ready = new byte[w * h * 12];
        for (var y = 0; y < h * 2; y++) for (var x = 0; x < w * 2; x++) {
            var (sx, sy) = ((x + 0.5f) / 2 - 0.5f, (y + 0.5f) / 2 - 0.5f);
            var (x0, y0) = ((int)MathF.Floor(sx), (int)MathF.Floor(sy));
            var (fx, fy) = (sx - x0, sy - y0);
            var c = new float[3];
            for (var i = 0; i < 3; i++) c[i] = (C(x0, y0, i) * (1 - fx) + C(x0 + 1, y0, i) * fx) * (1 - fy) + (C(x0, y0 + 1, i) * (1 - fx) + C(x0 + 1, y0 + 1, i) * fx) * fy;
            var add = done[^1][(y / 2 * w + x / 2) * 4 + y % 2 * 2 + x % 2];
            if (net.Luma) add = Math.Clamp(add, 0, 1) - (c[0] * luma[0] + c[1] * luma[1] + c[2] * luma[2]);
            for (var i = 0; i < 3; i++) ready[(y * w * 2 + x) * 3 + i] = (byte)MathF.Round(Math.Clamp(c[i] + add, 0, 1) * 255);
        }
        return ready;
    }

    [Theory, InlineData("light"), InlineData("fine"), InlineData("fine-clean"), InlineData("max"), InlineData("max-clean")]
    public void Сеть_из_файла_рисует_как_образец(string name) {
        var net = Net.Parse(Read(name + ".nn"));
        var (ready, sample) = (Run(net, Read("in.rgb"), 64, 48), Read(name + ".rgb"));
        Assert.Equal(sample.Length, ready.Length);
        Assert.True(ready.Zip(sample, (a, b) => Math.Abs(a - b)).Max() <= 1);
    }

    [Fact]
    public void Лишние_слои_в_памяти_не_лежат() {
        var (light, max) = (Net.Parse(Read("light.nn")), Net.Parse(Read("max.nn")));
        // Нулевой слой ждёт прибавки в пятом, остальные два чередуются
        Assert.Equal([0, 1, 2, 1, 2, 1, 3], max.Places());
        // Последнему нужны сразу все
        Assert.Equal([0, 1, 2, 3, 4, 5, 6, 7], light.Places());
        Assert.False(light.Luma); Assert.True(max.Luma);
    }
    [Fact]
    public void Шейдер_считает_порциями_и_весами_из_файла() {
        var max = Net.Parse(Read("max.nn"));
        Assert.Equal([2, 2, 2, 2, 2, 2, 1], max.Layers.Select(l => max.Shaders(l, false).Count()));
        var (first, second) = (max.Shaders(max.Layers[5], false).First(), max.Shaders(max.Layers[5], true).Last());
        Assert.Contains("Texture2DArray<float4> more : register(t1);", first); Assert.Contains("to[int3(p, 3)] = s3 + more.Load(int4(p, 3, 0));", first);
        Assert.Contains("RWTexture2DArray<min16float4>", second); Assert.Contains("to[int3(p, 7)] = s3 + more.Load(int4(p, 7, 0));", second);
        // Запятая вместо точки на русской Windows испортила бы все веса
        var w = max.Weights[max.Layers[5].At].ToString("R", System.Globalization.CultureInfo.InvariantCulture);
        Assert.Contains($"s0 += float4({w}, ", first);
        var light = Net.Parse(Read("light.nn"));
        Assert.Contains("Texture2DArray<float4> from6 : register(t6);", light.Shaders(light.Layers[7], false).Single());
    }
    [Fact]
    public void Испорченный_файл_сетью_не_считается() {
        var good = Read("light.nn");
        Assert.Throws<FormatException>(() => Net.Parse([]));
        Assert.Throws<FormatException>(() => Net.Parse("<!doctype html>"u8));
        Assert.Throws<FormatException>(() => Net.Parse(good.AsSpan(0, good.Length - 2)));
        Assert.Throws<FormatException>(() => Net.Parse(good.AsSpan(0, 40)));
        good[12] ^= 0x55;
        Assert.Throws<FormatException>(() => Net.Parse(good));
    }

    [Fact]
    public void Файл_зависит_от_шума() {
        Assert.Equal("fine-clean", Upscale.Fine.File(true)); Assert.Equal("max", Upscale.Max.File(false)); Assert.Equal("light", Upscale.Light.File(true));
    }
    [Fact]
    public void Только_аниме_и_мультфильмы() {
        var t = new TitleCard("1", Kind.Movie, "Туманная река");
        Assert.False(t.Drawn()); Assert.True((t with { Anime = true }).Drawn());
        Assert.True((t with { Genres = new[] { "Семейный", "Мультфильм" }.ToLossy() }).Drawn()); Assert.True((t with { Genres = new[] { "Animation" }.ToLossy() }).Drawn());
        Assert.False((t with { Genres = new[] { "Драма", "Мюзикл" }.ToLossy() }).Drawn());
    }

    [Fact]
    public void Кадр_вписан_или_заполняет() {
        var fit = Upscales.Fit((1920, 1080), (2560, 1600), false)!.Value;
        Assert.Equal((0, 80, 2560, 1440), (fit.X, fit.Y, fit.Width, fit.Height)); Assert.Equal((0, 0, 1, 1), (fit.FromX, fit.FromY, fit.PartX, fit.PartY)); Assert.True(fit.Bigger);
        var fill = Upscales.Fit((1000, 1000), (2000, 1000), true)!.Value;
        Assert.Equal((0, 0, 2000, 1000), (fill.X, fill.Y, fill.Width, fill.Height)); Assert.Equal((0, 0.25, 1, 0.5), (fill.FromX, fill.FromY, fill.PartX, fill.PartY));
        Assert.False(Upscales.Fit((1920, 1080), (1920, 1200), false)!.Value.Bigger); Assert.False(Upscales.Fit((1920, 1080), (2388, 1668), false)!.Value.Bigger);
        Assert.Null(Upscales.Fit((0, 0), (100, 100), false)); Assert.Null(Upscales.Fit((100, 100), (0, 0), false));
    }

    private const double frame = 41.7;
    [Fact]
    public void Авто_поднимается_пока_влезает_в_половину_кадра() {
        var t = new Tuner(Upscale.Auto);
        Assert.Equal(Upscale.Light, t.Now);
        Assert.False(t.Second(1, frame, 0, false)); Assert.Equal(Upscale.Fine, t.Now);
        t.Second(3, frame, 0, false); Assert.Equal(Upscale.Max, t.Now);
        // Замер оказался хуже догадки: вторую секунду подряд — спускаемся молча и больше не пробуем
        t.Second(30, frame, 0, false); Assert.Equal(Upscale.Max, t.Now);
        Assert.False(t.Second(30, frame, 0, false)); Assert.Equal(Upscale.Fine, t.Now);
        for (var i = 0; i < 5; i++) t.Second(1, frame, 0, false);
        Assert.Equal(Upscale.Fine, t.Now);
        Assert.Equal(Upscale.Max, new Tuner(Upscale.Auto, Upscale.Max).Now);
    }
    [Fact]
    public void От_батареи_не_выше_чёткого() {
        var t = new Tuner(Upscale.Auto, Upscale.Max);
        t.Second(5, frame, 0, true); Assert.Equal(Upscale.Fine, t.Now);
        t.Second(1, frame, 0, true); Assert.Equal(Upscale.Fine, t.Now);
        t.Second(1, frame, 0, false); Assert.Equal(Upscale.Max, t.Now);
        // Сам человек выбрал — батарея не указ
        var own = new Tuner(Upscale.Max, Upscale.Max); own.Second(5, frame, 0, true); Assert.Equal(Upscale.Max, own.Now);
    }
    [Fact]
    public void Не_успевает_три_секунды_подряд_сеть_легче() {
        var t = new Tuner(Upscale.Fine, Upscale.Fine);
        Assert.False(t.Second(35, 80, 0.4, false)); Assert.False(t.Second(35, 80, 0.4, false));
        // Одна хорошая секунда — счёт заново
        Assert.False(t.Second(10, frame, 0, false));
        Assert.False(t.Second(35, 80, 0.4, false)); Assert.False(t.Second(35, 80, 0.4, false)); Assert.True(t.Second(35, 80, 0.4, false));
        Assert.Equal(Upscale.Light, t.Now);
        Assert.False(t.Second(10, frame, 0.5, false)); Assert.False(t.Second(10, frame, 0.5, false)); Assert.True(t.Second(10, frame, 0.5, false));
        Assert.Equal(Upscale.Off, t.Now); Assert.False(t.Second(10, frame, 1, false));
    }
    [Fact]
    public void Просили_больше_чем_тянет_говорим_один_раз() {
        var t = new Tuner(Upscale.Max);
        Assert.Equal(Upscale.Light, t.Now);
        Assert.False(t.Second(20, frame, 0, false)); Assert.False(t.Second(20, frame, 0, false)); Assert.True(t.Second(20, frame, 0, false));
        Assert.Equal(Upscale.Light, t.Now);
        for (var i = 0; i < 9; i++) Assert.False(t.Second(1, frame, 0, false));
        Assert.Equal(Upscale.Light, t.Now);
        // Предел уже известен — говорить не о чем
        var again = new Tuner(Upscale.Max, null, Upscale.Light);
        for (var i = 0; i < 9; i++) Assert.False(again.Second(20, frame, 0, false));
    }
    [Fact]
    public void Предел_помнит_устройство_и_не_навсегда() {
        var (hd, big, now) = ((1280.0, 720.0), (1920.0, 1080.0), DateTimeOffset.FromUnixTimeSeconds(1_800_000_000));
        Assert.Null(Upscales.Limit(null, hd, now)); Assert.Null(Upscales.Limit("мусор", hd, now));
        var kept = Upscales.Limited(Upscales.Limited(null, big, Upscale.Fine, now), hd, Upscale.Max, now);
        kept = Upscales.Limited(kept, big, Upscale.Light, now.AddDays(1));
        Assert.Equal((Upscale.Light, Upscale.Max), (Upscales.Limit(kept, big, now.AddDays(1)), Upscales.Limit(kept, hd, now.AddDays(1))));
        Assert.Equal((Upscale.Light, null), (Upscales.Limit(kept, big, now.AddDays(3.5)), Upscales.Limit(kept, hd, now.AddDays(3.5))));
        // Начинаем сразу с посильного и выше не лезем
        Assert.Equal(Upscale.Light, new Tuner(Upscale.Max, null, Upscale.Light).Now);
        var t = new Tuner(Upscale.Auto, Upscale.Max, Upscale.Fine);
        Assert.Equal(Upscale.Fine, t.Now); t.Second(1, frame, 0, false); Assert.Equal(Upscale.Fine, t.Now);
        Assert.Equal(Upscale.Light, new Tuner(Upscale.Light, null, Upscale.Fine).Now);
    }
}
