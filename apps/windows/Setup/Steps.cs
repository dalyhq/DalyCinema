using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Reflection;
using System.Threading;
using Microsoft.Win32;

namespace DalyCinema.Setup;

/// <summary>Что происходит с диском и реестром. Всё — внутри профиля человека, права администратора не нужны</summary>
static class Steps {
    private static string Local => Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
    /// <summary>Проверка: ставим в её папку, а меню «Пуск», реестр и настоящую копию не трогаем. Приложение понимает `DALYCINEMA_HOME` так же</summary>
    private static readonly string? apart = Environment.GetEnvironmentVariable("DALYCINEMA_HOME") is { Length: > 0 } h ? h : null;
    public static string Target { get; } = apart != null ? Path.Combine(Path.GetFullPath(apart), "app") : Path.Combine(Local, "Programs", "DalyCinema");
    /// <summary>Приложение, которое попросило себя обновить; null — установщик запустил человек</summary>
    public static int? Caller { get; set; }
    private static string Exe => Path.Combine(Target, "DalyCinema.exe");
    /// <summary>Вход, кэш и скачанное для просмотра без сети</summary>
    private static string Data => Path.Combine(Local, "DalyCinema");
    private const string Uninstall = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\DalyCinema", Link = @"Software\Classes\dalycinema", Run = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private static string StartMenu => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Programs), "DalyCinema.lnk");
    private static string Desktop => Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory), "DalyCinema.lnk");

    public static Stream? Payload => Assembly.GetExecutingAssembly().GetManifestResourceStream("payload.zip");
    /// <summary>Почему поставить нельзя; null — можно</summary>
    public static string? Unfit() {
        if (!Environment.Is64BitOperatingSystem) return Words.L("Нужна 64-разрядная Windows");
        using var v = Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        return int.TryParse(v?.GetValue("CurrentBuildNumber") as string, out var n) && n < 19041 ? Words.L("Нужна Windows 10 версии 2004 или новее") : null;
    }

    /// <summary>Ставит или обновляет. Прежняя версия остаётся на месте, пока новая не распакована целиком</summary>
    public static void Install(Action<double> progress) {
        var (fresh, old) = (Target + ".new", Target + ".old");
        var first = !File.Exists(Exe);
        Wipe(fresh); Wipe(old);
        Unpack(fresh, p => progress(p * 0.94));
        Quit();
        if (Directory.Exists(Target)) Patient(() => Directory.Move(Target, old));
        try { Patient(() => Directory.Move(fresh, Target)); } catch { if (Directory.Exists(old) && !Directory.Exists(Target)) Directory.Move(old, Target); throw; }
        progress(0.97);
        if (apart == null) {
            Shortcut(StartMenu);
            // При обновлении на рабочий стол не возвращаемся: человек мог убрать значок сам
            if (first) Shortcut(Desktop);
            Register();
        }
        try { Wipe(old); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        progress(1);
    }
    private static void Unpack(string to, Action<double> progress) {
        using var zip = new ZipArchive(Payload ?? throw new InvalidDataException("payload"), ZipArchiveMode.Read);
        var root = Path.GetFullPath(to) + Path.DirectorySeparatorChar;
        long all = Math.Max(1, zip.Entries.Sum(e => e.Length)), done = 0;
        var buffer = new byte[1 << 20];
        foreach (var e in zip.Entries) {
            var file = Path.GetFullPath(Path.Combine(root, e.FullName));
            if (!file.StartsWith(root, StringComparison.OrdinalIgnoreCase)) throw new InvalidDataException(e.FullName);
            if (e.Name.Length == 0) { Directory.CreateDirectory(file); continue; }
            Directory.CreateDirectory(Path.GetDirectoryName(file)!);
            using var from = e.Open();
            using var into = File.Create(file);
            for (int n; (n = from.Read(buffer, 0, buffer.Length)) > 0; progress((double)(done += n) / all)) into.Write(buffer, 0, n);
        }
    }
    private static void Register() {
        var version = FileVersionInfo.GetVersionInfo(Exe).ProductVersion ?? "";
        using (var k = Registry.CurrentUser.CreateSubKey(Uninstall)) {
            k.SetValue("DisplayName", "DalyCinema"); k.SetValue("DisplayVersion", version); k.SetValue("Publisher", "DalyCinema"); k.SetValue("DisplayIcon", Exe); k.SetValue("InstallLocation", Target);
            k.SetValue("UninstallString", $"\"{Path.Combine(Target, "uninstall.exe")}\""); k.SetValue("QuietUninstallString", $"\"{Path.Combine(Target, "uninstall.exe")}\" --quiet");
            k.SetValue("EstimatedSize", (int)(new DirectoryInfo(Target).EnumerateFiles("*", SearchOption.AllDirectories).Sum(f => f.Length) / 1024), RegistryValueKind.DWord);
            k.SetValue("NoModify", 1, RegistryValueKind.DWord); k.SetValue("NoRepair", 1, RegistryValueKind.DWord);
        }
        // Приглашения и возврат со входа: dalycinema://…
        using (var k = Registry.CurrentUser.CreateSubKey(Link)) { k.SetValue("", "URL:DalyCinema"); k.SetValue("URL Protocol", ""); }
        using (var k = Registry.CurrentUser.CreateSubKey(Link + @"\shell\open\command")) k.SetValue("", $"\"{Exe}\" \"%1\"");
    }
    private static void Shortcut(string at) {
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"))!;
        var s = shell.CreateShortcut(at);
        s.TargetPath = Exe; s.WorkingDirectory = Target; s.Save();
    }
    public static void Launch(string with = "") { using var p = Process.Start(new ProcessStartInfo(Exe, with) { WorkingDirectory = Target, UseShellExecute = true }); }
    /// <summary>Обновить не вышло. Приложение ещё работает — само увидит наш ответ; уже закрыли — открываем снова</summary>
    public static void Return() { try { if (!Ours().Any()) Launch("--stale"); Wipe(Target + ".new"); } catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.ComponentModel.Win32Exception) { } }

    /// <summary>Просим приложение закрыться само — агент успевает попрощаться с сервером; не вышло за десять секунд — закрываем</summary>
    private static void Quit() {
        if (!Ours().Any()) return;
        // Позвавшее нас могли открыть и из другой папки: закрыть его может только такое же
        Ask("--quit", Ours().Where(p => p.Id == Caller).Select(PathOf).FirstOrDefault());
        for (var i = 0; i < 100 && Ours().Any(); i++) Thread.Sleep(100);
        Close();
    }
    private static void Close() {
        foreach (var p in Ours()) try { p.Kill(); p.WaitForExit(3000); } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
    }
    private static void Ask(string what, string? whom = null) { try { using var p = Process.Start(new ProcessStartInfo(whom ?? Exe, what) { UseShellExecute = false }); p?.WaitForExit(10_000); } catch (Exception e) when (e is IOException or System.ComponentModel.Win32Exception) { } }
    /// <summary>Только запущенное из нашей папки и то, что нас позвало: чужие программы с таким же именем не трогаем</summary>
    private static IEnumerable<Process> Ours() => new[] { "DalyCinema", "dalycinema-agent" }.SelectMany(Process.GetProcessesByName).Where(p => p.Id == Caller || PathOf(p)?.StartsWith(Target + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase) == true).ToList();
    private static string? PathOf(Process p) { try { return p.MainModule?.FileName; } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { return null; } }

    /// <summary>Убирает приложение, вход и скачанное. Идёт из временной папки: из своей себя не удалить</summary>
    public static void Remove() {
        Quit();
        // Токены в хранилище Windows, уведомления и свои записи приложение убирает само
        if (File.Exists(Exe)) Ask("--goodbye");
        // Не ответило вовремя — папку оно держать не должно
        Close();
        if (apart == null) {
            foreach (var f in new[] { StartMenu, Desktop }) File.Delete(f);
            Registry.CurrentUser.DeleteSubKeyTree(Link, false);
            using var k = Registry.CurrentUser.OpenSubKey(Run, true);
            k?.DeleteValue("DalyCinema", false);
        }
        // Тихое удаление ждёт нас прямо из этой папки: запущенный файл не удалить, зато можно унести
        var self = Path.Combine(Target, "uninstall.exe");
        if (File.Exists(self)) try { File.Move(self, Path.Combine(Path.GetTempPath(), $"DalyCinema-{Guid.NewGuid():N}.old")); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        Patient(() => Wipe(Target));
        if (apart != null) return;
        try { Wipe(Data); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        Registry.CurrentUser.DeleteSubKeyTree(Uninstall, false);
    }
    private static void Wipe(string dir) { if (Directory.Exists(dir)) Directory.Delete(dir, true); }
    /// <summary>Антивирус держит только что записанные файлы пару секунд</summary>
    private static void Patient(Action work) { for (var i = 0; ; i++) try { work(); return; } catch (Exception e) when (e is IOException or UnauthorizedAccessException && i < 20) { Thread.Sleep(250); } }
}
