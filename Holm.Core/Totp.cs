using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace WinNotch;

/// <summary>One authenticator entry (TOTP, RFC 6238): a service, its secret and how its codes are made.</summary>
public sealed class TotpEntry
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
    public string Title { get; set; } = "";
    public string? Account { get; set; }
    /// <summary>Base32-encoded secret (uppercase, no spaces or padding).</summary>
    public string Secret { get; set; } = "";
    public int Digits { get; set; } = 6;
    public int Period { get; set; } = 30;
    public string Algorithm { get; set; } = "SHA1";

    [JsonIgnore]
    public string DisplayTitle => !string.IsNullOrWhiteSpace(Title) ? Title.Trim()
        : !string.IsNullOrWhiteSpace(Account) ? Account.Trim() : "Authenticator";

    public TotpEntry Clone() => new()
    {
        Id = Id, Title = Title, Account = Account, Secret = Secret,
        Digits = Digits, Period = Period, Algorithm = Algorithm,
    };

    /// <summary>True for the digit counts, periods and hashes <see cref="TotpCode"/> can make codes with.</summary>
    internal static bool ValidParameters(int digits, int period, string algorithm)
        => digits is 6 or 7 or 8 && period is >= 5 and <= 300 && algorithm is "SHA1" or "SHA256" or "SHA512";
}

/// <summary>RFC 6238 / RFC 4226 TOTP generator and Base32 codec.</summary>
public static class TotpCode
{
    const string Base32Alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

    /// <summary>The secret in capitals without spaces, hyphens or padding, or "" when it holds anything but Base32.</summary>
    public static string NormalizeSecret(string? secret)
    {
        if (string.IsNullOrWhiteSpace(secret)) return "";
        var sb = new StringBuilder(secret.Length);
        foreach (char c in secret)
        {
            if (char.IsWhiteSpace(c) || c == '-' || c == '=') continue;
            char u = char.ToUpperInvariant(c);
            if (Base32Alphabet.IndexOf(u) < 0) return "";
            sb.Append(u);
        }
        return sb.ToString();
    }

    public static byte[]? DecodeBase32(string? secret)
    {
        string clean = NormalizeSecret(secret);
        if (clean.Length < 8) return null;
        int outLen = clean.Length * 5 / 8;
        if (outLen <= 0) return null;
        var output = new byte[outLen];
        int buffer = 0, bits = 0, idx = 0;
        foreach (char c in clean)
        {
            int val = Base32Alphabet.IndexOf(c);
            if (val < 0) return null;
            buffer = (buffer << 5) | val;
            bits += 5;
            if (bits >= 8)
            {
                bits -= 8;
                if (idx < output.Length) output[idx++] = (byte)((buffer >> bits) & 0xFF);
                buffer &= (1 << bits) - 1;
            }
        }
        return output;
    }

    public static string EncodeBase32(ReadOnlySpan<byte> data)
    {
        if (data.Length == 0) return "";
        var sb = new StringBuilder((data.Length * 8 + 4) / 5);
        int buffer = 0, bits = 0;
        foreach (byte b in data)
        {
            buffer = (buffer << 8) | b;
            bits += 8;
            while (bits >= 5)
            {
                bits -= 5;
                sb.Append(Base32Alphabet[(buffer >> bits) & 31]);
            }
            buffer &= (1 << bits) - 1;
        }
        if (bits > 0) sb.Append(Base32Alphabet[(buffer << (5 - bits)) & 31]);
        return sb.ToString();
    }

    /// <summary>The code now, the one after it, the seconds left for this one and the period.</summary>
    public static (string Code, string NextCode, int Remaining, int Period) Generate(TotpEntry entry, long? unixSeconds = null)
    {
        int period = entry.Period is >= 5 and <= 300 ? entry.Period : 30;
        int digits = entry.Digits is 6 or 7 or 8 ? entry.Digits : 6;
        long now = unixSeconds ?? DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        long counter = now / period;
        int remaining = period - (int)(now % period);

        byte[]? key = DecodeBase32(entry.Secret);
        if (key == null || key.Length == 0)
        {
            string dash = new string('-', digits);
            return (dash, dash, remaining, period);
        }

        try
        {
            string algo = (entry.Algorithm ?? "SHA1").ToUpperInvariant();
            string code = ComputeAt(key, counter, digits, algo);
            string next = ComputeAt(key, counter + 1, digits, algo);
            return (code, next, remaining, period);
        }
        finally
        {
            CryptographicOperations.ZeroMemory(key);
        }
    }

    static string ComputeAt(byte[] key, long counter, int digits, string algo)
    {
        Span<byte> msg = stackalloc byte[8];
        for (int i = 7; i >= 0; i--)
        {
            msg[i] = (byte)(counter & 0xFF);
            counter >>= 8;
        }

        byte[] hash = algo switch
        {
            "SHA256" => HMACSHA256.HashData(key, msg),
            "SHA512" => HMACSHA512.HashData(key, msg),
            _ => HMACSHA1.HashData(key, msg),
        };

        int offset = hash[^1] & 0x0F;
        int binary = ((hash[offset] & 0x7F) << 24)
                   | ((hash[offset + 1] & 0xFF) << 16)
                   | ((hash[offset + 2] & 0xFF) << 8)
                   | (hash[offset + 3] & 0xFF);

        int mod = digits switch { 7 => 10_000_000, 8 => 100_000_000, _ => 1_000_000 };
        return (binary % mod).ToString().PadLeft(digits, '0');
    }

    /// <summary>"123 456" for six digits, "1234 5678" for eight.</summary>
    public static string Format(string code)
    {
        if (code.Length == 6) return code[..3] + " " + code[3..];
        if (code.Length == 8) return code[..4] + " " + code[4..];
        return code;
    }
}

/// <summary>
/// Reads authenticator entries from otpauth:// links, Google Authenticator's otpauth-migration:// export, Aegis and
/// 2FAS JSON backups, lists of links one per line, and raw Base32 setup keys.
/// </summary>
public static class TotpParser
{
    /// <summary>Longest text taken for an import: a backup of hundreds of services is far smaller.</summary>
    const int MaxInput = 4_000_000;

    public static List<TotpEntry> ParseAny(string? input, string? fallbackTitle = null)
    {
        var results = new List<TotpEntry>();
        if (string.IsNullOrWhiteSpace(input) || input.Length > MaxInput) return results;
        string trimmed = input.Trim();

        if (trimmed.StartsWith("{", StringComparison.Ordinal) || trimmed.StartsWith("[", StringComparison.Ordinal))
        {
            results.AddRange(ParseJsonExport(trimmed));
            if (results.Count > 0) return results;
        }

        // Line by line: otpauth:// and otpauth-migration:// links.
        var lines = trimmed.Split(new[] { '\r', '\n' }, StringSplitOptions.RemoveEmptyEntries);
        foreach (string rawLine in lines)
        {
            string line = rawLine.Trim();
            if (line.StartsWith("otpauth-migration://", StringComparison.OrdinalIgnoreCase))
                results.AddRange(ParseGoogleMigration(line));
            else if (line.StartsWith("otpauth://", StringComparison.OrdinalIgnoreCase))
            {
                if (ParseOtpAuthUri(line) is { } entry) results.Add(entry);
            }
        }
        if (results.Count > 0) return results;

        // A raw Base32 setup key.
        string clean = TotpCode.NormalizeSecret(trimmed);
        if (clean.Length is >= 16 and <= 128 && TotpCode.DecodeBase32(clean) != null)
        {
            results.Add(new TotpEntry
            {
                Title = string.IsNullOrWhiteSpace(fallbackTitle) ? "Authenticator" : fallbackTitle.Trim(),
                Secret = clean,
            });
        }
        return results;
    }

    /// <summary>
    /// Finds a TOTP link or setup key in copied text without taking normal words, hashes or UUIDs for one. A bare
    /// key must look like what an app shows: at least 16 Base32 characters of both letters and digits, in capitals
    /// or in groups of four.
    /// </summary>
    public static List<TotpEntry>? DetectInClipboard(string? text)
    {
        if (string.IsNullOrWhiteSpace(text)) return null;
        string trimmed = text.Trim();
        if (trimmed.Length > 8192) return null;

        if (trimmed.StartsWith("otpauth-migration://", StringComparison.OrdinalIgnoreCase))
        {
            var list = ParseGoogleMigration(trimmed);
            return list.Count > 0 ? list : null;
        }
        if (trimmed.StartsWith("otpauth://totp/", StringComparison.OrdinalIgnoreCase))
        {
            var entry = ParseOtpAuthUri(trimmed);
            return entry != null ? new List<TotpEntry> { entry } : null;
        }
        return LooksLikeSetupKey(trimmed) is { } key ? new List<TotpEntry> { new() { Title = "New 2FA Code", Secret = key } } : null;
    }

    /// <summary>The key in capitals when the text looks like a setup key an app shows, otherwise null.</summary>
    internal static string? LooksLikeSetupKey(string trimmed)
    {
        // One line, 16 to 64 Base32 characters once spaces, hyphens and = are taken out.
        if (trimmed.Contains('\n') || trimmed.Contains('\r') || trimmed.Length > 96) return null;
        string clean = TotpCode.NormalizeSecret(trimmed);
        if (clean.Length is < 16 or > 64) return null;
        if (!clean.Any(char.IsDigit) || !clean.Any(char.IsLetter)) return null;
        // Real keys are random: a handful of repeated characters is a word or a pattern.
        if (clean.Distinct().Count() < 8) return null;
        if (Guid.TryParse(trimmed, out _)) return null;

        bool grouped = trimmed.Contains(' ') && trimmed.Split(' ', StringSplitOptions.RemoveEmptyEntries).All(p => p.Length == 4);
        // Not in capitals: a sentence or a password. Apps show a key in capitals, or in lower case in groups of four.
        if (!grouped && trimmed.Any(char.IsLower)) return null;
        return clean;
    }

    public static TotpEntry? ParseOtpAuthUri(string uriText)
    {
        if (!Uri.TryCreate(uriText.Trim(), UriKind.Absolute, out var uri)) return null;
        if (!string.Equals(uri.Scheme, "otpauth", StringComparison.OrdinalIgnoreCase)) return null;
        if (!string.Equals(uri.Host, "totp", StringComparison.OrdinalIgnoreCase)) return null;

        var query = ParseQuery(uri.Query);
        if (!query.TryGetValue("secret", out string? rawSecret)) return null;
        string secret = TotpCode.NormalizeSecret(rawSecret);
        if (secret.Length < 8 || TotpCode.DecodeBase32(secret) == null) return null;

        string label = Uri.UnescapeDataString(uri.AbsolutePath.TrimStart('/'));
        string? issuer = query.TryGetValue("issuer", out string? iss) && !string.IsNullOrWhiteSpace(iss) ? iss.Trim() : null;
        string? account = null;
        int colon = label.IndexOf(':');
        if (colon >= 0)
        {
            if (string.IsNullOrWhiteSpace(issuer)) issuer = label[..colon].Trim();
            account = label[(colon + 1)..].Trim();
        }
        else if (!string.IsNullOrWhiteSpace(label))
        {
            if (string.IsNullOrWhiteSpace(issuer)) issuer = label.Trim();
            else account = label.Trim();
        }

        int digits = query.TryGetValue("digits", out string? d) && int.TryParse(d, out int dv) ? dv : 6;
        int period = query.TryGetValue("period", out string? p) && int.TryParse(p, out int pv) ? pv : 30;
        string algo = query.TryGetValue("algorithm", out string? a) ? a.ToUpperInvariant() : "SHA1";
        // A code we can't make as the service does would never match: better no entry than a wrong one.
        if (!TotpEntry.ValidParameters(digits, period, algo)) return null;

        return new TotpEntry
        {
            Title = !string.IsNullOrWhiteSpace(issuer) ? issuer : (!string.IsNullOrWhiteSpace(account) ? account : "Authenticator"),
            Account = string.IsNullOrWhiteSpace(account) || string.Equals(account, issuer, StringComparison.OrdinalIgnoreCase) ? null : account,
            Secret = secret,
            Digits = digits,
            Period = period,
            Algorithm = algo,
        };
    }

    /// <summary>Decodes Google Authenticator's otpauth-migration://offline?data=... protobuf payload.</summary>
    public static List<TotpEntry> ParseGoogleMigration(string uriText)
    {
        var results = new List<TotpEntry>();
        if (!Uri.TryCreate(uriText.Trim(), UriKind.Absolute, out var uri)) return results;
        var query = ParseQuery(uri.Query);
        if (!query.TryGetValue("data", out string? b64) || string.IsNullOrWhiteSpace(b64)) return results;

        byte[] bytes;
        try
        {
            string normalized = b64.Replace(' ', '+').Replace('-', '+').Replace('_', '/');
            int pad = normalized.Length % 4;
            if (pad > 0) normalized += new string('=', 4 - pad);
            bytes = Convert.FromBase64String(normalized);
        }
        catch (FormatException) { return results; }

        int pos = 0;
        while (pos < bytes.Length)
        {
            if (!ReadVarint(bytes, ref pos, out ulong tag)) break;
            int field = (int)(tag >> 3);
            int wire = (int)(tag & 7);
            if (field == 1 && wire == 2)
            {
                if (!ReadLengthDelimited(bytes, ref pos, out var paramBytes)) break;
                if (DecodeGoogleOtpParam(paramBytes) is { } entry) results.Add(entry);
            }
            else if (!SkipField(bytes, ref pos, wire)) break;
        }
        return results;
    }

    static TotpEntry? DecodeGoogleOtpParam(ReadOnlySpan<byte> buf)
    {
        byte[]? secretBytes = null;
        string? name = null, issuer = null;
        int algo = 1, digits = 1, type = 2; // defaults: SHA1, 6 digits, TOTP

        int pos = 0;
        while (pos < buf.Length)
        {
            if (!ReadVarint(buf, ref pos, out ulong tag)) break;
            int field = (int)(tag >> 3);
            int wire = (int)(tag & 7);
            switch (field)
            {
                case 1 when wire == 2:
                    if (!ReadLengthDelimited(buf, ref pos, out var s)) return null;
                    secretBytes = s.ToArray();
                    break;
                case 2 when wire == 2:
                    if (!ReadLengthDelimited(buf, ref pos, out var n)) return null;
                    name = Encoding.UTF8.GetString(n);
                    break;
                case 3 when wire == 2:
                    if (!ReadLengthDelimited(buf, ref pos, out var iss)) return null;
                    issuer = Encoding.UTF8.GetString(iss);
                    break;
                case 4 when wire == 0:
                    if (!ReadVarint(buf, ref pos, out ulong a)) return null;
                    algo = (int)a;
                    break;
                case 5 when wire == 0:
                    if (!ReadVarint(buf, ref pos, out ulong d)) return null;
                    digits = (int)d;
                    break;
                case 6 when wire == 0:
                    if (!ReadVarint(buf, ref pos, out ulong t)) return null;
                    type = (int)t;
                    break;
                default:
                    if (!SkipField(buf, ref pos, wire)) return null;
                    break;
            }
        }
        // Only TOTP (type 2, or 0 when unspecified), SHA1/SHA256/SHA512 (0..3) and 6 or 8 digits (0..2).
        if (type is not (0 or 2) || algo is not (0 or 1 or 2 or 3) || digits is not (0 or 1 or 2)
            || secretBytes == null || secretBytes.Length == 0)
            return null;
        string secret = TotpCode.EncodeBase32(secretBytes);
        if (secret.Length < 8) return null;

        string? title = !string.IsNullOrWhiteSpace(issuer) ? issuer.Trim() : null;
        string? account = !string.IsNullOrWhiteSpace(name) ? name.Trim() : null;
        if (account != null && account.Contains(':'))
        {
            int c = account.IndexOf(':');
            if (title == null) title = account[..c].Trim();
            account = account[(c + 1)..].Trim();
        }
        return new TotpEntry
        {
            Title = !string.IsNullOrWhiteSpace(title) ? title : (!string.IsNullOrWhiteSpace(account) ? account : "Authenticator"),
            Account = string.Equals(account, title, StringComparison.OrdinalIgnoreCase) ? null : account,
            Secret = secret,
            Digits = digits == 2 ? 8 : 6,
            Period = 30,
            Algorithm = algo switch { 2 => "SHA256", 3 => "SHA512", _ => "SHA1" },
        };
    }

    static List<TotpEntry> ParseJsonExport(string json)
    {
        var results = new List<TotpEntry>();
        try
        {
            using var doc = JsonDocument.Parse(json);
            var root = doc.RootElement;

            // Aegis JSON export: { "db": { "entries": [ { "type": "totp", "name": "...", "issuer": "...", "info": { "secret": "...", "algo": "SHA1", "digits": 6, "period": 30 } } ] } }
            // (An encrypted export has "db" as a string and gives nothing here.)
            if (root.ValueKind == JsonValueKind.Object && root.TryGetProperty("db", out var db) && db.ValueKind == JsonValueKind.Object
                && db.TryGetProperty("entries", out var entries) && entries.ValueKind == JsonValueKind.Array)
            {
                foreach (var e in entries.EnumerateArray())
                {
                    if (e.ValueKind != JsonValueKind.Object) continue;
                    if (Str(e, "type")?.Equals("totp", StringComparison.OrdinalIgnoreCase) == false) continue;
                    if (!e.TryGetProperty("info", out var info) || info.ValueKind != JsonValueKind.Object) continue;
                    string secret = TotpCode.NormalizeSecret(Str(info, "secret"));
                    if (secret.Length < 8) continue;
                    string? iss = Str(e, "issuer"), name = Str(e, "name");
                    int digits = Int(info, "digits", 6), period = Int(info, "period", 30);
                    string algo = Algo(Str(info, "algo"));
                    if (!TotpEntry.ValidParameters(digits, period, algo)) continue;
                    results.Add(new TotpEntry
                    {
                        Title = !string.IsNullOrWhiteSpace(iss) ? iss.Trim() : (!string.IsNullOrWhiteSpace(name) ? name.Trim() : "Authenticator"),
                        Account = !string.IsNullOrWhiteSpace(name) && !string.Equals(name, iss, StringComparison.OrdinalIgnoreCase) ? name.Trim() : null,
                        Secret = secret,
                        Digits = digits,
                        Period = period,
                        Algorithm = algo,
                    });
                }
                return results;
            }

            // 2FAS JSON export: { "services": [ { "name": "...", "secret": "...", "otp": { "account": "...", "digits": 6, "period": 30, "algorithm": "SHA1", "tokenType": "TOTP" } } ] }
            // (An encrypted export has no readable "services" array.)
            if (root.ValueKind == JsonValueKind.Object && root.TryGetProperty("services", out var services) && services.ValueKind == JsonValueKind.Array)
            {
                foreach (var s in services.EnumerateArray())
                {
                    if (s.ValueKind != JsonValueKind.Object) continue;
                    string secret = TotpCode.NormalizeSecret(Str(s, "secret"));
                    if (secret.Length < 8) continue;
                    int digits = 6, period = 30;
                    string algo = "SHA1";
                    string? account = null;
                    if (s.TryGetProperty("otp", out var otp) && otp.ValueKind == JsonValueKind.Object)
                    {
                        if (Str(otp, "tokenType") is { Length: > 0 } tokenType
                            && !tokenType.Equals("TOTP", StringComparison.OrdinalIgnoreCase))
                            continue;
                        digits = Int(otp, "digits", 6);
                        period = Int(otp, "period", 30);
                        algo = Algo(Str(otp, "algorithm"));
                        account = Str(otp, "account");
                    }
                    if (!TotpEntry.ValidParameters(digits, period, algo)) continue;
                    string title = Str(s, "name")?.Trim() is { Length: > 0 } named ? named : account ?? "Authenticator";
                    results.Add(new TotpEntry
                    {
                        Title = title,
                        Account = string.IsNullOrWhiteSpace(account) || string.Equals(account, title, StringComparison.OrdinalIgnoreCase) ? null : account,
                        Secret = secret,
                        Digits = digits,
                        Period = period,
                        Algorithm = algo,
                    });
                }
                return results;
            }
        }
        catch (JsonException) { }
        return results;
    }

    /// <summary>SHA1 unless the backup names SHA256 or SHA512; anything else is returned as it is, so it fails the check.</summary>
    static string Algo(string? name) => string.IsNullOrWhiteSpace(name) ? "SHA1" : name.Trim().ToUpperInvariant();

    static string? Str(JsonElement e, string prop)
        => e.TryGetProperty(prop, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;

    static int Int(JsonElement e, string prop, int fallback)
        => e.TryGetProperty(prop, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt32(out int n) ? n : fallback;

    static Dictionary<string, string> ParseQuery(string query)
    {
        var map = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        string q = query.TrimStart('?');
        foreach (string part in q.Split('&', StringSplitOptions.RemoveEmptyEntries))
        {
            int eq = part.IndexOf('=');
            if (eq <= 0) continue;
            string k = Uri.UnescapeDataString(part[..eq]);
            string v = Uri.UnescapeDataString(part[(eq + 1)..]);
            map[k] = v;
        }
        return map;
    }

    static bool ReadVarint(ReadOnlySpan<byte> buf, ref int pos, out ulong value)
    {
        value = 0;
        int shift = 0;
        while (pos < buf.Length && shift < 64)
        {
            byte b = buf[pos++];
            value |= (ulong)(b & 0x7F) << shift;
            if ((b & 0x80) == 0) return true;
            shift += 7;
        }
        return false;
    }

    static bool ReadLengthDelimited(ReadOnlySpan<byte> buf, ref int pos, out ReadOnlySpan<byte> slice)
    {
        slice = default;
        if (!ReadVarint(buf, ref pos, out ulong len) || len > (ulong)(buf.Length - pos)) return false;
        slice = buf.Slice(pos, (int)len);
        pos += (int)len;
        return true;
    }

    static bool SkipField(ReadOnlySpan<byte> buf, ref int pos, int wire)
    {
        switch (wire)
        {
            case 0: return ReadVarint(buf, ref pos, out _);
            case 1: if (pos + 8 > buf.Length) return false; pos += 8; return true;
            case 2: return ReadLengthDelimited(buf, ref pos, out _);
            case 5: if (pos + 4 > buf.Length) return false; pos += 4; return true;
            default: return false;
        }
    }
}

/// <summary>
/// The authenticator entries on this computer. The file is never plain text: the entries are sealed with the
/// system's own protection for the signed-in user (DPAPI on Windows, a per-user key in a private file on Linux), as
/// the friends identity's private key is, and written readable by this user alone. When they can't be sealed
/// nothing is written and the change is refused. The entries stay on this computer: they don't travel with the
/// account or to friends.
/// </summary>
public sealed class TotpStore
{
    public const int MaxEntries = 500;
    const string SealedPrefix = "HOLMTOTP1.";
    static readonly byte[] Purpose = "Holm TotpStore v1"u8.ToArray();
    static readonly JsonSerializerOptions JsonOpts = new() { WriteIndented = false };

    readonly object _gate = new();
    readonly string _file;
    readonly Func<byte[], byte[], byte[]> _protect, _unprotect;
    Dictionary<string, TotpEntry> _entries = new(StringComparer.Ordinal);
    bool _unreadable;

    public event Action? Changed;

    /// <param name="file">Where the sealed entries are kept.</param>
    /// <param name="protect">Seals bytes for this user with an extra secret (the platform's identity protection).</param>
    /// <param name="unprotect">The reverse of <paramref name="protect"/>.</param>
    public TotpStore(string file, Func<byte[], byte[], byte[]> protect, Func<byte[], byte[], byte[]> unprotect)
    {
        _file = file;
        _protect = protect ?? throw new ArgumentNullException(nameof(protect));
        _unprotect = unprotect ?? throw new ArgumentNullException(nameof(unprotect));
        Load();
    }

    /// <summary>The file exists but this user can't open it (sealed on another computer, damaged): it is kept aside, not overwritten.</summary>
    public bool Unreadable => _unreadable;

    /// <summary>Why the last change was refused ("full", "unsealed"), or null.</summary>
    public string? LastError { get; private set; }

    public IReadOnlyList<TotpEntry> Active
    {
        get
        {
            lock (_gate)
            {
                return _entries.Values
                    .OrderBy(e => e.DisplayTitle, StringComparer.CurrentCultureIgnoreCase)
                    .ThenBy(e => e.Id, StringComparer.Ordinal)
                    .Select(e => e.Clone())
                    .ToList();
            }
        }
    }

    public bool HasSecret(string secret)
    {
        string norm = TotpCode.NormalizeSecret(secret);
        if (norm.Length == 0) return false;
        lock (_gate) return _entries.Values.Any(e => string.Equals(e.Secret, norm, StringComparison.OrdinalIgnoreCase));
    }

    /// <summary>Adds one entry (or renames the one with the same secret). Null when it isn't valid or couldn't be saved.</summary>
    public TotpEntry? Add(TotpEntry entry)
    {
        TotpEntry? result = null;
        lock (_gate)
        {
            LastError = null;
            var next = new Dictionary<string, TotpEntry>(_entries, StringComparer.Ordinal);
            if (Clean(entry) is not { } clean) return null;
            var existing = next.Values.FirstOrDefault(e => string.Equals(e.Secret, clean.Secret, StringComparison.OrdinalIgnoreCase));
            if (existing != null)
            {
                var renamed = existing.Clone();
                renamed.Title = clean.Title;
                renamed.Account = clean.Account ?? existing.Account;
                next[renamed.Id] = renamed;
                result = renamed.Clone();
            }
            else
            {
                if (next.Count >= MaxEntries) { LastError = "full"; return null; }
                next[clean.Id] = clean;
                result = clean.Clone();
            }
            if (!Commit(next)) return null;
        }
        Changed?.Invoke();
        return result;
    }

    /// <summary>Adds the entries that aren't there yet; returns the ones added (none when the list is full or can't be saved).</summary>
    public List<TotpEntry> AddMany(IEnumerable<TotpEntry> incoming)
    {
        var added = new List<TotpEntry>();
        lock (_gate)
        {
            LastError = null;
            var next = new Dictionary<string, TotpEntry>(_entries, StringComparer.Ordinal);
            foreach (var raw in incoming)
            {
                if (Clean(raw) is not { } clean) continue;
                if (next.Values.Any(e => string.Equals(e.Secret, clean.Secret, StringComparison.OrdinalIgnoreCase))) continue;
                if (next.Count >= MaxEntries) { LastError = "full"; break; }
                next[clean.Id] = clean;
                added.Add(clean.Clone());
            }
            if (added.Count == 0) return added;
            if (!Commit(next)) return new List<TotpEntry>();
        }
        Changed?.Invoke();
        return added;
    }

    public bool Delete(string id)
    {
        lock (_gate)
        {
            LastError = null;
            if (!_entries.ContainsKey(id)) return false;
            var next = new Dictionary<string, TotpEntry>(_entries, StringComparer.Ordinal);
            next.Remove(id);
            if (!Commit(next)) return false;
        }
        Changed?.Invoke();
        return true;
    }

    /// <summary>A valid entry with its fields tidied, a new id when it has none, or null.</summary>
    static TotpEntry? Clean(TotpEntry raw)
    {
        string secret = TotpCode.NormalizeSecret(raw.Secret);
        if (secret.Length < 8 || secret.Length > 256 || TotpCode.DecodeBase32(secret) == null) return null;
        string algo = (raw.Algorithm ?? "SHA1").Trim().ToUpperInvariant();
        if (!TotpEntry.ValidParameters(raw.Digits, raw.Period, algo)) return null;
        var clean = raw.Clone();
        clean.Secret = secret;
        clean.Algorithm = algo;
        clean.Id = string.IsNullOrWhiteSpace(clean.Id) ? Guid.NewGuid().ToString("N") : clean.Id.Trim();
        clean.Title = Cut(clean.DisplayTitle, 80);
        clean.Account = string.IsNullOrWhiteSpace(clean.Account) ? null : Cut(clean.Account.Trim(), 120);
        return clean;
    }

    static string Cut(string text, int max) => text.Length <= max ? text : text[..max];

    void Load()
    {
        if (!File.Exists(_file)) return;
        byte[]? json = null;
        try
        {
            string raw = File.ReadAllText(_file, Encoding.UTF8).Trim();
            if (!raw.StartsWith(SealedPrefix, StringComparison.Ordinal)) throw new InvalidDataException("Not sealed.");
            json = _unprotect(Convert.FromBase64String(raw[SealedPrefix.Length..]), Purpose);
            var list = JsonSerializer.Deserialize<List<TotpEntry>>(json, JsonOpts) ?? new();
            foreach (var e in list)
                if (Clean(e) is { } clean) _entries[clean.Id] = clean;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or CryptographicException or FormatException
                                       or JsonException or InvalidDataException or ArgumentException)
        {
            _unreadable = true;
            _entries.Clear();
            Diag.Log("Authenticator: the saved entries couldn't be opened (" + ex.GetType().Name + ")");
        }
        finally
        {
            if (json != null) CryptographicOperations.ZeroMemory(json);
        }
    }

    /// <summary>Seals and writes <paramref name="next"/>; it becomes the list only when that worked.</summary>
    bool Commit(Dictionary<string, TotpEntry> next)
    {
        byte[]? plain = null;
        try
        {
            plain = JsonSerializer.SerializeToUtf8Bytes(next.Values.ToList(), JsonOpts);
            byte[] sealedBytes = _protect(plain, Purpose);
            string content = SealedPrefix + Convert.ToBase64String(sealedBytes);
            string? dir = Path.GetDirectoryName(_file);
            if (!string.IsNullOrEmpty(dir)) SecurityGuards.EnsurePrivateDirectory(dir);
            if (_unreadable && File.Exists(_file))
            {
                // What we couldn't open may still be opened elsewhere: keep it before writing ours.
                string aside = _file + ".unreadable";
                if (!File.Exists(aside)) File.Move(_file, aside);
            }
            SecurityGuards.WritePrivateFile(_file, content);
            _unreadable = false;
            _entries = next;
            return true;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or CryptographicException or PlatformNotSupportedException
                                       or ArgumentException or NotSupportedException or InvalidOperationException)
        {
            // Never a plain-text fallback: without protection the secrets stay out of the file.
            LastError = "unsealed";
            Diag.Log("Authenticator: couldn't save the entries (" + ex.GetType().Name + ")");
            return false;
        }
        finally
        {
            if (plain != null) CryptographicOperations.ZeroMemory(plain);
        }
    }
}
