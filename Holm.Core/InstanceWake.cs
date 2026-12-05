using System;
using System.IO;
using System.Net.Sockets;
using System.Runtime.Versioning;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch;

/// <summary>
/// Wakes a running Holm instance when a second instance is started: uses a per-folder named
/// <see cref="EventWaitHandle"/> on Windows and a 0600 Unix domain socket on Linux/Unix, blocking with zero idle CPU.
/// </summary>
internal static class InstanceWake
{
    public static bool Signal(string folder)
    {
        try
        {
            return OperatingSystem.IsWindows() ? SignalWindows(folder) : SignalUnix(folder);
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            return false;
        }
    }

    public static IDisposable? Listen(string folder, Action onWake)
    {
        try
        {
            return OperatingSystem.IsWindows() ? ListenWindows(folder, onWake) : ListenUnix(folder, onWake);
        }
        catch (Exception ex) when (ex is not OutOfMemoryException)
        {
            Diag.Log("Wake listener: " + ex.GetType().Name);
            return null;
        }
    }

    internal static string FolderTag(string folder)
    {
        string normalized = Path.GetFullPath(folder).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);
        if (OperatingSystem.IsWindows()) normalized = normalized.ToLowerInvariant();
        byte[] hash = SHA256.HashData(Encoding.UTF8.GetBytes(normalized));
        return Convert.ToHexString(hash.AsSpan(0, 8)).ToLowerInvariant();
    }

    internal static string UnixSocketPath(string folder)
    {
        string direct = Path.Combine(folder, "holm-wake.sock");
        // Linux struct sockaddr_un.sun_path holds at most 108 bytes including the trailing NUL.
        if (Encoding.UTF8.GetByteCount(direct) <= 100) return direct;
        return Path.Combine(SecurityGuards.GetPrivateTempDirectory("Wake"), $"wake-{FolderTag(folder)}.sock");
    }

    [SupportedOSPlatform("windows")]
    static string WindowsEventName(string folder) => @"Local\Holm_Wake_" + FolderTag(folder);

    [SupportedOSPlatform("windows")]
    static bool SignalWindows(string folder)
    {
        using var ev = EventWaitHandle.OpenExisting(WindowsEventName(folder));
        ev.Set();
        return true;
    }

    [SupportedOSPlatform("windows")]
    static IDisposable ListenWindows(string folder, Action onWake)
    {
        var ev = new EventWaitHandle(false, EventResetMode.AutoReset, WindowsEventName(folder));
        var cts = new CancellationTokenSource();
        var thread = new Thread(() =>
        {
            try
            {
                var handles = new WaitHandle[] { ev, cts.Token.WaitHandle };
                while (!cts.IsCancellationRequested)
                {
                    if (WaitHandle.WaitAny(handles) == 0)
                    {
                        try { onWake(); } catch (Exception ex) when (ex is not OutOfMemoryException) { }
                    }
                }
            }
            catch (ObjectDisposedException) { }
        }) { IsBackground = true, Name = "Holm wake" };
        thread.Start();
        return new WindowsWakeHandle(ev, cts, thread);
    }

    sealed class WindowsWakeHandle(EventWaitHandle ev, CancellationTokenSource cts, Thread thread) : IDisposable
    {
        int _disposed;

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _disposed, 1) != 0) return;
            try { cts.Cancel(); } catch { }
            try { thread.Join(500); } catch { }
            try { ev.Dispose(); } catch { }
            try { cts.Dispose(); } catch { }
        }
    }

    static bool SignalUnix(string folder)
    {
        string path = UnixSocketPath(folder);
        using var client = new Socket(AddressFamily.Unix, SocketType.Stream, ProtocolType.Unspecified);
        using var cts = new CancellationTokenSource(500);
        client.ConnectAsync(new UnixDomainSocketEndPoint(path), cts.Token).AsTask().GetAwaiter().GetResult();
        return true;
    }

    static IDisposable ListenUnix(string folder, Action onWake)
    {
        string path = UnixSocketPath(folder);
        string? dir = Path.GetDirectoryName(path);
        if (!string.IsNullOrEmpty(dir)) SecurityGuards.EnsurePrivateDirectory(dir);
        try { File.Delete(path); } catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }

        var listener = new Socket(AddressFamily.Unix, SocketType.Stream, ProtocolType.Unspecified);
        try
        {
            listener.Bind(new UnixDomainSocketEndPoint(path));
            SecurityGuards.SetPrivatePermissions(path);
            listener.Listen(4);
        }
        catch
        {
            listener.Dispose();
            try { File.Delete(path); } catch { }
            throw;
        }

        var cts = new CancellationTokenSource();
        _ = Task.Run(async () =>
        {
            while (!cts.IsCancellationRequested)
            {
                try
                {
                    using var client = await listener.AcceptAsync(cts.Token).ConfigureAwait(false);
                    try { onWake(); } catch (Exception ex) when (ex is not OutOfMemoryException) { }
                }
                catch (OperationCanceledException) { break; }
                catch (ObjectDisposedException) { break; }
                catch (SocketException) { if (cts.IsCancellationRequested) break; }
            }
        });
        return new UnixWakeHandle(listener, cts, path);
    }

    sealed class UnixWakeHandle(Socket listener, CancellationTokenSource cts, string path) : IDisposable
    {
        int _disposed;

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _disposed, 1) != 0) return;
            try { cts.Cancel(); } catch { }
            try { listener.Dispose(); } catch { }
            try { File.Delete(path); } catch { }
            try { cts.Dispose(); } catch { }
        }
    }
}
