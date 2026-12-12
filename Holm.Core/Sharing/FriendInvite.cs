using System;
using System.Collections.Concurrent;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace WinNotch.Sharing;

// Adding a friend with an invite code. Instead of a long friend code to copy, you get an invite code like
// HOLM-7KQ2-X9XF-4M8P-2RTV (16 Crockford Base32 chars = 80 bits of entropy, stretched with PBKDF2-HMAC-SHA256)
// to tell a friend, type into a chat or read out. Everything comes from the code: the inbox on the
// server where your friend card waits (sealed with a key from the code, so only someone with the code can read it)
// and a proof your friend's request carries, so your notch knows they had your code.
// The card is kept by the server for 12 hours.

/// <summary>Short invite codes: their format, what they lead to, and the sealed card behind them.</summary>
public static class FriendInvite
{
    /// <summary>Crockford's base32: no I, L, O or U, so a code read out or typed by hand is hard to get wrong.</summary>
    const string Alphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    /// <summary>Sixteen characters: 80 random bits.</summary>
    public const int Length = 16;
    /// <summary>PBKDF2-HMAC-SHA256 work factor for invite code key/topic/proof derivation (HOLM-SEC-028).</summary>
    public const int KdfIterations = 600_000;
    /// <summary>How long a code works: as long as the server keeps the card.</summary>
    public static readonly TimeSpan Lifetime = TimeSpan.FromHours(12);
    public const string Prefix = "hinv1 ";

    static readonly Regex InText = new(@"(?<![A-Za-z0-9])HOLM[-\s]?([0-9A-Za-z]{4})[-\s]?([0-9A-Za-z]{4})[-\s]?([0-9A-Za-z]{4})[-\s]?([0-9A-Za-z]{4})(?![A-Za-z0-9])",
                                       RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
    static readonly byte[] Salt = Encoding.ASCII.GetBytes("Holm friend invite v2");
    static readonly ConcurrentDictionary<string, byte[]> StretchedCache = new(StringComparer.Ordinal);

    /// <summary>A new code: sixteen random characters (80 bits of entropy).</summary>
    public static string New()
    {
        var chars = new char[Length];
        byte[] random = RandomNumberGenerator.GetBytes(Length);
        for (int i = 0; i < Length; i++) chars[i] = Alphabet[random[i] & 31];
        return Format(new string(chars));
    }

    /// <summary>"HOLM-" and the sixteen characters in four groups of four.</summary>
    public static string Format(string chars) => $"HOLM-{chars[..4]}-{chars[4..8]}-{chars[8..12]}-{chars[12..]}";

    /// <summary>
    /// The code in what someone typed or pasted: "HOLM-7KQ2-X9XF-4M8P-2RTV" anywhere in a message, or just the
    /// sixteen characters with or without dashes, in any case. Letters people mix up are read as what they look like
    /// (O as 0, I and L as 1). Null if there's no valid code.
    /// </summary>
    public static string? Find(string? text)
    {
        if (string.IsNullOrWhiteSpace(text) || text.Length > 10_000) return null;
        var match = InText.Match(text);
        string raw;
        if (match.Success) raw = match.Groups[1].Value + match.Groups[2].Value + match.Groups[3].Value + match.Groups[4].Value;
        else
        {
            // Typed into the Add friend box: just the characters.
            raw = text.Trim().Replace("-", "").Replace(" ", "");
            if (raw.StartsWith("HOLM", StringComparison.OrdinalIgnoreCase)) raw = raw[4..];
            if (raw.Length != Length) return null;
        }
        var chars = new char[Length];
        for (int i = 0; i < Length; i++)
        {
            char c = char.ToUpperInvariant(raw[i]) switch { 'O' => '0', 'I' or 'L' => '1', var x => x };
            if (Alphabet.IndexOf(c) < 0) return null;
            chars[i] = c;
        }
        return Format(new string(chars));
    }

    /// <summary>A code with its "HOLM-" prefix in copied text, as from a chat; plain words never count.</summary>
    public static string? FindInMessage(string? text)
        => text != null && text.Length <= 10_000 && InText.IsMatch(text) ? Find(text) : null;

    static byte[] Stretch(string code)
    {
        if (StretchedCache.TryGetValue(code, out var cached)) return cached;
        byte[] stretched = Rfc2898DeriveBytes.Pbkdf2(Encoding.ASCII.GetBytes(code), Salt, KdfIterations, HashAlgorithmName.SHA256, 32);
        if (StretchedCache.Count >= 32) ClearCache();
        StretchedCache[code] = stretched;
        return stretched;
    }

    /// <summary>Zeroes and removes cached stretched invite keys from memory.</summary>
    public static void ClearCache()
    {
        foreach (var entry in StretchedCache.ToArray())
        {
            if (StretchedCache.TryRemove(entry.Key, out var bytes))
                CryptographicOperations.ZeroMemory(bytes);
        }
    }

    static byte[] Derive(string code, string purpose, int length)
        => HKDF.Expand(HashAlgorithmName.SHA256, Stretch(code), length, Encoding.ASCII.GetBytes(purpose));

    /// <summary>The server inbox where the card waits: unguessable without the code.</summary>
    public static string Topic(string code)
    {
        const string lower = "abcdefghijklmnopqrstuvwxyz234567";
        var topic = new StringBuilder("holm-inv-");
        foreach (byte b in Derive(code, "topic", 20)) topic.Append(lower[b & 31]);
        return topic.ToString();
    }

    /// <summary>What a request made with this code carries, so the inviter knows it came from someone with the code.</summary>
    public static string Proof(string code) => Convert.ToHexString(Derive(code, "proof", 16)).ToLowerInvariant();

    public static bool IsProof(string? text)
    {
        if (text is not { Length: 32 }) return false;
        foreach (char c in text)
            if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return false;
        return true;
    }

    /// <summary>The inviter's friend code, sealed with the invite code's key and good until <paramref name="expires"/> (Unix time).</summary>
    public static string Seal(string code, string friendCode, long expires)
    {
        byte[] plain = JsonSerializer.SerializeToUtf8Bytes(new Card { C = friendCode, E = expires });
        var sealedCard = new byte[12 + 16 + plain.Length];
        RandomNumberGenerator.Fill(sealedCard.AsSpan(0, 12));
        byte[] key = Derive(code, "key", 32);
        try
        {
            using var aes = new AesGcm(key, 16);
            aes.Encrypt(sealedCard.AsSpan(0, 12), plain, sealedCard.AsSpan(28), sealedCard.AsSpan(12, 16), Encoding.ASCII.GetBytes(Topic(code)));
        }
        finally
        {
            CryptographicOperations.ZeroMemory(key);
            CryptographicOperations.ZeroMemory(plain);
        }
        return Prefix + FriendIdentity.Base64Url(sealedCard);
    }

    /// <summary>The friend behind an invite, if <paramref name="text"/> is a card sealed for this code that hasn't expired.</summary>
    public static Friend? Open(string code, string? text, long now)
    {
        if (text == null || !text.StartsWith(Prefix, StringComparison.Ordinal) || text.Length > 4096) return null;
        byte[]? key = null;
        byte[]? plain = null;
        try
        {
            byte[] sealedCard = FriendIdentity.FromBase64Url(text[Prefix.Length..]);
            if (sealedCard.Length < 12 + 16 + 2) return null;
            plain = new byte[sealedCard.Length - 28];
            key = Derive(code, "key", 32);
            using (var aes = new AesGcm(key, 16))
                aes.Decrypt(sealedCard.AsSpan(0, 12), sealedCard.AsSpan(28), sealedCard.AsSpan(12, 16), plain, Encoding.ASCII.GetBytes(Topic(code)));
            var card = JsonSerializer.Deserialize<Card>(plain);
            long maxExpires = now + (long)Lifetime.TotalSeconds + 300;
            if (card == null || card.E < now || card.E > maxExpires) return null;
            return FriendIdentity.ParseFriendCode(card.C);
        }
        catch (Exception ex) when (ex is CryptographicException or FormatException or JsonException or ArgumentException) { return null; }
        finally
        {
            if (key != null) CryptographicOperations.ZeroMemory(key);
            if (plain != null) CryptographicOperations.ZeroMemory(plain);
        }
    }

    sealed class Card
    {
        public string? C { get; set; }
        public long E { get; set; }
    }
}

/// <summary>An invite code of ours that still works; requests that carry its proof are accepted without asking.</summary>
public sealed class OwnInvite
{
    public string Code { get; set; } = "";
    public string Proof { get; set; } = "";
    /// <summary>Unix time.</summary>
    public long Expires { get; set; }
}

/// <summary>A friend request we sent that hasn't been answered yet. Kept, so a late yes still makes you friends.</summary>
public sealed class PendingFriendRequest
{
    public string RequestId { get; set; } = "";
    public Friend Card { get; set; } = new();
    /// <summary>Unix time.</summary>
    public long Sent { get; set; }
    /// <summary>Made with their invite code: they'll accept without being asked.</summary>
    public bool ByInvite { get; set; }
}
