using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace DalyCinema;

/// <summary>Помощник `dalycinema-agent.exe` рядом с приложением: без окна, с пустой средой, не живёт дольше приложения</summary>
sealed class AgentProcess : IAgentProcess {
    private static readonly string exe = Path.Combine(AppContext.BaseDirectory, "dalycinema-agent.exe");
    /// <summary>false — приложение собрано без помощника</summary>
    public static bool Exists => File.Exists(exe);

    private readonly Process process;
    public Stream Input { get; }
    public Stream Output { get; }
    public Task Exited { get; }

    public AgentProcess(string arguments = "run --stdio") {
        var how = new ProcessStartInfo(exe, arguments) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true, WorkingDirectory = AppContext.BaseDirectory };
        // В среде бывают чужие ключи и прокси. Без SystemRoot в Windows нет ни сети, ни сертификатов
        how.Environment.Clear();
        foreach (var name in new[] { "SystemRoot", "windir", "SystemDrive" }) if (Environment.GetEnvironmentVariable(name) is { } v) how.Environment[name] = v;
        process = Process.Start(how) ?? throw new Win32Exception();
        Job.Hold(process);
        (Input, Output, Exited) = (process.StandardInput.BaseStream, process.StandardOutput.BaseStream, process.WaitForExitAsync());
        // Непрочитанный stderr однажды заполнился бы и остановил помощника
        _ = Drain(process.StandardError.BaseStream);
    }
    private static async Task Drain(Stream s) { try { await s.CopyToAsync(Stream.Null).ConfigureAwait(false); } catch (Exception e) when (e is IOException or ObjectDisposedException) { } }
    public void Kill() { try { process.Kill(); } catch (Exception e) when (e is InvalidOperationException or Win32Exception) { } }
    public void Dispose() { try { Input.Dispose(); } catch (IOException) { } Output.Dispose(); process.Dispose(); }
}

/// <summary>Задание Windows: последняя ручка закрылась — процессы в нём закрыты, даже если приложение упало</summary>
static class Job {
    private static readonly IntPtr handle = Make();
    private static IntPtr Make() {
        var job = CreateJobObject(IntPtr.Zero, null);
        var limits = new Extended { Basic = { Flags = 0x2000 } }; // KILL_ON_JOB_CLOSE
        SetInformationJobObject(job, 9, ref limits, (uint)Marshal.SizeOf<Extended>());
        return job;
    }
    /// <summary>Не вышло — не беда: помощник выходит и сам, когда закрывается его stdin</summary>
    public static void Hold(Process p) { if (handle != IntPtr.Zero) AssignProcessToJobObject(handle, p.Handle); }

    [StructLayout(LayoutKind.Sequential)]
    private struct Limits { public long ProcessTime, JobTime; public uint Flags; public nuint Least, Most; public uint Active; public nuint Affinity; public uint Priority, Scheduling; }
    [StructLayout(LayoutKind.Sequential)]
    private struct Extended { public Limits Basic; public ulong Reads, Writes, Others, ReadBytes, WriteBytes, OtherBytes; public nuint ProcessMemory, JobMemory, PeakProcess, PeakJob; }
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] private static extern IntPtr CreateJobObject(IntPtr attributes, string? name);
    [DllImport("kernel32.dll", SetLastError = true)] private static extern bool SetInformationJobObject(IntPtr job, int kind, ref Extended info, uint size);
    [DllImport("kernel32.dll", SetLastError = true)] private static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
}
