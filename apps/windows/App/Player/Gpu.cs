using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using System.Text;

namespace DalyCinema;

/// <summary>Чужой объект COM. Методы зовём по номеру в его таблице — столько Direct3D, сколько нам нужно, обёртки не требует</summary>
unsafe sealed class Com(void* p) : IDisposable {
    private void* p = p;
    public void* It => p != null ? p : throw new ObjectDisposedException(nameof(Com));
    public static implicit operator void*(Com? c) => c == null ? null : c.p;
    public void* this[int method] => (*(void***)It)[method];
    /// <summary>null — объект этого не умеет</summary>
    public Com? As(Guid id) { void* o; return ((delegate* unmanaged<void*, Guid*, void**, int>)this[0])(p, &id, &o) >= 0 ? new(o) : null; }
    /// <summary>Взять из объекта другой его вид, а сам отпустить</summary>
    public Com? Through(Func<Com, Com?> take) { using (this) return take(this); }
    public void Dispose() { if (p == null) return; ((delegate* unmanaged<void*, uint>)this[2])(p); p = null; }
}

/// <summary>Видеоядро пропало: обновился драйвер, компьютер уснул, кадр считался слишком долго. Всё, что на нём было, надо заводить заново</summary>
sealed class GpuLost(int code) : Exception($"видеоядро пропало 0x{code:X8}");

/// <summary>Direct3D 11: шейдеры, текстуры, буферы и время работы видеокарты. Создавать можно из любого потока, рисует один</summary>
unsafe sealed class Gpu : IDisposable {
    private readonly Com device, context;
    private readonly List<Com> own = [];
    /// <summary>Половинная точность здесь быстрее обычной: у всех, кроме NVIDIA</summary>
    public bool Half { get; init; }
    public const int Half4 = 10, Bgra = 87, Rgba = 28;
    private const int Constant = 4, Shown = 8, Target = 32, Written = 128;

    [DllImport("d3d11.dll")] private static extern int D3D11CreateDevice(void* adapter, int driver, void* software, uint flags, int* levels, uint count, uint sdk, void** device, int* level, void** context);
    [DllImport("d3d11.dll")] private static extern int CreateDirect3D11SurfaceFromDXGISurface(void* surface, void** made);
    [DllImport("d3dcompiler_47.dll")] private static extern int D3DCompile(byte* text, nuint length, byte* name, void* defines, void* include, byte* entry, byte* target, uint flags, uint more, void** code, void** errors);

    /// <summary>Есть ли здесь настоящее видеоядро с вычислениями. Спрашиваем один раз, не в потоке окна</summary>
    public static Task<bool> Able => able.Value;
    private static readonly Lazy<Task<bool>> able = new(() => Task.Run(() => { try { using var g = new Gpu(); return true; } catch (Exception e) { App.Log(e); return false; } }));

    public Gpu() {
        var level = 0xB000;
        void* d; void* c;
        // Кадр плееру нужен в BGRA; считаем на той же видеокарте, что и вся система
        Check(D3D11CreateDevice(null, 1, null, 0x20, &level, 1, 7, &d, null, &c));
        (device, context) = (new(d), new(c));
        using var dxgi = device.As(new("54ec77fa-1377-44e6-8c32-88fd5f44c84c"))!;
        void* a; Check(((delegate* unmanaged<void*, void**, int>)dxgi[7])(dxgi, &a));
        using var adapter = new Com(a);
        var about = stackalloc byte[320];
        Check(((delegate* unmanaged<void*, void*, int>)adapter[8])(adapter, about));
        // Вместо драйвера — рисование процессором: сеть ему не по силам
        var maker = *(uint*)(about + 256);
        Half = maker != 0x10DE;
        if (maker == 0x1414) { Dispose(); throw new PlatformNotSupportedException("нет видеодрайвера"); }
        // Кадр в нашу текстуру кладёт плеер, из своего потока
        using var many = device.As(new("9B7E4E00-342C-4106-A19F-4F2704F689F0"));
        if (many != null) ((delegate* unmanaged<void*, int, int>)many[5])(many, 1);
        Clamp = Sampler();
        (span, from, to) = (Query(3), Query(2), Query(2));
    }
    public void Dispose() {
        ((delegate* unmanaged<void*, void>)context[110])(context); ((delegate* unmanaged<void*, void>)context[111])(context);
        foreach (var c in own) c.Dispose();
        own.Clear();
        ready.Dispose();
        context.Dispose(); device.Dispose();
    }

    /// <summary>Ошибки Direct3D — исключениями; пропавшее видеоядро — отдельным</summary>
    public static void Check(int code) {
        if (code is unchecked((int)0x887A0005) or unchecked((int)0x887A0006) or unchecked((int)0x887A0007) or unchecked((int)0x887A0020)) throw new GpuLost(code);
        if (code < 0) throw Marshal.GetExceptionForHR(code) ?? new COMException(null, code);
    }
    public void Alive() => Check(((delegate* unmanaged<void*, int>)device[39])(device));
    private Com Keep(void* p) { var c = new Com(p); lock (own) own.Add(c); return c; }

    // Шейдеры

    /// <summary>Скомпилированное не зависит от видеокарты: второй раз тот же текст не собираем</summary>
    private static readonly ConcurrentDictionary<(string, string), byte[]> compiled = new();
    private static byte[] Compile(string text, string target) => compiled.GetOrAdd((text, target), _ => {
        var (t, name, main) = (Encoding.UTF8.GetBytes(text), Encoding.ASCII.GetBytes(target + '\0'), "main\0"u8.ToArray());
        void* code = null; void* errors = null;
        int result;
        // 0x8000 — наибольшая оптимизация
        fixed (byte* a = t, b = name, c = main) result = D3DCompile(a, (nuint)t.Length, null, null, null, c, b, 0x8000, 0, &code, &errors);
        static ReadOnlySpan<byte> Inside(Com blob) => new(((delegate* unmanaged<void*, void*>)blob[3])(blob), (int)((delegate* unmanaged<void*, nuint>)blob[4])(blob));
        using Com? made = code == null ? null : new(code), wrong = errors == null ? null : new(errors);
        if (result < 0 || made == null) throw new InvalidOperationException($"шейдер {target}: {(wrong == null ? $"0x{result:X8}" : Encoding.UTF8.GetString(Inside(wrong)))}");
        return Inside(made).ToArray();
    });
    private Com Shader(string text, string target, int method) {
        void* s;
        fixed (byte* c = Compile(text, target)) Check(((delegate* unmanaged<void*, void*, nuint, void*, void**, int>)device[method])(device, c, (nuint)Compile(text, target).Length, null, &s));
        return new(s);
    }
    public Com Compute(string text) => Shader(text, "cs_5_0", 18);
    public Com Pixel(string text) => Shader(text, "ps_5_0", 15);
    public Com Vertex(string text) => Shader(text, "vs_5_0", 12);

    // Память

    private struct Texture2D { public int Width, Height, Mips, Slices, Format, Samples, Quality, Usage, Bind, Cpu, Misc; }
    private struct Buffer1 { public int Bytes, Usage, Bind, Cpu, Misc, Stride; }
    private struct Start { public void* Data; public int Row, Slice; }
    private struct View { public int Format, Kind, A, B, C, D; }
    /// <summary>Текстура со всеми видами, которые ей нужны</summary>
    public sealed class Tex(int width, int height, Com it) : IDisposable {
        public int Width => width; public int Height => height;
        public Com It => it;
        public Com? Read, Write, Draw;
        public void Dispose() { Read?.Dispose(); Write?.Dispose(); Draw?.Dispose(); it.Dispose(); }
    }
    private Tex Texture(Texture2D d, void* data = null, int row = 0) {
        var s = new Start { Data = data, Row = row };
        void* t; Check(((delegate* unmanaged<void*, Texture2D*, Start*, void**, int>)device[5])(device, &d, data == null ? null : &s, &t));
        return new(d.Width, d.Height, new(t));
    }
    /// <summary>Слой сети: по четыре канала в каждом срезе</summary>
    public Tex Layer(int w, int h, int quads) {
        var t = Texture(new() { Width = w, Height = h, Mips = 1, Slices = quads, Format = Half4, Samples = 1, Bind = Shown | Written });
        void* v;
        // Срез бывает и один, а шейдер всегда ждёт массив
        var read = new View { Format = Half4, Kind = 5, B = 1, D = quads };
        Check(((delegate* unmanaged<void*, void*, View*, void**, int>)device[7])(device, t.It, &read, &v)); t.Read = new(v);
        var write = new View { Format = Half4, Kind = 5, C = quads };
        Check(((delegate* unmanaged<void*, void*, View*, void**, int>)device[8])(device, t.It, &write, &v)); t.Write = new(v);
        return t;
    }
    /// <summary>Кадр или картинка: в неё рисуют и из неё читают</summary>
    public Tex Frame(int w, int h, ReadOnlySpan<byte> px = default) {
        fixed (byte* p = px) {
            var t = Texture(new() { Width = w, Height = h, Mips = 1, Slices = 1, Format = Bgra, Samples = 1, Bind = Shown | Target }, p, w * 4);
            void* v; Check(((delegate* unmanaged<void*, void*, View*, void**, int>)device[7])(device, t.It, null, &v)); t.Read = new(v);
            t.Draw = Drawn(t.It);
            return t;
        }
    }
    private Com Drawn(Com texture) { void* v; Check(((delegate* unmanaged<void*, void*, void*, void**, int>)device[9])(device, texture, null, &v)); return new(v); }
    /// <summary>Числа для шейдера; новые кладёт `Put`</summary>
    public Com Numbers<T>(ReadOnlySpan<T> all) where T : unmanaged {
        var bytes = (all.Length * sizeof(T) + 15) / 16 * 16;
        var room = new byte[bytes];
        MemoryMarshal.AsBytes(all).CopyTo(room);
        fixed (byte* p = room) {
            var (d, s) = (new Buffer1 { Bytes = bytes, Bind = Constant }, new Start { Data = p });
            void* b; Check(((delegate* unmanaged<void*, Buffer1*, Start*, void**, int>)device[3])(device, &d, &s, &b));
            return new(b);
        }
    }
    public void Put<T>(Com numbers, ReadOnlySpan<T> all) where T : unmanaged { fixed (T* p = all) ((delegate* unmanaged<void*, void*, uint, void*, void*, uint, uint, void>)context[48])(context, numbers, 0, null, p, 0, 0); }
    public Com Clamp { get; }
    private Com Sampler() {
        // Линейно, края повторяют крайнюю точку
        var d = stackalloc int[13]; new Span<int>(d, 13).Clear();
        (d[0], d[1], d[2], d[3], d[5], d[6]) = (0x14, 3, 3, 3, 1, 1);
        void* s; Check(((delegate* unmanaged<void*, void*, void**, int>)device[23])(device, d, &s));
        return Keep(s);
    }

    // Работа

    /// <summary>Проходы одного слоя: читают одно и то же, пишут в разные срезы</summary>
    public void Compute(ReadOnlySpan<Com> passes, ReadOnlySpan<nint> from, Tex to, Com numbers) {
        void* w = to.Write; void* b = numbers;
        // Сначала — куда: то, что читали прошлым шагом, иначе осталось бы занято чтением, и запись бы не состоялась
        nint* none = stackalloc nint[from.Length]; new Span<nint>(none, from.Length).Clear();
        ((delegate* unmanaged<void*, uint, uint, void*, void>)context[67])(context, 0, (uint)from.Length, none);
        ((delegate* unmanaged<void*, uint, uint, void**, uint*, void>)context[68])(context, 0, 1, &w, null);
        fixed (nint* f = from) ((delegate* unmanaged<void*, uint, uint, void*, void>)context[67])(context, 0, (uint)from.Length, f);
        ((delegate* unmanaged<void*, uint, uint, void**, void>)context[71])(context, 0, 1, &b);
        foreach (var shader in passes) {
            ((delegate* unmanaged<void*, void*, void*, uint, void>)context[69])(context, shader, null, 0);
            ((delegate* unmanaged<void*, uint, uint, uint, void>)context[41])(context, (uint)(to.Width + 7) / 8, (uint)(to.Height + 7) / 8, 1);
        }
        ((delegate* unmanaged<void*, uint, uint, void*, void>)context[67])(context, 0, (uint)from.Length, none);
        w = null;
        ((delegate* unmanaged<void*, uint, uint, void**, uint*, void>)context[68])(context, 0, 1, &w, null);
    }
    public void Draw(Com vertex, Com pixel, ReadOnlySpan<nint> from, Com target, int w, int h, Com numbers) {
        var area = stackalloc float[6] { 0, 0, w, h, 0, 1 };
        void* t = target; void* b = numbers; void* s = Clamp;
        ((delegate* unmanaged<void*, uint, void**, void*, void>)context[33])(context, 1, &t, null);
        ((delegate* unmanaged<void*, uint, float*, void>)context[44])(context, 1, area);
        ((delegate* unmanaged<void*, int, void>)context[24])(context, 4);
        ((delegate* unmanaged<void*, void*, void*, uint, void>)context[11])(context, vertex, null, 0);
        ((delegate* unmanaged<void*, void*, void*, uint, void>)context[9])(context, pixel, null, 0);
        ((delegate* unmanaged<void*, uint, uint, void**, void>)context[16])(context, 0, 1, &b);
        ((delegate* unmanaged<void*, uint, uint, void**, void>)context[10])(context, 0, 1, &s);
        fixed (nint* f = from) ((delegate* unmanaged<void*, uint, uint, void*, void>)context[8])(context, 0, (uint)from.Length, f);
        ((delegate* unmanaged<void*, uint, uint, void>)context[13])(context, 3, 0);
        nint* none = stackalloc nint[from.Length]; new Span<nint>(none, from.Length).Clear();
        ((delegate* unmanaged<void*, uint, uint, void*, void>)context[8])(context, 0, (uint)from.Length, none);
        t = null;
        ((delegate* unmanaged<void*, uint, void**, void*, void>)context[33])(context, 1, &t, null);
    }
    /// <summary>Готовая картинка обратно в память: только для сверки с эталоном</summary>
    public byte[] Bytes(Tex from) {
        using var t = Texture(new() { Width = from.Width, Height = from.Height, Mips = 1, Slices = 1, Format = Bgra, Samples = 1, Usage = 3, Cpu = 0x20000 });
        ((delegate* unmanaged<void*, void*, void*, void>)context[47])(context, t.It, from.It);
        Start s; Check(((delegate* unmanaged<void*, void*, uint, int, uint, Start*, int>)context[14])(context, t.It, 0, 1, 0, &s));
        var o = new byte[from.Width * from.Height * 4];
        for (var y = 0; y < from.Height; y++) new ReadOnlySpan<byte>((byte*)s.Data + y * s.Row, from.Width * 4).CopyTo(o.AsSpan(y * from.Width * 4));
        ((delegate* unmanaged<void*, void*, uint, void>)context[15])(context, t.It, 0);
        return o;
    }

    // Время

    private readonly Com span, from, to;
    private readonly AutoResetEvent ready = new(false);
    private Com Query(int kind) { var d = stackalloc int[2] { kind, 0 }; void* q; Check(((delegate* unmanaged<void*, void*, void**, int>)device[24])(device, d, &q)); return Keep(q); }
    private void Mark(int method, Com q) => ((delegate* unmanaged<void*, void*, void>)context[method])(context, q);
    private T? Answer<T>(Com q) where T : unmanaged {
        T v;
        for (var i = 0; i < 200; i++) {
            var r = ((delegate* unmanaged<void*, void*, void*, uint, uint, int>)context[29])(context, q, &v, (uint)sizeof(T), 0);
            Check(r);
            if (r == 0) return v;
            Thread.Sleep(1);
        }
        return null;
    }
    private readonly record struct Pace(ulong Frequency, int Broken);
    public void Begin() { Mark(27, span); Mark(28, from); }
    /// <summary>Ждёт, пока видеокарта закончит: очереди кадров не бывает. Сколько считала она сама; null — замер не удался</summary>
    public double? End(Action? last = null) {
        Mark(28, to); Mark(28, span);
        last?.Invoke();
        using (var d = device.As(new("05008617-fbfd-4051-a790-144884b4f6a9"))) {
            if (d != null && ((delegate* unmanaged<void*, void*, int>)d[16])(d, (void*)ready.SafeWaitHandle.DangerousGetHandle()) >= 0) { if (!ready.WaitOne(4000)) Alive(); } else ((delegate* unmanaged<void*, void>)context[111])(context);
        }
        Alive();
        if (Answer<Pace>(span) is not { Broken: 0, Frequency: > 0 } p || Answer<ulong>(from) is not { } a || Answer<ulong>(to) is not { } b || b < a) return null;
        return (b - a) * 1000.0 / p.Frequency;
    }

    // Экран

    /// <summary>То, что показывает SwapChainPanel. Пара буферов: опоздавший кадр просто заменяется следующим</summary>
    public sealed class Chain(Gpu gpu, Com it, int width, int height) : IDisposable {
        public Com It => it;
        public int Width { get; private set; } = width;
        public int Height { get; private set; } = height;
        private Com? target;
        public Com Target {
            get {
                if (target != null) return target;
                var id = new Guid("6f15aaf2-d208-4e89-9ab4-489535d34f9c");
                void* t; Check(((delegate* unmanaged<void*, uint, Guid*, void**, int>)it[9])(it, 0, &id, &t));
                using var buffer = new Com(t);
                return target = gpu.Drawn(buffer);
            }
        }
        /// <summary>`across` — сколько точек приложения в одной точке картинки: масштаб экрана панель сама не учитывает</summary>
        public void Fit(int w, int h, float across, float down) {
            if ((w, h) != (Width, Height)) {
                target?.Dispose(); target = null;
                // Занятый буфер менять нельзя, а прежний кадр держит именно очередь команд
                ((delegate* unmanaged<void*, void>)gpu.context[110])(gpu.context); ((delegate* unmanaged<void*, void>)gpu.context[111])(gpu.context);
                Check(((delegate* unmanaged<void*, uint, uint, uint, int, uint, int>)it[13])(it, 0, (uint)w, (uint)h, 0, 0));
                (Width, Height) = (w, h);
            }
            using var two = it.As(new("a8be2ac4-199f-4946-b331-79599fb98de7"))!;
            var m = stackalloc float[6] { across, 0, 0, down, 0, 0 };
            Check(((delegate* unmanaged<void*, void*, int>)two[34])(two, m));
        }
        public void Show() => Check(((delegate* unmanaged<void*, uint, uint, int>)it[8])(it, 0, 0));
        public void Dispose() { target?.Dispose(); it.Dispose(); }
    }
    private struct ChainAbout { public int Width, Height, Format, Stereo, Samples, Quality, Usage, Count, Scaling, Swap, Alpha, Flags; }
    public Chain Screen(int w, int h) {
        using var dxgi = device.As(new("54ec77fa-1377-44e6-8c32-88fd5f44c84c"))!;
        void* a; Check(((delegate* unmanaged<void*, void**, int>)dxgi[7])(dxgi, &a));
        using var adapter = new Com(a);
        var id = new Guid("50c83a1c-e072-4c48-87b0-3630fa36a6d0");
        void* f; Check(((delegate* unmanaged<void*, Guid*, void**, int>)adapter[6])(adapter, &id, &f));
        using var factory = new Com(f);
        var d = new ChainAbout { Width = w, Height = h, Format = Bgra, Samples = 1, Usage = Target, Count = 2, Swap = 3, Alpha = 3 };
        void* c; Check(((delegate* unmanaged<void*, void*, ChainAbout*, void*, void**, int>)factory[24])(factory, device, &d, null, &c));
        return new(this, new(c), w, h);
    }
    /// <summary>Наша текстура глазами плеера</summary>
    public static Windows.Graphics.DirectX.Direct3D11.IDirect3DSurface Surface(Tex t) {
        using var s = t.It.As(new("cafcb56c-6ac3-4889-bf47-9e23bbd260ec"))!;
        void* o; Check(CreateDirect3D11SurfaceFromDXGISurface(s, &o));
        try { return WinRT.MarshalInterface<Windows.Graphics.DirectX.Direct3D11.IDirect3DSurface>.FromAbi((nint)o); } finally { Marshal.Release((nint)o); }
    }
}
