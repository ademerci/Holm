using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Security.Cryptography;
using System.Text;

namespace WinNotch.Sharing;

/// <summary>
/// The chat's own cryptography: safety numbers friends compare to be sure no one sits between them, and the
/// encryption of the chat history on this PC (chats.json), under a key that comes from our friend identity.
/// </summary>
public static class ChatCrypto
{
    const int NonceSize = 12, TagSize = 16, KeySize = 32;

    /// <summary>How an encrypted chats.json starts; a file without it is the plain JSON of older Holm versions.</summary>
    public const string StorageHeader = "HMC1\n";

    static readonly byte[] StorageLabel = "Holm-ChatStore-v1"u8.ToArray();

    /// <summary>
    /// A 60-digit safety number for the conversation of two public keys (12 groups of 5 digits, in two lines). Both
    /// sides get the same number whatever the order; if theirs differs from ours, the keys aren't the ones we think.
    /// </summary>
    public static string SafetyNumber(string keyA, string keyB)
    {
        if (SharingGuards.TryCanonicalizeP256Key(keyA, out string canonA)) keyA = canonA;
        if (SharingGuards.TryCanonicalizeP256Key(keyB, out string canonB)) keyB = canonB;
        bool aFirst = string.CompareOrdinal(keyA, keyB) <= 0;
        string first = aFirst ? keyA : keyB, second = aFirst ? keyB : keyA;
        byte[] hash1 = SHA256.HashData(Encoding.UTF8.GetBytes($"Holm-E2E-v1|{first}|{second}"));
        byte[] hash2 = SHA256.HashData(hash1);
        return FormatSafetyNumber(hash1, hash2);
    }

    /// <summary>
    /// A 60-digit safety number for a group chat (12 groups of 5 digits, in two lines), made from its id and the
    /// sorted public keys of its members. Every member with the same member list gets the same number.
    /// </summary>
    public static string GroupSafetyNumber(string groupId, IEnumerable<string> memberKeys)
    {
        var sorted = memberKeys
            .Select(k => SharingGuards.TryCanonicalizeP256Key(k, out string canon) ? canon : k)
            .Distinct(StringComparer.Ordinal)
            .OrderBy(k => k, StringComparer.Ordinal);
        byte[] hash1 = SHA256.HashData(Encoding.UTF8.GetBytes($"Holm-GroupE2E-v1|{groupId}|{string.Join("|", sorted)}"));
        byte[] hash2 = SHA256.HashData(hash1);
        return FormatSafetyNumber(hash1, hash2);
    }

    static string FormatSafetyNumber(byte[] hash1, byte[] hash2)
    {
        var groups = new string[12];
        for (int i = 0; i < 6; i++) groups[i] = FiveDigits(hash1, i * 4);
        for (int i = 0; i < 6; i++) groups[6 + i] = FiveDigits(hash2, i * 4);
        return string.Join(" ", groups, 0, 6) + "\n" + string.Join(" ", groups, 6, 6);
    }

    static string FiveDigits(byte[] hash, int offset)
    {
        uint value = (uint)(hash[offset] << 24 | hash[offset + 1] << 16 | hash[offset + 2] << 8 | hash[offset + 3]);
        return (value % 100_000).ToString("D5", CultureInfo.InvariantCulture);
    }

    /// <summary>
    /// The 32-byte key chats.json is encrypted with: HKDF-SHA256 over our identity's private scalar (kept for this
    /// user only by DPAPI on Windows, a 0600 file on Linux). The same identity gives the same key on every start.
    /// </summary>
    public static byte[] DeriveStorageKey(FriendIdentity identity)
    {
        var p = identity.Key.ExportParameters(includePrivateParameters: true);
        try { return HKDF.DeriveKey(HashAlgorithmName.SHA256, p.D!, KeySize, salt: StorageLabel, info: Encoding.UTF8.GetBytes(identity.PublicKey)); }
        finally { if (p.D != null) CryptographicOperations.ZeroMemory(p.D); }
    }

    /// <summary>The chat history as it goes on disk: the header and base64 of nonce, tag and AES-256-GCM ciphertext.</summary>
    public static string EncryptStorage(byte[] storageKey, string json)
    {
        if (storageKey.Length != KeySize) throw new ArgumentException("The storage key must be 32 bytes.", nameof(storageKey));
        byte[] plain = Encoding.UTF8.GetBytes(json);
        var box = new byte[NonceSize + TagSize + plain.Length];
        RandomNumberGenerator.Fill(box.AsSpan(0, NonceSize));
        try
        {
            using var aes = new AesGcm(storageKey, TagSize);
            aes.Encrypt(box.AsSpan(0, NonceSize), plain, box.AsSpan(NonceSize + TagSize), box.AsSpan(NonceSize, TagSize), StorageLabel);
            return StorageHeader + Convert.ToBase64String(box);
        }
        finally { CryptographicOperations.ZeroMemory(plain); }
    }

    /// <summary>The JSON <see cref="EncryptStorage"/> made; null for another key, a damaged file or one that isn't encrypted.</summary>
    public static string? DecryptStorage(byte[] storageKey, string content)
    {
        if (storageKey.Length != KeySize || !content.StartsWith(StorageHeader, StringComparison.Ordinal)) return null;
        byte[]? plain = null;
        try
        {
            byte[] box = Convert.FromBase64String(content[StorageHeader.Length..].Trim());
            if (box.Length < NonceSize + TagSize) return null;
            plain = new byte[box.Length - NonceSize - TagSize];
            using var aes = new AesGcm(storageKey, TagSize);
            aes.Decrypt(box.AsSpan(0, NonceSize), box.AsSpan(NonceSize + TagSize), box.AsSpan(NonceSize, TagSize), plain, StorageLabel);
            return Encoding.UTF8.GetString(plain);
        }
        catch (Exception ex) when (ex is CryptographicException or FormatException or ArgumentException) { return null; }
        finally { if (plain != null) CryptographicOperations.ZeroMemory(plain); }
    }
}
