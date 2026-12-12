using System;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using Holm.Platform;
using WinNotch;

namespace Holm.Platform.Windows;

/// <summary>Downloads through the known folder, Explorer for opening and showing (as the WPF app's Shell).</summary>
public sealed class WindowsShellPlatform : IShellPlatform
{
    public string DownloadsFolder() => Native.DownloadsFolder();

    public void Open(string path)
    {
        if (!SecurityGuards.TryNormalizeOpenTarget(path, out string safeTarget))
            throw new InvalidOperationException("Refused to open unsafe target.");
        // The click went to us, so we may hand the foreground to whatever opens; otherwise Windows would only flash it.
        AllowSetForegroundWindow(-1);
        Process.Start(new ProcessStartInfo(safeTarget) { UseShellExecute = true })?.Dispose();
    }

    public bool OpenApp(string appId)
    {
        if (!SecurityGuards.IsSafeWindowsAppId(appId)) return false;
        try
        {
            AllowSetForegroundWindow(-1);
            var start = new ProcessStartInfo(ExplorerPath) { UseShellExecute = false };
            start.ArgumentList.Add(@"shell:AppsFolder\" + appId);
            Process.Start(start)?.Dispose();
            return true;
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or InvalidOperationException) { return false; }
    }

    public void Reveal(string path)
    {
        if (!SecurityGuards.TryNormalizeRevealPath(path, out string safePath))
            throw new InvalidOperationException("Refused to reveal unsafe path.");
        AllowSetForegroundWindow(-1);
        if (safePath.EndsWith('\\'))
        {
            var start = new ProcessStartInfo(ExplorerPath) { UseShellExecute = false };
            start.ArgumentList.Add(safePath);
            Process.Start(start)?.Dispose();
            return;
        }
        // Explorer wants exactly /select,"path" (quotes around the path only); safePath has no quotes, control chars, or trailing '\'.
        Process.Start(new ProcessStartInfo(ExplorerPath, $"/select,\"{safePath}\"") { UseShellExecute = false })?.Dispose();
    }

    static string ExplorerPath => ResolveExplorer(Environment.GetFolderPath(Environment.SpecialFolder.Windows));

    internal static string ResolveExplorer(string windowsFolder)
    {
        if (string.IsNullOrWhiteSpace(windowsFolder)) throw new InvalidOperationException("The Windows folder is unavailable.");
        return Path.Combine(windowsFolder, "explorer.exe");
    }

    public string SystemDrive() => Path.GetPathRoot(Environment.SystemDirectory) ?? @"C:\";

    public void OpenStorage() => Open("ms-settings:storagesense");

    /// <summary>Win+Print Screen and the Snipping Tool save there (the WPF app's folder).</summary>
    public string? ScreenshotsFolder() => Native.ScreenshotsFolder();

    public bool IsScreenshot(string path) => true;

    [DllImport("user32.dll")] static extern bool AllowSetForegroundWindow(int processId);
}
