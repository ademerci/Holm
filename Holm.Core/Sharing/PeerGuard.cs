using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;

namespace WinNotch.Sharing;

/// <summary>
/// Sharing-layer security helpers: canonical NIST P-256 key validation, strict topic/color/URI checks,
/// Unicode bidi/format character stripping, constant-time comparisons, and local-LAN address checks.
/// </summary>
public static class SharingGuards
{
    public const int MaxTopicLength = 64;

    /// <summary>
    /// Decodes a Base64Url P-256 SubjectPublicKeyInfo string, validates it uses NIST P-256 with no trailing bytes,
    /// and outputs the canonical unpadded 122-char Base64Url encoding so non-canonical variants map to one identity.
    /// </summary>
    public static bool TryCanonicalizeP256Key(string? rawBase64Url, out string canonical)
    {
        canonical = "";
        if (string.IsNullOrWhiteSpace(rawBase64Url) || rawBase64Url.Length > 200) return false;
        try
        {
            using var key = ImportCanonicalP256PublicKey(rawBase64Url, out canonical);
            return true;
        }
        catch (Exception ex) when (ex is CryptographicException or FormatException or ArgumentException or PlatformNotSupportedException)
        {
            canonical = "";
            return false;
        }
    }

    /// <summary>
    /// Imports a NIST P-256 public key and returns both the key instance and its canonical unpadded Base64Url SPKI string.
    /// </summary>
    public static ECDiffieHellman ImportCanonicalP256PublicKey(string rawBase64Url, out string canonical)
    {
        if (string.IsNullOrWhiteSpace(rawBase64Url) || rawBase64Url.Length > 200)
            throw new CryptographicException("Invalid public key length.");
        byte[] spki = FriendIdentity.FromBase64Url(rawBase64Url);
        var key = SecurityGuards.ImportP256PublicKey(spki);
        try
        {
            canonical = FriendIdentity.Base64Url(key.ExportSubjectPublicKeyInfo());
            return key;
        }
        catch
        {
            key.Dispose();
            throw;
        }
    }

    /// <summary>Verifies an imported private/public ECDH key uses the exact NIST P-256 curve.</summary>
    public static bool IsValidP256Key(ECDiffieHellman? key)
    {
        if (key == null) return false;
        try
        {
            if (key.KeySize != 256) return false;
            var p = key.ExportParameters(includePrivateParameters: false);
            return p.Curve.IsNamed && string.Equals(p.Curve.Oid?.Value, SecurityGuards.NistP256Oid, StringComparison.Ordinal);
        }
        catch (Exception ex) when (ex is CryptographicException or PlatformNotSupportedException or ObjectDisposedException)
        {
            return false;
        }
    }

    /// <summary>Strict ASCII topic check (\A[A-Za-z0-9_-]{1,64}\z); never matches trailing newlines.</summary>
    public static bool IsValidTopic(string? topic)
    {
        if (string.IsNullOrEmpty(topic) || topic.Length > MaxTopicLength) return false;
        foreach (char c in topic)
        {
            if (!(char.IsAsciiLetterOrDigit(c) || c is '_' or '-')) return false;
        }
        return true;
    }

    /// <summary>Strict #RRGGBB color check without .NET regex '$' trailing-newline quirk.</summary>
    public static bool IsValidColor(string? color)
    {
        if (color is not { Length: 7 } || color[0] != '#') return false;
        for (int i = 1; i < 7; i++)
        {
            if (!Uri.IsHexDigit(color[i])) return false;
        }
        return true;
    }

    /// <summary>Constant-time UTF-8 comparison for secret tokens/proofs.</summary>
    public static bool FixedTimeEquals(string? a, string? b)
    {
        if (a == null || b == null) return false;
        byte[] ba = Encoding.UTF8.GetBytes(a);
        byte[] bb = Encoding.UTF8.GetBytes(b);
        return ba.Length == bb.Length && CryptographicOperations.FixedTimeEquals(ba, bb);
    }

    /// <summary>
    /// True for Unicode bidirectional overrides/isolates, line/paragraph separators, and invisible/zero-width
    /// spoofing characters (preserving ZWJ U+200D when <paramref name="allowZwj"/> is true for multi-codepoint emoji).
    /// </summary>
    public static bool IsUnsafeFormatChar(char c, bool allowZwj = false)
    {
        if (allowZwj && c == '\u200D') return false;
        if (FileTransfer.IsDirectionMark(c)) return true;
        if (c is '\u200B' or '\u200C' or '\u200D' or '\u00AD' or '\u034F' or '\u180E'
            or '\u2028' or '\u2029' or '\uFEFF'
            or (>= '\u2060' and <= '\u2064')
            or (>= '\uFFF9' and <= '\uFFFB'))
            return true;
        return CharUnicodeInfo.GetUnicodeCategory(c) == UnicodeCategory.Format;
    }

    /// <summary>
    /// Removes control characters (optionally keeping '\n'), bidi overrides, invisible format spoof chars,
    /// and Unicode Tag characters (U+E0000..U+E007F).
    /// </summary>
    public static string StripUnsafeText(string? text, bool keepNewlines = false, bool allowZwj = true)
    {
        if (string.IsNullOrEmpty(text)) return "";
        if (keepNewlines) text = text.Replace("\r\n", "\n");
        var sb = new StringBuilder(text.Length);
        for (int i = 0; i < text.Length; i++)
        {
            char c = text[i];
            // Strip Unicode Tag block (U+E0000..U+E007F -> surrogate pair starting with U+DB40).
            if (c == '\uDB40' && i + 1 < text.Length && char.IsLowSurrogate(text[i + 1]))
            {
                i++;
                continue;
            }
            if (keepNewlines && c == '\n')
            {
                sb.Append('\n');
                continue;
            }
            if (char.IsControl(c) || IsUnsafeFormatChar(c, allowZwj)) continue;
            sb.Append(c);
        }
        return sb.ToString();
    }

    /// <summary>
    /// Strict inbox server URL check: public HTTPS (or test loopback), not blocked, root path only ("/" or ""),
    /// and default port 443 in production.
    /// </summary>
    public static bool IsSafeInboxServerUri(string? url, bool allowLoopbackWhenTesting = true)
    {
        if (string.IsNullOrWhiteSpace(url)) return false;
        string normalized = url.Trim().TrimEnd('/');
        if (FriendIdentity.IsBlockedServer(normalized)) return false;
        if (!SecurityGuards.IsSafePublicHttpsUri(normalized, allowLoopbackWhenTesting)) return false;
        if (!Uri.TryCreate(normalized, UriKind.Absolute, out var uri)) return false;
        if (uri.AbsolutePath is not ("" or "/")) return false;
        bool isTestLoopback = allowLoopbackWhenTesting && SecurityGuards.IsTestLoopbackAllowed()
                              && (uri.IsLoopback || uri.Host.Equals("localhost", StringComparison.OrdinalIgnoreCase));
        if (!isTestLoopback && !uri.IsDefaultPort) return false;
        return true;
    }

    /// <summary>
    /// True only when <paramref name="server"/> targets a trusted inbox host: Holm's relay, legacy ntfy.sh
    /// (only when <paramref name="allowLegacyNtfy"/> is enabled), or the user's explicitly configured custom server.
    /// Prevents 0-click IP disclosure and amplification to arbitrary third-party domains from untrusted cards/groups.
    /// </summary>
    public static bool IsTrustedInboxServer(string? server, string? configuredCustomServer = null, bool allowLegacyNtfy = false)
    {
        string normalized = FriendIdentity.NormalizeServer(server);
        if (!IsSafeInboxServerUri(normalized, allowLoopbackWhenTesting: true)) return false;

        string relay = FriendIdentity.NormalizeServer(FriendIdentity.RelayServer);
        if (string.Equals(normalized, relay, StringComparison.OrdinalIgnoreCase)) return true;

        if (allowLegacyNtfy)
        {
            string legacy = FriendIdentity.NormalizeServer(FriendIdentity.DefaultServer);
            if (string.Equals(normalized, legacy, StringComparison.OrdinalIgnoreCase)) return true;
        }

        if (!string.IsNullOrWhiteSpace(configuredCustomServer))
        {
            string custom = FriendIdentity.NormalizeServer(configuredCustomServer);
            if (IsSafeInboxServerUri(custom, allowLoopbackWhenTesting: true)
                && string.Equals(normalized, custom, StringComparison.OrdinalIgnoreCase))
                return true;
        }

        return false;
    }

    /// <summary>
    /// True only for local unicast LAN/loopback addresses (RFC1918, IPv4/IPv6 link-local, IPv6 ULA, loopback).
    /// Rejects public Internet IPs, unspecified 0.0.0.0/::, broadcast, and multicast addresses.
    /// </summary>
    public static bool IsLocalLanAddress(IPAddress? ip)
    {
        if (ip == null) return false;
        if (ip.IsIPv4MappedToIPv6) ip = ip.MapToIPv4();
        if (IPAddress.IsLoopback(ip)) return true;

        if (ip.AddressFamily == AddressFamily.InterNetwork)
        {
            Span<byte> b = stackalloc byte[4];
            if (!ip.TryWriteBytes(b, out int n) || n != 4) return false;
            if (b[0] == 0 || b[0] >= 224) return false; // unspecified, multicast, broadcast/reserved
            if (b[0] == 10) return true; // 10.0.0.0/8
            if (b[0] == 172 && b[1] >= 16 && b[1] <= 31) return true; // 172.16.0.0/12
            if (b[0] == 192 && b[1] == 168) return true; // 192.168.0.0/16
            if (b[0] == 169 && b[1] == 254) return true; // 169.254.0.0/16 link-local
            if (b[0] == 100 && (b[1] & 0xC0) == 64) return true; // 100.64.0.0/10 shared/CGNAT LAN
            return false;
        }

        if (ip.AddressFamily == AddressFamily.InterNetworkV6)
        {
            if (ip.Equals(IPAddress.IPv6Any) || ip.Equals(IPAddress.IPv6None) || ip.IsIPv6Multicast) return false;
            if (ip.IsIPv6LinkLocal) return true;
            Span<byte> b = stackalloc byte[16];
            if (!ip.TryWriteBytes(b, out int n) || n != 16) return false;
            return (b[0] & 0xFE) == 0xFC; // fc00::/7 ULA
        }

        return false;
    }

    /// <summary>True if a filename has a dangerous OS execution extension or is extensionless (when untrusted).</summary>
    public static bool IsDangerousOrExtensionlessFile(string? nameOrPath)
    {
        if (SecurityGuards.IsDangerousOpenExtension(nameOrPath)) return true;
        string trimmed = (nameOrPath ?? "").Trim().TrimEnd('.', ' ');
        string ext = System.IO.Path.GetExtension(trimmed);
        return string.IsNullOrEmpty(ext);
    }

    /// <summary>
    /// True if a received file on disk should never be offered a one-click OS "Open" button: dangerous or
    /// missing extension, symbolic link/reparse point, unreadable, or executable/script/launcher magic bytes
    /// (PE <c>MZ</c>, ELF <c>\x7FELF</c>, Mach-O, Unix shebang <c>#!</c>, or <c>[Desktop Entry]</c>).
    /// </summary>
    public static bool IsDangerousReceivedFile(string? path)
    {
        if (string.IsNullOrWhiteSpace(path)) return true;
        if (IsDangerousOrExtensionlessFile(path)) return true;
        if (SecurityGuards.IsLink(path)) return true;
        return HasDangerousFileHeader(path);
    }

    /// <summary>Inspects the first bytes of a file for executable, script, or launcher magic headers (fail-closed on I/O error).</summary>
    public static bool HasDangerousFileHeader(string path)
    {
        try
        {
            using var stream = new System.IO.FileStream(path, System.IO.FileMode.Open, System.IO.FileAccess.Read,
                System.IO.FileShare.ReadWrite | System.IO.FileShare.Delete);
            Span<byte> buf = stackalloc byte[64];
            int read = stream.Read(buf);
            return HasDangerousMagicBytes(buf[..read]);
        }
        catch (Exception ex) when (ex is System.IO.IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            return true; // fail closed when file header cannot be inspected
        }
    }

    public static bool HasDangerousMagicBytes(ReadOnlySpan<byte> header)
    {
        if (header.Length >= 2 && header[0] == (byte)'M' && header[1] == (byte)'Z') return true; // PE / DOS executable
        if (header.Length >= 4 && header[0] == 0x7F && header[1] == (byte)'E' && header[2] == (byte)'L' && header[3] == (byte)'F') return true; // ELF
        if (header.Length >= 4
            && ((header[0] == 0xFE && header[1] == 0xED && header[2] == 0xFA && (header[3] == 0xCE || header[3] == 0xCF))
                || ((header[0] == 0xCE || header[0] == 0xCF) && header[1] == 0xFA && header[2] == 0xED && header[3] == 0xFE)
                || (header[0] == 0xCA && header[1] == 0xFE && header[2] == 0xBA && header[3] == 0xBE)))
            return true; // Mach-O / Java class

        // Strip optional UTF-8 BOM before checking script/launcher text headers.
        if (header.Length >= 3 && header[0] == 0xEF && header[1] == 0xBB && header[2] == 0xBF)
            header = header[3..];
        if (header.Length >= 2 && header[0] == (byte)'#' && header[1] == (byte)'!') return true; // Unix shebang

        // Trim leading ASCII whitespace / newlines before checking [Desktop Entry].
        int offset = 0;
        while (offset < header.Length && header[offset] is (byte)' ' or (byte)'\t' or (byte)'\r' or (byte)'\n')
            offset++;
        ReadOnlySpan<byte> rest = header[offset..];
        ReadOnlySpan<byte> desktop = "[Desktop Entry]"u8;
        if (rest.Length >= desktop.Length)
        {
            bool match = true;
            for (int i = 0; i < desktop.Length; i++)
            {
                byte a = rest[i];
                byte b = desktop[i];
                if (a >= (byte)'A' && a <= (byte)'Z') a = (byte)(a + 32);
                if (b >= (byte)'A' && b <= (byte)'Z') b = (byte)(b + 32);
                if (a != b) { match = false; break; }
            }
            if (match) return true;
        }
        return false;
    }
}

/// <summary>Bounded O(1) LRU string set (thread-safe via external or internal lock).</summary>
internal sealed class BoundedLruSet
{
    readonly int _capacity;
    readonly Dictionary<string, LinkedListNode<string>> _map;
    readonly LinkedList<string> _order = new();

    public BoundedLruSet(int capacity)
    {
        if (capacity < 1) throw new ArgumentOutOfRangeException(nameof(capacity));
        _capacity = capacity;
        _map = new Dictionary<string, LinkedListNode<string>>(Math.Min(capacity, 256), StringComparer.Ordinal);
    }

    public int Count => _map.Count;

    public bool Contains(string value)
    {
        if (!_map.TryGetValue(value, out var node)) return false;
        _order.Remove(node);
        _order.AddLast(node);
        return true;
    }

    /// <summary>Adds <paramref name="value"/>; returns true if it was not already present.</summary>
    public bool Add(string value)
    {
        if (_map.TryGetValue(value, out var existing))
        {
            _order.Remove(existing);
            _order.AddLast(existing);
            return false;
        }
        while (_map.Count >= _capacity && _order.First is { } oldest)
        {
            _order.RemoveFirst();
            _map.Remove(oldest.Value);
        }
        var node = _order.AddLast(value);
        _map[value] = node;
        return true;
    }

    public bool Remove(string value)
    {
        if (!_map.TryGetValue(value, out var node)) return false;
        _order.Remove(node);
        _map.Remove(value);
        return true;
    }

    public void Clear()
    {
        _map.Clear();
        _order.Clear();
    }
}

/// <summary>Categories of incoming peer events governed by <see cref="PeerGuard"/>.</summary>
public enum PeerEventKind
{
    Chat,
    ReactionOrEdit,
    Profile,
    Offer,
    GroupInvite,
    GroupChat,
    Presence,
    DeviceQuery,
    StrangerRequest,
}

/// <summary>
/// Per-canonical-peer token-bucket rate limiter, offer cooldown tracker, and escalating auto-quarantine
/// circuit breaker (5m -> 30m -> 24h) defending Holm against hostile friends and strangers.
/// </summary>
public sealed class PeerGuard
{
    public const int MaxTrackedPeers = 512;
    public const int ViolationThreshold = 3;
    public const int ViolationWindowSeconds = 600;
    public const int StrikeDecaySeconds = 24 * 60 * 60;
    public const int GlobalStrangerLimitPerMinute = 15;
    public const int OfferMinIntervalSeconds = 15;
    public const int BaseDeclineCooldownSeconds = 30;
    public const int MaxDeclineCooldownSeconds = 300;

    static readonly long[] QuarantineDurationsSeconds = { 5 * 60, 30 * 60, 24 * 60 * 60 };

    sealed class Bucket
    {
        public double Tokens;
        public long LastRefill;
    }

    sealed class PeerState
    {
        public readonly Dictionary<PeerEventKind, Bucket> Buckets = new();
        public readonly Queue<long> Violations = new();
        public int QuarantineStrikes;
        public long QuarantinedUntil;
        public long LastStrikeAt;
        public long LastSeenAt;
        public long LastOfferAt;
        public long OfferCooldownUntil;
        public int ConsecutiveDeclines;
        public long LastDeclineAt;
        public long LastAuditLogAt;
    }

    readonly object _gate = new();
    readonly Dictionary<string, PeerState> _peers = new(StringComparer.Ordinal);
    readonly Queue<long> _globalStrangerHits = new();
    readonly Action<string>? _auditLog;

    public PeerGuard(Action<string>? auditLog = null) => _auditLog = auditLog;

    public int TrackedPeerCount { get { lock (_gate) return _peers.Count; } }

    static (double Capacity, double RefillPerSecond) QuotaFor(PeerEventKind kind) => kind switch
    {
        PeerEventKind.Chat => (10, 20.0 / 60.0),              // 20/min, burst 10
        PeerEventKind.ReactionOrEdit => (15, 30.0 / 60.0),    // 30/min, burst 15
        PeerEventKind.Profile => (2, 3.0 / 600.0),            // 3/10min, burst 2
        PeerEventKind.Offer => (2, 2.0 / 60.0),               // 2/min, burst 2
        PeerEventKind.GroupInvite => (2, 3.0 / 3600.0),       // 3/hour, burst 2
        PeerEventKind.GroupChat => (12, 30.0 / 60.0),         // 30/min, burst 12
        PeerEventKind.Presence => (4, 12.0 / 60.0),           // 12/min, burst 4
        PeerEventKind.DeviceQuery => (2, 6.0 / 60.0),         // 6/min, burst 2
        PeerEventKind.StrangerRequest => (3, 3.0 / 600.0),    // 3/10min, burst 3
        _ => (5, 10.0 / 60.0),
    };

    public bool IsQuarantined(string peerKey, long nowSeconds)
    {
        if (string.IsNullOrEmpty(peerKey)) return false;
        lock (_gate)
            return _peers.TryGetValue(peerKey, out var state) && state.QuarantinedUntil > nowSeconds;
    }

    public long QuarantinedUntil(string peerKey, long nowSeconds)
    {
        if (string.IsNullOrEmpty(peerKey)) return 0;
        lock (_gate)
            return _peers.TryGetValue(peerKey, out var state) && state.QuarantinedUntil > nowSeconds
                ? state.QuarantinedUntil : 0;
    }

    /// <summary>
    /// Checks quarantine, global stranger caps, and per-peer token bucket. Exceeding a quota records a
    /// violation and escalates repeat offenders into automatic quarantine (5m -> 30m -> 24h).
    /// </summary>
    public bool Allow(string peerKey, PeerEventKind kind, long nowSeconds, bool isFriend)
    {
        if (string.IsNullOrEmpty(peerKey)) return false;
        lock (_gate)
        {
            var state = GetOrCreate(peerKey, nowSeconds);
            if (state.QuarantinedUntil > nowSeconds) return false;

            if (!isFriend && kind == PeerEventKind.StrangerRequest)
            {
                while (_globalStrangerHits.Count > 0 && nowSeconds - _globalStrangerHits.Peek() >= 60)
                    _globalStrangerHits.Dequeue();
                if (_globalStrangerHits.Count >= GlobalStrangerLimitPerMinute)
                {
                    RecordViolationLocked(peerKey, state, nowSeconds, "global stranger flood", weight: 1);
                    return false;
                }
            }

            if (kind == PeerEventKind.Offer)
            {
                if (state.OfferCooldownUntil > nowSeconds)
                {
                    RecordViolationLocked(peerKey, state, nowSeconds, "offer during decline cooldown", weight: 1);
                    return false;
                }
                if (state.LastOfferAt > 0 && nowSeconds - state.LastOfferAt < OfferMinIntervalSeconds && nowSeconds >= state.LastOfferAt)
                {
                    RecordViolationLocked(peerKey, state, nowSeconds, "rapid offer flood", weight: 1);
                    return false;
                }
            }

            if (!ConsumeToken(state, kind, nowSeconds))
            {
                RecordViolationLocked(peerKey, state, nowSeconds, $"rate limit exceeded ({kind})", weight: 1);
                return false;
            }

            if (!isFriend && kind == PeerEventKind.StrangerRequest)
                _globalStrangerHits.Enqueue(nowSeconds);
            if (kind == PeerEventKind.Offer)
                state.LastOfferAt = nowSeconds;

            return true;
        }
    }

    /// <summary>Records an explicit protocol/frame violation; returns true if the peer is now quarantined.</summary>
    public bool RecordViolation(string peerKey, long nowSeconds, string reason, int weight = 1)
    {
        if (string.IsNullOrEmpty(peerKey)) return false;
        lock (_gate)
        {
            var state = GetOrCreate(peerKey, nowSeconds);
            return RecordViolationLocked(peerKey, state, nowSeconds, reason, Math.Max(1, weight));
        }
    }

    /// <summary>Applies an escalating post-decline offer cooldown (30s -> 60s -> 120s -> 300s) for this peer.</summary>
    public void RecordOfferDeclined(string peerKey, long nowSeconds)
    {
        if (string.IsNullOrEmpty(peerKey)) return;
        lock (_gate)
        {
            var state = GetOrCreate(peerKey, nowSeconds);
            if (state.LastDeclineAt > 0 && nowSeconds - state.LastDeclineAt <= ViolationWindowSeconds)
                state.ConsecutiveDeclines = Math.Min(state.ConsecutiveDeclines + 1, 6);
            else
                state.ConsecutiveDeclines = 1;
            state.LastDeclineAt = nowSeconds;
            long cooldown = Math.Min(MaxDeclineCooldownSeconds, BaseDeclineCooldownSeconds * (1L << Math.Min(state.ConsecutiveDeclines - 1, 4)));
            state.OfferCooldownUntil = Math.Max(state.OfferCooldownUntil, nowSeconds + cooldown);
        }
    }

    public bool IsOfferInCooldown(string peerKey, long nowSeconds)
    {
        if (string.IsNullOrEmpty(peerKey)) return false;
        lock (_gate)
        {
            if (!_peers.TryGetValue(peerKey, out var state)) return false;
            return state.QuarantinedUntil > nowSeconds || state.OfferCooldownUntil > nowSeconds;
        }
    }

    public void ClearPeer(string peerKey)
    {
        if (string.IsNullOrEmpty(peerKey)) return;
        lock (_gate) _peers.Remove(peerKey);
    }

    bool RecordViolationLocked(string peerKey, PeerState state, long nowSeconds, string reason, int weight)
    {
        while (state.Violations.Count > 0 && nowSeconds - state.Violations.Peek() > ViolationWindowSeconds)
            state.Violations.Dequeue();
        for (int i = 0; i < weight; i++) state.Violations.Enqueue(nowSeconds);

        if (state.Violations.Count >= ViolationThreshold)
        {
            if (state.LastStrikeAt > 0 && nowSeconds - state.LastStrikeAt > StrikeDecaySeconds)
                state.QuarantineStrikes = 0;
            int tier = Math.Min(state.QuarantineStrikes, QuarantineDurationsSeconds.Length - 1);
            long duration = QuarantineDurationsSeconds[tier];
            state.QuarantineStrikes = Math.Min(state.QuarantineStrikes + 1, QuarantineDurationsSeconds.Length);
            state.LastStrikeAt = nowSeconds;
            state.QuarantinedUntil = Math.Max(state.QuarantinedUntil, nowSeconds + duration);
            state.Violations.Clear();
            if (nowSeconds - state.LastAuditLogAt >= 60)
            {
                state.LastAuditLogAt = nowSeconds;
                string tag = peerKey.Length > 12 ? peerKey[..12] + "…" : peerKey;
                _auditLog?.Invoke($"PeerGuard: quarantined {tag} for {duration / 60}m ({reason}, strike {state.QuarantineStrikes})");
            }
            return true;
        }
        return state.QuarantinedUntil > nowSeconds;
    }

    static bool ConsumeToken(PeerState state, PeerEventKind kind, long nowSeconds)
    {
        var (capacity, rate) = QuotaFor(kind);
        if (!state.Buckets.TryGetValue(kind, out var bucket))
        {
            bucket = new Bucket { Tokens = capacity, LastRefill = nowSeconds };
            state.Buckets[kind] = bucket;
        }
        else if (nowSeconds > bucket.LastRefill)
        {
            double elapsed = nowSeconds - bucket.LastRefill;
            bucket.Tokens = Math.Min(capacity, bucket.Tokens + elapsed * rate);
            bucket.LastRefill = nowSeconds;
        }
        else if (nowSeconds < bucket.LastRefill)
        {
            bucket.LastRefill = nowSeconds;
        }

        if (bucket.Tokens < 1.0) return false;
        bucket.Tokens -= 1.0;
        return true;
    }

    PeerState GetOrCreate(string peerKey, long nowSeconds)
    {
        if (_peers.TryGetValue(peerKey, out var state))
        {
            state.LastSeenAt = nowSeconds;
            return state;
        }
        if (_peers.Count >= MaxTrackedPeers)
        {
            // Evict least-recently-seen non-quarantined peer first; else oldest overall.
            string? victim = null;
            long oldest = long.MaxValue;
            foreach (var (k, v) in _peers)
            {
                bool activeQuarantine = v.QuarantinedUntil > nowSeconds;
                long score = activeQuarantine ? v.LastSeenAt + 86_400 : v.LastSeenAt;
                if (score < oldest)
                {
                    oldest = score;
                    victim = k;
                }
            }
            if (victim != null) _peers.Remove(victim);
        }
        state = new PeerState { LastSeenAt = nowSeconds };
        _peers[peerKey] = state;
        return state;
    }
}
