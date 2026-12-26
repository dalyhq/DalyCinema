using System.Buffers.Binary;
using System.Globalization;
using System.Text;
using System.Text.Json;

namespace DalyCinema.Core;

/// <summary>Сеть улучшения картинки из файла .nn. Формат и порядок весов — в начале tools/upscale/pack.py</summary>
public sealed class Net {
    public enum Act { None, Relu, Crelu }
    /// <summary>`In` — номера слоёв, -1 — кадр; `Out` — каналов, по 4 на точку; `At` — с какого числа веса</summary>
    public sealed record Layer(IReadOnlyList<int> In, Act Act, int Side, int Out, int? Add, int At) {
        public int Quads => Out / 4;
    }

    /// <summary>Сеть видит и отдаёт только яркость; иначе — цвет, а отдаёт прибавку к нему</summary>
    public bool Luma { get; private init; }
    public IReadOnlyList<Layer> Layers { get; private init; } = [];
    /// <summary>Числа по порядку файла</summary>
    public float[] Weights { get; private init; } = [];

    /// <summary>Сколько четвёрок приходит слою на вход, считая удвоение crelu</summary>
    public int Inputs(Layer l) => l.In.Sum(n => n < 0 ? 1 : Layers[n].Quads) * (l.Act == Act.Crelu ? 2 : 1);
    /// <summary>Сколько чисел занимают веса слоя вместе со смещениями</summary>
    public int Size(Layer l) => l.Quads * Inputs(l) * l.Side * l.Side * 16 + l.Out;

    public static Net Parse(ReadOnlySpan<byte> file) {
        if (file.Length < 8 || !file[..4].SequenceEqual("DCNN"u8)) throw new FormatException("сеть: это не она");
        var about = BinaryPrimitives.ReadInt32LittleEndian(file[4..]);
        if (about <= 0 || about > file.Length - 8) throw new FormatException("сеть: обрезана");
        var numbers = file[(8 + about)..];
        var weights = new float[numbers.Length / 2];
        for (var i = 0; i < weights.Length; i++) weights[i] = (float)BinaryPrimitives.ReadHalfLittleEndian(numbers[(i * 2)..]);
        Net net;
        try {
            using var j = JsonDocument.Parse(file.Slice(8, about).ToArray());
            net = new() {
                Luma = j.RootElement.GetProperty("input").GetString() switch { "luma" => true, "rgb" => false, var x => throw new FormatException($"сеть: вход {x}") },
                Weights = weights,
                Layers = [.. j.RootElement.GetProperty("layers").EnumerateArray().Select(l => new Layer(
                    [.. l.GetProperty("in").EnumerateArray().Select(n => n.GetInt32())],
                    l.GetProperty("act").GetString() switch { "none" => Act.None, "relu" => Act.Relu, "crelu" => Act.Crelu, var x => throw new FormatException($"сеть: действие {x}") },
                    l.GetProperty("k").GetInt32(), l.GetProperty("out").GetInt32(), l.GetProperty("add") is { ValueKind: JsonValueKind.Number } a ? a.GetInt32() : null, l.GetProperty("at").GetInt32()))],
            };
        } catch (Exception e) when (e is JsonException or KeyNotFoundException or InvalidOperationException) { throw new FormatException("сеть: описание не читается"); }
        for (var i = 0; i < net.Layers.Count; i++) {
            var l = net.Layers[i];
            if (l.In.Count == 0 || l.In.Any(n => n < -1 || n >= i) || l.Side is not (1 or 3) || l.Out <= 0 || l.Out % 4 != 0) throw new FormatException($"сеть: слой {i}");
            if (l.Add is { } a && (a < 0 || a >= i || net.Layers[a].Out != l.Out)) throw new FormatException($"сеть: слой {i}: прибавка");
            if (l.At < 0 || l.At + net.Size(l) > weights.Length) throw new FormatException($"сеть: слой {i}: не хватает весов");
        }
        if (net.Layers.Count == 0 || net.Layers[^1].Out != 4) throw new FormatException("сеть: на выходе не 2×2");
        return net;
    }

    /// <summary>В какую из текстур пишет каждый слой. Как только слой больше никому не нужен, его место занимает следующий: у `max` на 1080p один слой — 132 МБ</summary>
    public IReadOnlyList<int> Places() {
        var last = new int[Layers.Count];
        for (var i = 0; i < Layers.Count; i++) foreach (var n in Layers[i].In.Append(Layers[i].Add ?? -1)) if (n >= 0) last[n] = i;
        // Последний слой не освобождаем: из него рисуют, пока не придёт новый кадр
        last[^1] = Layers.Count;
        var (at, made) = (new int[Layers.Count], new List<(int quads, int until)>());
        for (var i = 0; i < Layers.Count; i++) {
            // Читать и писать одно и то же нельзя: место свободно, только если прежний слой дочитан раньше этого
            var free = made.FindIndex(m => m.quads == Layers[i].Quads && m.until < i);
            if (free < 0) { free = made.Count; made.Add(default); }
            made[free] = (Layers[i].Quads, last[i]);
            at[i] = free;
        }
        return at;
    }

    /// <summary>Сколько четвёрок выхода считает один проход: больше — видеокарте не хватает регистров</summary>
    public const int Portion = 4;
    /// <summary>
    /// Шейдер слоя, по одному на каждую порцию выхода. Всё развёрнуто, веса — числами прямо в тексте. Проверено на RTX 3060 Ti, слой 32 → 32 на 1080p: так 3 мс,
    /// с весами в буфере и без порций — 35: ни буфер, ни прочитанные точки не помещались в быструю память.
    /// `half` — разрешить половинную точность: встроенным видеоядрам это вдвое быстрее, а NVIDIA — вдвое медленнее.
    /// </summary>
    public IEnumerable<string> Shaders(Layer l, bool half) {
        for (var from = 0; from < l.Quads; from += Portion) yield return Shader(l, from, Math.Min(Portion, l.Quads - from), half);
    }
    private string Shader(Layer l, int from, int count, bool half) {
        var (v, taps, all, o) = (half ? "min16float4" : "float4", l.Side * l.Side, Inputs(l), new StringBuilder());
        void Line(FormattableString s) => o.Append(s.ToString(CultureInfo.InvariantCulture)).Append('\n');
        FormattableString Four(int at) => $"{v}({Weights[at]:R}, {Weights[at + 1]:R}, {Weights[at + 2]:R}, {Weights[at + 3]:R})";
        Line($"cbuffer Frame : register(b0) {{ int2 last; }};");
        for (var i = 0; i < l.In.Count; i++) Line(l.In[i] < 0 ? $"Texture2D<float4> from{i} : register(t{i});" : (FormattableString)$"Texture2DArray<{v}> from{i} : register(t{i});");
        if (l.Add != null) Line($"Texture2DArray<{v}> more : register(t{l.In.Count});");
        Line($"RWTexture2DArray<{v}> to : register(u0);");
        Line($"[numthreads(8, 8, 1)] void main(uint3 id : SV_DispatchThreadID) {{");
        Line($"int2 p = id.xy; if (any(p > last)) return;");
        for (var t = 0; t < taps; t++) Line($"int2 p{t} = clamp(p + int2({t % l.Side - l.Side / 2}, {t / l.Side - l.Side / 2}), 0, last);");
        for (var i = 0; i < count; i++) Line($"{v} s{i} = {Four(l.At + l.Quads * all * taps * 16 + (from + i) * 4)};");
        // Прочитали точку — сразу раздали её всем выходам: держать все точки разом негде
        var first = 0;
        for (var i = 0; i < l.In.Count; i++) {
            var quads = l.In[i] < 0 ? 1 : Layers[l.In[i]].Quads;
            for (var q = 0; q < quads; q++) for (var t = 0; t < taps; t++) {
                Line($"{{ {v} r = {(l.In[i] >= 0 ? $"from{i}.Load(int4(p{t}, {q}, 0))" : Luma ? $"{v}(dot(from{i}.Load(int3(p{t}, 0)).rgb, float3(0.2126, 0.7152, 0.0722)), 0, 0, 0)" : $"{v}(from{i}.Load(int3(p{t}, 0)).rgb, 0)")};");
                foreach (var minus in l.Act == Act.Crelu ? (bool[])[false, true] : [false]) {
                    var (x, input) = (minus ? "n" : "x", first + q + (minus ? quads : 0));
                    Line($"{v} {x} = {(l.Act == Act.None ? "r" : minus ? "max(-r, 0)" : "max(r, 0)")};");
                    for (var c = 0; c < count; c++) {
                        var m = l.At + (((from + c) * all + input) * taps + t) * 16;
                        Line($"s{c} += {Four(m)} * {x}.x + {Four(m + 4)} * {x}.y + {Four(m + 8)} * {x}.z + {Four(m + 12)} * {x}.w;");
                    }
                }
                Line($"}}");
            }
            first += l.Act == Act.Crelu ? quads * 2 : quads;
        }
        for (var c = 0; c < count; c++) Line($"to[int3(p, {from + c})] = s{c}{(l.Add != null ? $" + more.Load(int4(p, {from + c}, 0))" : "")};");
        Line($"}}");
        return o.ToString();
    }

    /// <summary>
    /// Последний шаг: из 2×2 точек сети и билинейного цвета исходного кадра — сразу в размер экрана. Удвоенный кадр целиком нигде не лежит.
    /// Меньше чем вдвое — усредняем треугольником; `step` — сколько точек удвоенного кадра приходится на одну точку экрана, от 1 до 2.
    /// </summary>
    public string Picture => $$"""
        cbuffer Look : register(b0) { float2 from, step; float2 size, none; };
        Texture2D<float4> frame : register(t0);
        Texture2DArray<float4> net : register(t1);
        SamplerState smooth : register(s0);
        float3 Dot(int2 p) {
            p = clamp(p, 0, int2(size) - 1);
            float add = net.Load(int4(p >> 1, 0, 0))[(p.y & 1) * 2 + (p.x & 1)];
            float3 c = frame.SampleLevel(smooth, (p + 0.5) / size, 0).rgb;
            return saturate(c + {{(Luma ? "saturate(add) - dot(c, float3(0.2126, 0.7152, 0.0722))" : "add")}});
        }
        float4 main(float4 pos : SV_Position) : SV_Target {
            float2 at = from + pos.xy * step;
            [branch] if (all(step < 1.0001)) return float4(Dot(int2(floor(at))), 1);
            float2 wide = clamp(step, 1, 2);
            int2 first = int2(ceil(at - wide - 0.5));
            float4 sum = 0;
            [unroll] for (int y = 0; y < 4; y++) [unroll] for (int x = 0; x < 4; x++) {
                int2 p = first + int2(x, y);
                float2 k = saturate(1 - abs(p + 0.5 - at) / wide);
                [branch] if (k.x * k.y > 0) sum += float4(Dot(p), 1) * (k.x * k.y);
            }
            return float4(sum.rgb / sum.a, 1);
        }
        """;
    /// <summary>Один треугольник на весь кадр</summary>
    public const string Cover = "float4 main(uint n : SV_VertexID) : SV_Position { return float4(n == 1 ? 3 : -1, n == 2 ? -3 : 1, 0, 1); }";
}
