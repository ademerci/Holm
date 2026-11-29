using System;
using System.Runtime.InteropServices;
using Holm.Platform;
using WinNotch;

namespace Holm.Platform.Windows;

/// <summary>The WPF app's WatchFullscreen: the shell says whether a fullscreen app is in front, and whose window it is.</summary>
public sealed class WindowsForegroundPlatform : IForegroundPlatform
{
    const uint EVENT_SYSTEM_FOREGROUND = 0x0003, WINEVENT_OUTOFCONTEXT = 0x0000, WINEVENT_SKIPOWNPROCESS = 0x0002;

    WinEventProc? _proc; // kept alive while the hook is in

    public ForegroundWindow Read(int x, int y, int width, int height)
    {
        IntPtr foreground = Native.GetForegroundWindow();
        if (foreground == IntPtr.Zero) return default;
        // The shell's answer covers all monitors, so also check that the window is on ours.
        bool onOurs = MonitorFromWindow(foreground, 2 /* NEAREST */) == MonitorFromPoint(new Point { X = x + width / 2, Y = y + height / 2 }, 2);
        if (!onOurs) return default;
        string name = Native.ProcessNameOf(foreground);
        // The shell keeps saying "fullscreen" while a game runs in the background after you tab out of it,
        // so it only counts when the window in front really covers our screen (and isn't the desktop).
        bool fullscreen = Native.SHQueryUserNotificationState(out int state) == 0 && state is 2 or 3 or 4
            && !name.Equals("explorer", StringComparison.OrdinalIgnoreCase)
            && Native.GetWindowRect(foreground, out var r) && r.Left <= x && r.Top <= y && r.Right >= x + width && r.Bottom >= y + height;
        return new ForegroundWindow(fullscreen, name, Native.IsZoomed(foreground));
    }

    // Out of context, the events arrive through the message loop of the thread that set the hook: the UI thread.
    public void WatchChanges(Action changed)
    {
        if (_proc != null) return;
        _proc = (_, _, _, _, _, _, _) => changed();
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, IntPtr.Zero, _proc, 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    }

    delegate void WinEventProc(IntPtr hook, uint evt, IntPtr hwnd, int idObject, int idChild, uint thread, uint time);

    [StructLayout(LayoutKind.Sequential)] struct Point { public int X, Y; }
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr hwnd, uint flags);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromPoint(Point point, uint flags);
    [DllImport("user32.dll")] static extern IntPtr SetWinEventHook(uint min, uint max, IntPtr module, WinEventProc proc, uint processId, uint threadId, uint flags);
}
