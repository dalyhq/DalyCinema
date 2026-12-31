using System.Runtime;
using System.Runtime.InteropServices;

namespace DalyCinema;

/// <summary>
/// Отдаёт оперативную память, которая без окна не нужна. Разбирать экраны ради этого незачем: проверено, почти всё занимают WinUI и видеокарта,
/// а они своего не возвращают. Нетронутое Windows убирает из оперативной памяти и вернёт, когда окно позовут
/// </summary>
static class Slim {
    public static void Down() {
        GCSettings.LargeObjectHeapCompactionMode = GCLargeObjectHeapCompactionMode.CompactOnce;
        GC.Collect(GC.MaxGeneration, GCCollectionMode.Aggressive, true, true);
        SetProcessWorkingSetSize(-1, -1, -1);
    }
    [DllImport("kernel32.dll")] private static extern bool SetProcessWorkingSetSize(nint process, nint least, nint most);
}
