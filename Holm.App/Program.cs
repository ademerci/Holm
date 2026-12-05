using Avalonia;
using System;
using System.IO;

namespace Holm.App;

class Program
{
    internal static Action? WakeRunningInstance;

    // Initialization code. Don't use any Avalonia, third-party APIs or any
    // SynchronizationContext-reliant code before AppMain is called: things aren't initialized
    // yet and stuff might break.
    [STAThread]
    public static void Main(string[] args)
    {
        // One Holm at a time, the same way on every system: the first one holds a lock file, a second start finds it
        // taken and quits. The lock goes with the process, also when it crashes.
        // As in the WPF app: Holm --diag writes what it does to diag.log next to the settings.
        WinNotch.Diag.Enabled = Array.IndexOf(args, "--diag") >= 0 || File.Exists(Path.Combine(WinNotch.Diag.Folder, "diag.on"));
        // XDG_RUNTIME_DIR is only trusted when it is a real directory of this user, read from the opened directory.
        if (OperatingSystem.IsLinux()) WinNotch.SecurityGuards.RuntimeDirectoryOwner = Holm.Platform.UnixIdentityPlatform.IsOwnedByCurrentUser;
        // Restarting (a new design): the old Holm is still letting go of the lock, so wait for it a few seconds.
        bool restart = Array.IndexOf(args, "--restart") >= 0;
        var instance = SingleInstance();
        for (int i = 0; instance == null && restart && i < 50; i++)
        {
            System.Threading.Thread.Sleep(200);
            instance = SingleInstance();
        }
        using var _ = instance;
        if (instance == null)
        {
            WinNotch.InstanceWake.Signal(WinNotch.Diag.Folder);
            return;
        }
#if HOLM_WINDOWS
        if (WinNotch.Diag.DevFolder == null && Holm.Platform.Windows.WindowsStoreInstance.IsRunning())
        {
            WinNotch.Diag.Log("The Microsoft Store copy of Holm is already running.");
            return;
        }
#endif
        using var wake = WinNotch.InstanceWake.Listen(WinNotch.Diag.Folder, () => WakeRunningInstance?.Invoke());
        L10n.Initialize(WinNotch.AppSettings.Load().Language);
        BuildAvaloniaApp().StartWithClassicDesktopLifetime(args);
    }

    static IDisposable? SingleInstance()
    {
        try
        {
            string folder = WinNotch.Diag.Folder;
            if (!OperatingSystem.IsWindows())
            {
                var dirMode = UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute;
                Directory.CreateDirectory(folder, dirMode);
                TrySetUnixMode(folder, dirMode);
                // The data folder and what older versions left in it (logs, queues, settings) are for this user alone.
                WinNotch.SecurityGuards.SecureDataFolder(folder);
            }
            else
            {
                Directory.CreateDirectory(folder);
            }

            string lockPath = Path.Combine(folder, "holm-app.lock");
            // Not the WPF app's mutex: on Windows the port runs next to an installed Holm.
            if (!OperatingSystem.IsWindows())
            {
                var fileMode = UnixFileMode.UserRead | UnixFileMode.UserWrite;
                var stream = new FileStream(lockPath, new FileStreamOptions
                {
                    Mode = FileMode.OpenOrCreate,
                    Access = FileAccess.ReadWrite,
                    Share = FileShare.None,
                    UnixCreateMode = fileMode,
                });
                TrySetUnixMode(lockPath, fileMode);
                return stream;
            }
            return new FileStream(lockPath, FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.None);
        }
        catch (IOException) { return null; } // held by the running one
        catch (UnauthorizedAccessException) { return new MemoryStream(); } // can't tell: start rather than not at all
    }

    [System.Runtime.Versioning.UnsupportedOSPlatform("windows")]
    static void TrySetUnixMode(string path, UnixFileMode mode)
    {
        try { File.SetUnixFileMode(path, mode); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or PlatformNotSupportedException) { }
    }

    // Avalonia configuration, don't remove; also used by visual designer.
    public static AppBuilder BuildAvaloniaApp()
        => AppBuilder.Configure<App>()
            .UsePlatformDetect()
#if DEBUG
            .WithDeveloperTools()
#endif
            .WithInterFont()
            .With(Gpu ? new Win32PlatformOptions() : new Win32PlatformOptions { RenderingMode = new[] { Win32RenderingMode.Software } })
            .With(Gpu ? new X11PlatformOptions() : new X11PlatformOptions { RenderingMode = new[] { X11RenderingMode.Software } })
            .LogToTrace();

    /// <summary>
    /// Holm draws on the CPU (Skia's raster backend), not the graphics card. Its windows are small and mostly still, and
    /// the GPU path costs far more than it saves: ANGLE/Direct3D, the graphics driver and Skia's GPU caches held about
    /// 290 MB of private memory in an idle Holm on Windows (340 MB with them, 51 MB without, tools/Measure-Footprint.ps1).
    /// HOLM_GPU=1 brings the graphics card back, should a system draw badly without it.
    /// </summary>
    static bool Gpu => Environment.GetEnvironmentVariable("HOLM_GPU") == "1";
}
