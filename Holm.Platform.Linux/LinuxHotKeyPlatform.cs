using System;
using System.Runtime.InteropServices;
using System.Threading;
using Holm.Platform;

namespace Holm.Platform.Linux;

/// <summary>
/// The combination (Ctrl+H unless chosen otherwise) as a key grab on the X root window: the X server hands that one combination to Holm alone, on a
/// connection of its own that a thread waits on. The grab is made once per lock state (Caps Lock, Num Lock), since X
/// counts them as modifiers. Under Wayland only X windows are covered: a key pressed in a Wayland app isn't seen.
/// </summary>
public sealed class LinuxHotKeyPlatform : IHotKeyPlatform
{
    const string X11 = "libX11.so.6";
    const int KeyPress = 2;

    readonly object _gate = new();
    IntPtr _display;
    int _keycode;
    uint _modifiers;
    HotKeyCombo? _combo;
    volatile bool _grabbed;

    public event Action? Pressed;

    public bool Start(HotKeyCombo? combo = null)
    {
        combo ??= HotKeyCombo.Default;
        if (!combo.IsValid) combo = HotKeyCombo.Default;
        lock (_gate)
        {
            try
            {
                if (_display == IntPtr.Zero)
                {
                    if (XInitThreads() == 0) return false;
                    _display = XOpenDisplay(IntPtr.Zero);
                    if (_display == IntPtr.Zero) return false;
                    X11Grab.InstallErrorHandler();
                    new Thread(Listen) { IsBackground = true, Name = "Holm hot key" }.Start();
                }
                if (_grabbed)
                {
                    if (combo == _combo) return true;
                    UngrabLocked();
                }
                int keycode = XKeysymToKeycode(_display, combo.X11Keysym);
                if (keycode == 0) return false;
                uint modifiers = combo.X11Modifiers;
                if (!X11Grab.TryGrab(_display, keycode, modifiers)) return false;
                _keycode = keycode;
                _modifiers = modifiers;
                _combo = combo;
                _grabbed = true;
                return true;
            }
            catch (DllNotFoundException) { return false; }
            catch (EntryPointNotFoundException) { return false; }
        }
    }

    public void Stop()
    {
        lock (_gate) UngrabLocked();
    }

    void UngrabLocked()
    {
        if (!_grabbed || _display == IntPtr.Zero) return;
        X11Grab.Ungrab(_display, _keycode, _modifiers);
        XFlush(_display);
        _grabbed = false;
        _combo = null;
    }

    void Listen()
    {
        var e = new long[24];
        while (true)
        {
            if (XNextEvent(_display, e) != 0) break;
            if ((int)e[0] == KeyPress && _grabbed) Pressed?.Invoke();
        }
    }

    [DllImport(X11)] static extern int XInitThreads();
    [DllImport(X11)] static extern IntPtr XOpenDisplay(IntPtr name);
    [DllImport(X11)] static extern int XKeysymToKeycode(IntPtr display, int keysym);
    [DllImport(X11)] static extern int XFlush(IntPtr display);
    [DllImport(X11)] static extern int XNextEvent(IntPtr display, long[] e);
}

/// <summary>
/// Key grabs on the X root window, shared by the hot key and the media keys: X has one error handler per process, and
/// a grab another app already holds comes back only as an asynchronous error. A grab is made once per lock state
/// (Caps Lock, Num Lock), since X counts them as modifiers.
/// </summary>
static class X11Grab
{
    const string X11 = "libX11.so.6";
    const uint LockMask = 1 << 1, Mod2Mask = 1 << 4; // Mod2 is Num Lock on every current keymap
    const int GrabModeAsync = 1;

    static readonly uint[] LockStates = { 0, LockMask, Mod2Mask, LockMask | Mod2Mask };
    static readonly object Gate = new();
    static volatile IntPtr _grabbingDisplay;
    static volatile bool _grabFailed, _installed;

    public static void InstallErrorHandler()
    {
        lock (Gate)
        {
            if (_installed) return;
            XSetErrorHandler(HandleErrors);
            _installed = true;
        }
    }

    /// <summary>Grabs the key in every lock state, or nothing when any of them is taken.</summary>
    public static bool TryGrab(IntPtr display, int keycode, uint modifiers)
    {
        IntPtr root = XDefaultRootWindow(display);
        bool failed;
        lock (Gate)
        {
            _grabFailed = false;
            _grabbingDisplay = display;
            try
            {
                foreach (uint locks in LockStates)
                    XGrabKey(display, keycode, modifiers | locks, root, false, GrabModeAsync, GrabModeAsync);
                XSync(display, false);
                failed = _grabFailed;
            }
            finally
            {
                _grabbingDisplay = IntPtr.Zero;
            }
        }
        if (failed)
        {
            Ungrab(display, keycode, modifiers);
            XSync(display, false);
        }
        return !failed;
    }

    public static void Ungrab(IntPtr display, int keycode, uint modifiers)
    {
        IntPtr root = XDefaultRootWindow(display);
        foreach (uint locks in LockStates) XUngrabKey(display, keycode, modifiers | locks, root);
    }

    static readonly ErrorHandler HandleErrors = (display, _) =>
    {
        if (display == _grabbingDisplay) _grabFailed = true;
        return 0;
    };

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)] delegate int ErrorHandler(IntPtr display, IntPtr error);

    [DllImport(X11)] static extern IntPtr XDefaultRootWindow(IntPtr display);
    [DllImport(X11)] static extern int XGrabKey(IntPtr display, int keycode, uint modifiers, IntPtr window, bool ownerEvents, int pointerMode, int keyboardMode);
    [DllImport(X11)] static extern int XUngrabKey(IntPtr display, int keycode, uint modifiers, IntPtr window);
    [DllImport(X11)] static extern int XSync(IntPtr display, bool discard);
    [DllImport(X11)] static extern IntPtr XSetErrorHandler(ErrorHandler handler);
}
