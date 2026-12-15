using System;
using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;

namespace WinNotch;

/// <summary>
/// Opens a secret an Electron app (Cursor) sealed with its safeStorage for this same user, so Holm can read the
/// app's own sign-in. Only what this user's account can already open is opened, and nothing is written.
/// <list type="bullet">
/// <item>Windows, <c>v10</c>: AES-256-GCM (12-byte nonce, 16-byte tag) under the key in the app's <c>Local State</c>
/// (<c>os_crypt.encrypted_key</c>, "DPAPI" + a blob only this Windows user can unprotect).</item>
/// <item>Linux, <c>v10</c> (no keyring): AES-128-CBC under Chromium's fixed fallback key (PBKDF2-SHA1 of "peanuts",
/// salt "saltysalt", one round), IV of 16 spaces. <c>v11</c> keeps its key in the keyring: not read.</item>
/// </list>
/// </summary>
internal static class ElectronSafeStorage
{
    const int MaxLocalState = 1024 * 1024, MaxSealed = 16 * 1024;

    public enum Result { Opened, NotSealed, KeyringUnsupported, Failed }

    /// <summary>Unwraps the "cursor-safe-storage:v1:&lt;base64&gt;" form Cursor stores; other values come back as they are.</summary>
    /// <param name="userData">The app's folder holding <c>Local State</c> (…/Cursor).</param>
    /// <param name="dpapiUnprotect">Windows' DPAPI for the current user; null elsewhere.</param>
    public static (Result Result, string? Value) Open(string stored, string userData, Func<byte[], byte[]>? dpapiUnprotect)
    {
        var parts = stored.Trim().Split(':');
        if (parts.Length != 3 || !parts[0].EndsWith("-safe-storage", StringComparison.Ordinal)) return (Result.NotSealed, stored);
        byte[] sealedBytes;
        try { sealedBytes = Convert.FromBase64String(parts[2]); }
        catch (FormatException) { return (Result.Failed, null); }
        if (sealedBytes.Length is < 3 + 16 or > MaxSealed) return (Result.Failed, null);

        string version = Encoding.ASCII.GetString(sealedBytes, 0, 3);
        try
        {
            byte[]? plain = version switch
            {
                "v10" when OperatingSystem.IsWindows() => dpapiUnprotect is null || WindowsKey(userData, dpapiUnprotect) is not { } key ? null : OpenGcm(sealedBytes, key),
                "v10" => OpenCbc(sealedBytes, LinuxFallbackKey()),
                "v11" => null,
                _ => null,
            };
            if (version == "v11" && !OperatingSystem.IsWindows()) return (Result.KeyringUnsupported, null);
            return plain is null ? (Result.Failed, null) : (Result.Opened, Encoding.UTF8.GetString(plain));
        }
        catch (Exception ex) when (ex is CryptographicException or IOException or UnauthorizedAccessException or JsonException or FormatException or ArgumentException)
        {
            return (Result.Failed, null);
        }
    }

    /// <summary>"v10" | nonce (12) | ciphertext | tag (16).</summary>
    internal static byte[] OpenGcm(byte[] sealedBytes, byte[] key)
    {
        if (sealedBytes.Length < 3 + 12 + 16) throw new CryptographicException("Too short.");
        var nonce = sealedBytes.AsSpan(3, 12);
        var tag = sealedBytes.AsSpan(sealedBytes.Length - 16);
        var cipher = sealedBytes.AsSpan(15, sealedBytes.Length - 15 - 16);
        var plain = new byte[cipher.Length];
        try
        {
            using var aes = new AesGcm(key, 16);
            aes.Decrypt(nonce, cipher, tag, plain);
            return plain;
        }
        finally { CryptographicOperations.ZeroMemory(key); }
    }

    /// <summary>"v10" | AES-128-CBC ciphertext with PKCS#7 padding, IV of 16 spaces.</summary>
    internal static byte[] OpenCbc(byte[] sealedBytes, byte[] key)
    {
        try
        {
            using var aes = Aes.Create();
            aes.Key = key;
            Span<byte> iv = stackalloc byte[16];
            iv.Fill((byte)' ');
            return aes.DecryptCbc(sealedBytes.AsSpan(3), iv, PaddingMode.PKCS7);
        }
        finally { CryptographicOperations.ZeroMemory(key); }
    }

    internal static byte[] LinuxFallbackKey()
        => Rfc2898DeriveBytes.Pbkdf2("peanuts"u8, "saltysalt"u8, 1, HashAlgorithmName.SHA1, 16);

    static byte[]? WindowsKey(string userData, Func<byte[], byte[]> dpapiUnprotect)
    {
        string path = Path.Combine(userData, "Local State");
        if (!File.Exists(path) || SecurityGuards.IsLink(path) || new FileInfo(path).Length > MaxLocalState) return null;
        using var json = JsonDocument.Parse(File.ReadAllBytes(path));
        if (AiUsageReader.Property(AiUsageReader.Property(json.RootElement, "os_crypt"), "encrypted_key") is not { ValueKind: JsonValueKind.String } encoded) return null;
        byte[] wrapped = Convert.FromBase64String(encoded.GetString() ?? "");
        if (wrapped.Length <= 5 || !wrapped.AsSpan(0, 5).SequenceEqual("DPAPI"u8)) return null;
        byte[] key = dpapiUnprotect(wrapped[5..]);
        if (key.Length == 32) return key;
        CryptographicOperations.ZeroMemory(key);
        return null;
    }
}
