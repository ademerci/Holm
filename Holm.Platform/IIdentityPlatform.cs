using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using Microsoft.Win32.SafeHandles;

namespace Holm.Platform;

/// <summary>Keeping a secret (the friends identity's private key) for this user only, and the user's name.</summary>
public interface IIdentityPlatform
{
    byte[] Protect(byte[] data, byte[] entropy);
    byte[] Unprotect(byte[] data, byte[] entropy);

    /// <summary>The account's full name ("Lena Hoffmann"), or its login name.</summary>
    string AccountName();
}

/// <summary>
/// Linux: sealed with AES-GCM under a key of this user's own, in a file only they can read (as ssh and
/// gpg keep theirs). Copying the settings to another computer leaves the secret behind, as with Windows' DPAPI.
/// The key file and its folder are opened with O_NOFOLLOW and checked on the open handle (type, owner, mode),
/// not by path, so a link swapped in between check and read is never followed; a new key is published with link(2),
/// which fails when another process published first instead of replacing its key.
/// </summary>
public class UnixIdentityPlatform : IIdentityPlatform
{
    static readonly object KeyGate = new();
    static readonly UnixFileMode PrivateDirMode = UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute;
    static readonly UnixFileMode PrivateFileMode = UnixFileMode.UserRead | UnixFileMode.UserWrite;
    static readonly UnixFileMode GroupOrOtherBits =
        UnixFileMode.GroupRead | UnixFileMode.GroupWrite | UnixFileMode.GroupExecute |
        UnixFileMode.OtherRead | UnixFileMode.OtherWrite | UnixFileMode.OtherExecute;

    // open(2) flags. Only O_DIRECTORY and O_NOFOLLOW differ between the x86 and the ARM kernels.
    const int OpenReadOnly = 0, OpenNonBlock = 0x800, OpenCloseExec = 0x80000;
    static readonly bool ArmFlags = RuntimeInformation.ProcessArchitecture is Architecture.Arm or Architecture.Arm64;
    static int OpenDirectory => ArmFlags ? 0x4000 : 0x10000;
    static int OpenNoFollow => ArmFlags ? 0x8000 : 0x20000;

    const int ENOENT = 2, EPERM = 1, EXDEV = 18, EMLINK = 31, ENOSYS = 38, ELOOP = 40, EOPNOTSUPP = 95;
    const int AtEmptyPath = 0x1000;
    const uint StatxBasicStats = 0x7FF;
    const uint FileTypeMask = 0xF000, RegularFile = 0x8000, DirectoryType = 0x4000;

    [DllImport("libc", EntryPoint = "open", SetLastError = true)] static extern int Open([MarshalAs(UnmanagedType.LPUTF8Str)] string path, int flags, uint mode);
    [DllImport("libc", EntryPoint = "link", SetLastError = true)] static extern int Link([MarshalAs(UnmanagedType.LPUTF8Str)] string oldPath, [MarshalAs(UnmanagedType.LPUTF8Str)] string newPath);
    [DllImport("libc", EntryPoint = "unlink", SetLastError = true)] static extern int Unlink([MarshalAs(UnmanagedType.LPUTF8Str)] string path);
    [DllImport("libc", EntryPoint = "geteuid")] static extern uint GetEffectiveUserId();
    // statx has the same layout on every architecture (struct stat does not: the fork's fixed 144-byte layout is x86_64 only).
    [DllImport("libc", EntryPoint = "statx", SetLastError = true)]
    static extern int Statx(int dirfd, [MarshalAs(UnmanagedType.LPUTF8Str)] string path, int flags, uint mask, byte[] buffer);

    readonly string _keyFile;

    public UnixIdentityPlatform(string folder) => _keyFile = Path.Combine(folder, "secret.key");

    /// <summary>Whether a Linux directory is a real directory (not a link) owned by this effective user (used for XDG_RUNTIME_DIR).</summary>
    public static bool IsOwnedByCurrentUser(string directory)
    {
        if (!OperatingSystem.IsLinux() || string.IsNullOrWhiteSpace(directory) || directory.Contains('\0')) return false;
        try
        {
            int fd = Open(directory, OpenReadOnly | OpenDirectory | OpenNoFollow | OpenNonBlock | OpenCloseExec, 0);
            if (fd < 0) return false;
            using var handle = new SafeFileHandle(new IntPtr(fd), ownsHandle: true);
            return TryStat(handle, out var stat) && stat.IsDirectory && stat.UserId == GetEffectiveUserId();
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException or BadImageFormatException or IOException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    public byte[] Protect(byte[] data, byte[] entropy)
    {
        byte[] key = Key(create: true);
        try
        {
            byte[] nonce = RandomNumberGenerator.GetBytes(12), tag = new byte[16], sealedData = new byte[data.Length];
            using (var aes = new AesGcm(key, 16)) aes.Encrypt(nonce, data, sealedData, tag, entropy);
            var result = new byte[1 + 12 + 16 + data.Length];
            result[0] = 1; // version
            nonce.CopyTo(result, 1);
            tag.CopyTo(result, 13);
            sealedData.CopyTo(result, 29);
            return result;
        }
        finally
        {
            CryptographicOperations.ZeroMemory(key);
        }
    }

    public byte[] Unprotect(byte[] data, byte[] entropy)
    {
        if (data.Length < 29 || data[0] != 1) throw new CryptographicException("Not sealed here.");
        byte[] key = Key(create: false);
        try
        {
            var plain = new byte[data.Length - 29];
            using (var aes = new AesGcm(key, 16)) aes.Decrypt(data.AsSpan(1, 12), data.AsSpan(29), data.AsSpan(13, 16), plain, entropy);
            return plain;
        }
        finally
        {
            CryptographicOperations.ZeroMemory(key);
        }
    }

    byte[] Key(bool create)
    {
        lock (KeyGate)
        {
            string dir = Path.GetDirectoryName(Path.GetFullPath(_keyFile))!;
            if (!create && !Directory.Exists(dir)) throw new CryptographicException("No key on this computer.");
            EnsurePrivateFolder(dir);

            byte[]? existing = TryReadKey();
            if (existing != null) return existing;
            if (!create) throw new CryptographicException("No key on this computer.");

            byte[] key = RandomNumberGenerator.GetBytes(32);
            string temp = Path.Combine(dir, ".secret-" + Convert.ToHexString(RandomNumberGenerator.GetBytes(8)).ToLowerInvariant() + ".tmp");
            try
            {
                var options = new FileStreamOptions
                {
                    Mode = FileMode.CreateNew,
                    Access = FileAccess.Write,
                    Share = FileShare.None,
                };
                if (!OperatingSystem.IsWindows())
                    options.UnixCreateMode = PrivateFileMode;
                // Created for the user alone before anything is written into it, then atomically published.
                using (var file = new FileStream(temp, options))
                {
                    file.Write(key);
                    file.Flush(flushToDisk: true);
                }
                if (!OperatingSystem.IsWindows())
                {
                    try { File.SetUnixFileMode(temp, PrivateFileMode); }
                    catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or PlatformNotSupportedException) { }
                }
                if (PublishKeyAtomically(temp, _keyFile)) return key;
                // Another process published first; discard ours and use the installed key.
                CryptographicOperations.ZeroMemory(key);
                return TryReadKey() ?? throw new CryptographicException("The identity key disappeared while it was being created.");
            }
            finally
            {
                try { File.Delete(temp); } catch { }
            }
        }
    }

    /// <summary>
    /// Makes <paramref name="temp"/> the key file unless one exists already; true when this call published it.
    /// On Linux: link(2) fails with EEXIST instead of replacing, so of several processes exactly one wins (rename
    /// and File.Move can't promise that). The caller removes its own temporary name afterwards.
    /// </summary>
    static bool PublishKeyAtomically(string temp, string keyFile)
    {
        if (OperatingSystem.IsLinux())
        {
            try
            {
                if (Link(temp, keyFile) == 0)
                {
                    Unlink(temp); // best effort; the caller's finally removes it too
                    return true;
                }
                int error = Marshal.GetLastPInvokeError();
                if (error != EPERM && error != EXDEV && error != EMLINK && error != EOPNOTSUPP && error != ENOSYS)
                {
                    if (File.Exists(keyFile) || LinkExists(keyFile)) return false; // published (or planted) by someone else: ReadKey judges it
                    throw new IOException("Couldn't publish Holm's identity key.", error);
                }
                // This file system has no hard links (FAT, some network shares): fall through to File.Move.
            }
            catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException) { }
        }
        try { File.Move(temp, keyFile, overwrite: false); return true; }
        catch (IOException) when (File.Exists(keyFile)) { return false; }
    }

    static bool LinkExists(string path)
    {
        try { return new FileInfo(path).LinkTarget != null; }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return false; }
    }

    /// <summary>The key, or null when there is no key file yet. A link, another owner, a wrong mode or length throws.</summary>
    byte[]? TryReadKey()
    {
        if (!OperatingSystem.IsLinux())
        {
            var info = new FileInfo(_keyFile);
            if (!info.Exists && info.LinkTarget == null) return null;
            if (IsLink(info)) throw new CryptographicException("Key file must not be a symlink.");
            if (!OperatingSystem.IsWindows() && (File.GetUnixFileMode(_keyFile) & GroupOrOtherBits) != 0)
                throw new CryptographicException("Key file permissions are too broad.");
            byte[] bytes = File.ReadAllBytes(_keyFile);
            if (bytes.Length != 32) throw new CryptographicException("Key file is invalid.");
            return bytes;
        }

        int fd = Open(_keyFile, OpenReadOnly | OpenNoFollow | OpenNonBlock | OpenCloseExec, 0);
        if (fd < 0)
        {
            int error = Marshal.GetLastPInvokeError();
            if (error == ENOENT) return null;
            if (error == ELOOP) throw new CryptographicException("Key file must not be a symlink.");
            throw new IOException("Couldn't open Holm's identity key.", error);
        }
        using var handle = new SafeFileHandle(new IntPtr(fd), ownsHandle: true);
        bool verified = VerifyHandle(handle, directory: false);
        using var stream = new FileStream(handle, FileAccess.Read, bufferSize: 1, isAsync: false);
        if (!verified && !stream.CanSeek) throw new CryptographicException("Key file is not a regular file.");
        if (stream.Length != 32) throw new CryptographicException("Key file is invalid.");
        byte[] key = new byte[32];
        stream.ReadExactly(key);
        return key;
    }

    /// <summary>The private folder: not a link, ours, and mode 0700 (set through the open handle when it was wider).</summary>
    static void EnsurePrivateFolder(string dir)
    {
        if (OperatingSystem.IsWindows())
        {
            Directory.CreateDirectory(dir);
            return;
        }
        var info = new DirectoryInfo(dir);
        if (info.Exists && IsLink(info)) throw new CryptographicException("Key directory must not be a symlink.");
        Directory.CreateDirectory(dir, PrivateDirMode);
        if (!OperatingSystem.IsLinux())
        {
            try { File.SetUnixFileMode(dir, PrivateDirMode); }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or PlatformNotSupportedException) { }
            return;
        }
        int fd = Open(dir, OpenReadOnly | OpenDirectory | OpenNoFollow | OpenNonBlock | OpenCloseExec, 0);
        if (fd < 0)
        {
            int error = Marshal.GetLastPInvokeError();
            if (error == ELOOP) throw new CryptographicException("Key directory must not be a symlink.");
            throw new IOException("Couldn't open Holm's private identity folder.", error);
        }
        using var handle = new SafeFileHandle(new IntPtr(fd), ownsHandle: true);
        VerifyHandle(handle, directory: true);
        try { File.SetUnixFileMode(handle, PrivateDirMode); } // fchmod: on the folder we checked, not on a path
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or PlatformNotSupportedException) { }
    }

    /// <summary>
    /// Checks the open handle: right type, ours, and (for the key file) no group or other bits. Returns false when the
    /// kernel has no statx (type and owner can't be read then; the mode still is checked).
    /// </summary>
    [System.Runtime.Versioning.UnsupportedOSPlatform("windows")]
    static bool VerifyHandle(SafeFileHandle handle, bool directory)
    {
        bool known = TryStat(handle, out var stat);
        if (known)
        {
            if (directory ? !stat.IsDirectory : !stat.IsRegularFile)
                throw new CryptographicException("Holm's identity key is not a regular private file.");
            if (stat.UserId != GetEffectiveUserId())
                throw new CryptographicException("Holm's identity key belongs to another user.");
        }
        if (!directory && (File.GetUnixFileMode(handle) & GroupOrOtherBits) != 0)
            throw new CryptographicException("Key file permissions are too broad.");
        return known;
    }

    readonly record struct StatInfo(uint Mode, uint UserId)
    {
        public bool IsRegularFile => (Mode & FileTypeMask) == RegularFile;
        public bool IsDirectory => (Mode & FileTypeMask) == DirectoryType;
    }

    static bool TryStat(SafeFileHandle handle, out StatInfo stat)
    {
        stat = default;
        try
        {
            var buffer = new byte[256];
            int fd = checked((int)handle.DangerousGetHandle());
            if (Statx(fd, "", AtEmptyPath, StatxBasicStats, buffer) != 0)
            {
                int error = Marshal.GetLastPInvokeError();
                if (error == ENOSYS) return false;
                throw new IOException("Couldn't inspect Holm's identity key.", error);
            }
            uint mask = BitConverter.ToUInt32(buffer, 0);
            const uint TypeAndMode = 0x1 | 0x2, Uid = 0x8;
            if ((mask & TypeAndMode) != TypeAndMode || (mask & Uid) == 0) return false;
            stat = new StatInfo(BitConverter.ToUInt16(buffer, 28), BitConverter.ToUInt32(buffer, 20));
            return true;
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException)
        {
            return false;
        }
    }

    static bool IsLink(FileSystemInfo info)
    {
        try { return info.LinkTarget != null || (info.Attributes & FileAttributes.ReparsePoint) != 0; }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return true; }
    }

    public virtual string AccountName()
    {
        try
        {
            // The full name from the account's entry (GECOS: "Lena Hoffmann,,,").
            foreach (string line in File.ReadLines("/etc/passwd"))
            {
                var fields = line.Split(':');
                if (fields.Length > 4 && fields[0] == Environment.UserName)
                {
                    string full = fields[4].Split(',')[0].Trim();
                    if (full.Length > 0) return full;
                }
            }
        }
        catch (IOException) { }
        catch (UnauthorizedAccessException) { }
        return Environment.UserName;
    }
}
