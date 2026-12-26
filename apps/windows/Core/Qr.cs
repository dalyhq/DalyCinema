using System.Text;

namespace DalyCinema.Core;

/// <summary>QR-код без библиотек: байты, уровень M, версии 1–10. Перенос apps/web/app/utils/qr.ts</summary>
public static class Qr {
    /// <summary>Блоки уровня M: байт коррекции на блок, дальше пары «блоков, байт данных»</summary>
    private static readonly (int Ecc, (int N, int Bytes)[] Groups)[] blocks = [
        (10, [(1, 16)]), (16, [(1, 28)]), (26, [(1, 44)]), (18, [(2, 32)]), (24, [(2, 43)]), (16, [(4, 27)]), (18, [(4, 31)]), (22, [(2, 38), (2, 39)]), (22, [(3, 36), (2, 37)]), (26, [(4, 43), (1, 44)]),
    ];
    private static readonly int[][] align = [[], [6, 18], [6, 22], [6, 26], [6, 30], [6, 34], [6, 22, 38], [6, 24, 42], [6, 26, 46], [6, 28, 50]];
    private static readonly Func<int, int, bool>[] masks = [
        (x, y) => (x + y) % 2 == 0, (_, y) => y % 2 == 0, (x, _) => x % 3 == 0, (x, y) => (x + y) % 3 == 0,
        (x, y) => (x / 3 + y / 2) % 2 == 0, (x, y) => x * y % 2 + x * y % 3 == 0, (x, y) => (x * y % 2 + x * y % 3) % 2 == 0, (x, y) => ((x + y) % 2 + x * y % 3) % 2 == 0,
    ];

    private static int Mul(int a, int b) { var r = 0; for (var i = 7; i >= 0; i--) { r = (r << 1) ^ ((r >> 7) * 0x11D); r ^= ((b >> i) & 1) * a; } return r; }
    /// <summary>Байты коррекции Рида — Соломона</summary>
    private static int[] Ecc(int[] data, int n) {
        var gen = new int[n];
        gen[n - 1] = 1;
        for (int k = 0, root = 1; k < n; k++, root = Mul(root, 2)) for (var j = 0; j < n; j++) { gen[j] = Mul(gen[j], root); if (j + 1 < n) gen[j] ^= gen[j + 1]; }
        var rem = new int[n];
        foreach (var b in data) { var f = b ^ rem[0]; Array.Copy(rem, 1, rem, 0, n - 1); rem[n - 1] = 0; for (var i = 0; i < n; i++) rem[i] ^= Mul(gen[i], f); }
        return rem;
    }
    /// <summary>Чем меньше, тем легче прочитать: длинные полосы, квадраты 2×2, ложные метки, перекос тёмного</summary>
    private static int Penalty(bool[][] m) {
        var (n, sum, dark) = (m.Length, 0, 0);
        foreach (var at in new Func<int, int, bool>[] { (i, j) => m[i][j], (i, j) => m[j][i] }) for (var i = 0; i < n; i++) {
            // Последние одиннадцать точек — числом: ложная метка и она же задом наперёд
            for (int j = 0, run = 0, bits = 0; j < n; j++) {
                run = j > 0 && at(i, j) == at(i, j - 1) ? run + 1 : 1;
                if (run == 5) sum += 3; else if (run > 5) sum++;
                bits = (bits << 1 | (at(i, j) ? 1 : 0)) & 0b11111111111;
                if (j >= 10 && bits is (0b10111010000 or 0b00001011101)) sum += 40;
            }
        }
        for (var y = 0; y < n; y++) for (var x = 0; x < n; x++) {
            if (m[y][x]) dark++;
            if (x > 0 && y > 0 && m[y][x] == m[y - 1][x] && m[y][x] == m[y][x - 1] && m[y][x] == m[y - 1][x - 1]) sum += 3;
        }
        return sum + Math.Abs(dark * 20 - n * n * 10) / (n * n) * 10;
    }

    /// <summary>Точки кода, строка за строкой; null — текст длиннее, чем помещается</summary>
    public static bool[][]? Matrix(string text) {
        var bytes = Encoding.UTF8.GetBytes(text);
        var v = Array.FindIndex(blocks, b => b.Groups.Sum(g => g.N * g.Bytes) * 8 >= 4 + (Array.IndexOf(blocks, b) < 9 ? 8 : 16) + bytes.Length * 8) + 1;
        if (v == 0) return null;
        var (ec, groups) = blocks[v - 1];
        var cap = groups.Sum(g => g.N * g.Bytes);

        var bits = new List<int>();
        void Put(int x, int len) { for (var k = len - 1; k >= 0; k--) bits.Add((x >> k) & 1); }
        Put(4, 4);
        Put(bytes.Length, v < 10 ? 8 : 16);
        foreach (var b in bytes) Put(b, 8);
        Put(0, Math.Min(4, cap * 8 - bits.Count));
        while (bits.Count % 8 != 0) bits.Add(0);
        var data = bits.Chunk(8).Select(c => c.Aggregate(0, (a, b) => a * 2 + b)).ToList();
        for (var pad = 0xEC; data.Count < cap; pad ^= 0xEC ^ 0x11) data.Add(pad);

        var parts = new List<int[]>();
        var from = 0;
        foreach (var (count, size) in groups) for (var k = 0; k < count; k++, from += size) parts.Add([.. data.GetRange(from, size)]);
        int[][] codes = [.. parts.Select(p => Ecc(p, ec))];
        int[] stream = [
            .. Enumerable.Range(0, parts.Max(p => p.Length)).SelectMany(k => parts.Where(p => k < p.Length).Select(p => p[k])),
            .. Enumerable.Range(0, ec).SelectMany(k => codes.Select(c => c[k])),
        ];

        var n = v * 4 + 17;
        bool[][] Empty() => [.. Enumerable.Range(0, n).Select(_ => new bool[n])];
        // Служебные точки: данные и маска их не касаются
        var (m, taken) = (Empty(), Empty());
        void Dot(int x, int y, bool on) { if (x >= 0 && x < n && y >= 0 && y < n) { m[y][x] = on; taken[y][x] = true; } }
        void Square(int cx, int cy, int r, Func<int, bool> on) { for (var y = -r; y <= r; y++) for (var x = -r; x <= r; x++) Dot(cx + x, cy + y, on(Math.Max(Math.Abs(x), Math.Abs(y)))); }
        for (var k = 0; k < n; k++) { Dot(6, k, k % 2 == 0); Dot(k, 6, k % 2 == 0); }
        foreach (var (cx, cy) in new[] { (3, 3), (n - 4, 3), (3, n - 4) }) Square(cx, cy, 4, d => d is not (2 or 4));
        var al = align[v - 1];
        for (var a = 0; a < al.Length; a++) for (var b = 0; b < al.Length; b++) if (!(a == 0 && b == 0 || a == 0 && b == al.Length - 1 || a == al.Length - 1 && b == 0)) Square(al[a], al[b], 2, d => d != 1);
        if (v >= 7) {
            var r = v;
            for (var k = 0; k < 12; k++) r = (r << 1) ^ ((r >> 11) * 0x1F25);
            var w = v << 12 | r;
            for (var k = 0; k < 18; k++) { var on = (w >> k & 1) == 1; var (a, b) = (n - 11 + k % 3, k / 3); Dot(a, b, on); Dot(b, a, on); }
        }
        void Form(int mask) {
            // Уровень M — биты 00
            var r = mask;
            for (var k = 0; k < 10; k++) r = (r << 1) ^ ((r >> 9) * 0x537);
            var w = (mask << 10 | r) ^ 0x5412;
            bool Bit(int k) => (w >> k & 1) == 1;
            for (var k = 0; k < 6; k++) Dot(8, k, Bit(k));
            Dot(8, 7, Bit(6)); Dot(8, 8, Bit(7)); Dot(7, 8, Bit(8));
            for (var k = 9; k < 15; k++) Dot(14 - k, 8, Bit(k));
            for (var k = 0; k < 8; k++) Dot(n - 1 - k, 8, Bit(k));
            for (var k = 8; k < 15; k++) Dot(8, n - 15 + k, Bit(k));
            Dot(8, n - 8, true);
        }
        Form(0);

        var i = 0;
        for (var right = n - 1; right >= 1; right -= 2) {
            if (right == 6) right = 5;
            for (var step = 0; step < n; step++) foreach (var x in new[] { right, right - 1 }) {
                var y = (right + 1 & 2) == 0 ? n - 1 - step : step;
                if (!taken[y][x] && i < stream.Length * 8) { m[y][x] = (stream[i >> 3] >> (7 - (i & 7)) & 1) == 1; i++; }
            }
        }
        void Flip(int k) { for (var y = 0; y < n; y++) for (var x = 0; x < n; x++) if (!taken[y][x] && masks[k](x, y)) m[y][x] = !m[y][x]; }
        var best = Enumerable.Range(0, 8).MinBy(k => { Form(k); Flip(k); var p = Penalty(m); Flip(k); return p; });
        Form(best);
        Flip(best);
        return m;
    }
}
