using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
using Holm.Platform;

namespace Holm.Platform.Linux;

/// <summary>
/// The volume and media keys as key grabs on the X root window, so the desktop doesn't show its own pop-up next to the
/// notch's. X has no way to hand a grabbed key back, so every press goes to Holm, also when the notch is hidden for a
/// fullscreen app (the volume still changes, just without a pop-up). A desktop that already holds a key (GNOME, KDE)
/// keeps it: that key is simply left to the desktop. Under Wayland only X windows are covered.
/// </summary>
public sealed class LinuxMediaKeysPlatform : IMediaKeysPlatform
{
    const string X11 = "libX11.so.6";
    const int KeyPress = 2;

    /// <summary>The XF86 keysyms of each key (X11/XF86keysym.h).</summary>
    internal static readonly (int Keysym, MediaKey Key)[] Keys =
    {
        (0x1008FF12, MediaKey.VolumeMute),
        (0x1008FF11, MediaKey.VolumeDown),
        (0x1008FF13, MediaKey.VolumeUp),
        (0x1008FF17, MediaKey.NextTrack),
        (0x1008FF16, MediaKey.PreviousTrack),
        (0x1008FF15, MediaKey.StopMedia),
        (0x1008FF14, MediaKey.PlayPause),
    };

    readonly object _gate = new();
    readonly Dictionary<int, MediaKey> _grabbed = new();
    IntPtr _display;
    volatile Action<MediaKey>? _press;

    public bool IsSupported => Environment.GetEnvironmentVariable("DISPLAY") is { Length: > 0 };

    public bool Start(Func<MediaKey, bool> takes, Action<MediaKey> press)
    {
        lock (_gate)
        {
            StopLocked();
            try
            {
                if (_display == IntPtr.Zero)
                {
                    if (XInitThreads() == 0) return false;
                    _display = XOpenDisplay(IntPtr.Zero);
                    if (_display == IntPtr.Zero) return false;
                    X11Grab.InstallErrorHandler();
                    new Thread(Listen) { IsBackground = true, Name = "Holm media keys" }.Start();
                }
                foreach (var (keysym, key) in Keys)
                {
                    int keycode = XKeysymToKeycode(_display, keysym);
                    if (keycode != 0 && !_grabbed.ContainsKey(keycode) && X11Grab.TryGrab(_display, keycode, 0))
                        _grabbed[keycode] = key;
                }
                XFlush(_display);
                _press = press;
                return _grabbed.Count > 0;
            }
            catch (DllNotFoundException) { return false; }
            catch (EntryPointNotFoundException) { return false; }
        }
    }

    public void Stop()
    {
        lock (_gate) StopLocked();
    }

    void StopLocked()
    {
        _press = null;
        if (_display == IntPtr.Zero || _grabbed.Count == 0) return;
        foreach (int keycode in _grabbed.Keys) X11Grab.Ungrab(_display, keycode, 0);
        XFlush(_display);
        _grabbed.Clear();
    }

    void Listen()
    {
        var e = new int[48]; // XEvent is 192 bytes
        while (true)
        {
            if (XNextEvent(_display, e) != 0) break;
            if (e[0] != KeyPress) continue;
            MediaKey? key = null;
            lock (_gate) if (_grabbed.TryGetValue(KeyCode(e), out var k)) key = k;
            if (key is { } pressed) _press?.Invoke(pressed);
        }
    }

    /// <summary>XKeyEvent.keycode on 64-bit Linux: byte 84, after type, serial, send_event, display, four windows/time, four coordinates and state.</summary>
    internal static int KeyCode(int[] e) => e[21];

    [DllImport(X11)] static extern int XInitThreads();
    [DllImport(X11)] static extern IntPtr XOpenDisplay(IntPtr name);
    [DllImport(X11)] static extern int XKeysymToKeycode(IntPtr display, int keysym);
    [DllImport(X11)] static extern int XFlush(IntPtr display);
    [DllImport(X11)] static extern int XNextEvent(IntPtr display, int[] e);
}
