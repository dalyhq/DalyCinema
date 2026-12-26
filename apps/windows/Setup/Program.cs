using System;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;

namespace DalyCinema.Setup;

static class Program {
    /// <summary>
    /// `--quiet` — без окна и вопросов: 0 — получилось. `--update &lt;номер процесса&gt;` — то же, но зовёт само приложение: пока новое распаковывается,
    /// оно работает, потом закрывается и открывается уже новым. Не вышло — открывается прежнее и говорит об этом
    /// </summary>
    [STAThread]
    private static int Main(string[] args) {
        var removing = Steps.Payload == null;
        if (!removing && Array.IndexOf(args, "--update") is >= 0 and var at) Steps.Caller = at + 1 < args.Length && int.TryParse(args[at + 1], out var id) ? id : 0;
        var quiet = args.Contains("--quiet") || Steps.Caller != null;
        if (removing && !args.Contains("--moved")) return Move(args);
        using var one = new Mutex(true, "DalyCinemaSetup", out var mine);
        if (!mine) return 1;
        if (quiet) try { if (removing) Steps.Remove(); else if (Steps.Unfit() != null) return 2; else Steps.Install(_ => { }); if (Steps.Caller != null) Steps.Launch(); return 0; } catch (Exception) { if (Steps.Caller != null) Steps.Return(); return 3; }
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        using var w = new Window(removing);
        Application.Run(w);
        return w.Done ? 0 : 1;
    }
    /// <summary>Удаляет копия из временной папки: свою папку запущенная программа не удалит</summary>
    private static int Move(string[] args) {
        var copy = Path.Combine(Path.GetTempPath(), $"DalyCinema-{Guid.NewGuid():N}.exe");
        File.Copy(Assembly.GetExecutingAssembly().Location, copy, true);
        using var p = Process.Start(new ProcessStartInfo(copy, string.Join(" ", args.Concat(["--moved"]))) { UseShellExecute = false, WorkingDirectory = Path.GetTempPath() });
        if (!args.Contains("--quiet")) return 0;
        p?.WaitForExit();
        return p?.ExitCode ?? 1;
    }
}

/// <summary>Одно окно без вопросов: знак, строка состояния и полоска. Установка начинается сразу, в конце открывается приложение</summary>
sealed class Window : Form {
    private static readonly Color night = Color.FromArgb(0, 0, 0), amber = Color.FromArgb(0xF7, 0xA4, 0x3A), dark = Color.FromArgb(0x1A, 0x11, 0x04), text2 = Color.FromArgb(0xB0, 0xAE, 0xAA), track = Color.FromArgb(0x26, 0x26, 0x26);
    private readonly bool removing;
    private readonly Label state = new() { AutoSize = false, TextAlign = ContentAlignment.TopCenter, ForeColor = text2, BackColor = Color.Transparent };
    private readonly Button yes = new() { FlatStyle = FlatStyle.Flat, BackColor = amber, ForeColor = dark, Cursor = Cursors.Hand, Visible = false };
    private double value;
    private bool busy;
    public bool Done { get; private set; }

    public Window(bool removing) {
        this.removing = removing;
        Text = "DalyCinema";
        Icon = Icon.ExtractAssociatedIcon(Assembly.GetExecutingAssembly().Location);
        FormBorderStyle = FormBorderStyle.FixedSingle; MaximizeBox = false; MinimizeBox = false; StartPosition = FormStartPosition.CenterScreen;
        BackColor = night; DoubleBuffered = true; KeyPreview = true;
        ClientSize = new(S(380), S(260));
        Font = new("Segoe UI", 10);
        state.SetBounds(S(32), S(138), S(316), S(56));
        yes.SetBounds(S(120), S(200), S(140), S(38)); yes.FlatAppearance.BorderSize = 0; yes.Font = new("Segoe UI Semibold", 10);
        yes.Click += (_, _) => Go();
        Controls.AddRange([state, yes]);
        KeyDown += (_, e) => { if (e.KeyCode == Keys.Escape) Close(); };
        FormClosing += (_, e) => e.Cancel = busy;
        Shown += (_, _) => Begin();
    }
    private int S(int n) => n * DeviceDpi / 96;

    private void Begin() {
        if (removing) { Say(Words.L("Вход и\u00A0скачанное удалятся вместе с\u00A0приложением"), Words.L("Удалить")); return; }
        if (Steps.Unfit() is { } why) { Say(why); return; }
        Go();
    }
    private void Say(string text, string? button = null) { state.Text = text; yes.Visible = button != null; yes.Text = button ?? ""; if (button != null) yes.Focus(); Invalidate(); }
    private async void Go() {
        busy = true; value = 0;
        Say(removing ? Words.L("Удаляем…") : Words.L("Устанавливаем…"));
        try {
            var last = 0;
            await Task.Run(() => { if (removing) Steps.Remove(); else Steps.Install(p => { var now = (int)(p * 300); if (now == last) return; last = now; BeginInvoke(() => { value = p; Invalidate(); }); }); });
            busy = false; Done = true;
            if (!removing) Steps.Launch();
            Close();
        } catch (Exception e) {
            busy = false; value = 0;
            Say(e is IOException { HResult: unchecked((int)0x80070070) } ? Words.L("На\u00A0диске не\u00A0хватает места") : $"{Words.L("Не\u00A0получилось")}. {e.Message}", Words.L("Повторить"));
        }
    }

    protected override void OnPaint(PaintEventArgs e) {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        // Знак «Проектор» — design/brand/glyph.svg
        var k = S(64) / 100f;
        var was = g.Save();
        g.TranslateTransform((ClientSize.Width - S(64)) / 2f, S(40)); g.ScaleTransform(k, k);
        using (var ink = new SolidBrush(amber)) using (var bar = new Pen(amber, 10.5f) { StartCap = LineCap.Round, EndCap = LineCap.Round }) using (var edge = new Pen(amber, 8) { LineJoin = LineJoin.Round }) {
            PointF[] beam = [new(35, 31), new(35, 69), new(66, 50)];
            g.DrawLine(bar, 19, 25, 19, 75); g.FillPolygon(ink, beam); g.DrawPolygon(edge, beam); g.FillEllipse(ink, 74.5f, 42.5f, 15, 15);
        }
        g.Restore(was);
        if (!busy || removing) return;
        var (x, y, w, h) = (S(90), S(212), S(200), Math.Max(2, S(3)));
        using var back = new SolidBrush(track); using var front = new SolidBrush(amber);
        g.FillRectangle(back, x, y, w, h); g.FillRectangle(front, x, y, (float)(w * value), h);
    }
    /// <summary>Чёрная рамка окна вместо белой</summary>
    protected override void OnHandleCreated(EventArgs e) { base.OnHandleCreated(e); var on = 1; _ = DwmSetWindowAttribute(Handle, 20, ref on, 4); }
    [System.Runtime.InteropServices.DllImport("dwmapi.dll")] private static extern int DwmSetWindowAttribute(IntPtr window, int what, ref int value, int size);
}
