using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using WinNotch;
using WinNotch.Sharing;
using Xunit;

namespace WinNotch.Tests;

/// <summary>
/// Unit and integration tests for patch 2.9.2 P2P, Sharing, Crypto, Chat, Stream, Call, and LAN security hardening.
/// </summary>
public sealed class SharingSecurityHardeningTests
{
    // ───────────── PeerGuard rate limits, global stranger cap, auto-quarantine, offer cooldown ─────────────

    [Fact]
    public void PeerGuard_enforces_per_peer_rate_limits_and_escalates_quarantine()
    {
        var guard = new PeerGuard();
        long t = 1_700_000_000;
        const string peer = "peer-key-1";

        // Chat burst capacity is 10: first 10 pass, 11th..13th trigger 3 violations -> 5m quarantine.
        for (int i = 0; i < 10; i++)
            Assert.True(guard.Allow(peer, PeerEventKind.Chat, t, isFriend: true));
        Assert.False(guard.Allow(peer, PeerEventKind.Chat, t, isFriend: true));
        Assert.False(guard.Allow(peer, PeerEventKind.Chat, t, isFriend: true));
        Assert.False(guard.Allow(peer, PeerEventKind.Chat, t, isFriend: true));
        Assert.True(guard.IsQuarantined(peer, t));

        // Still quarantined at +4m, released at +6m.
        Assert.True(guard.IsQuarantined(peer, t + 4 * 60));
        Assert.False(guard.IsQuarantined(peer, t + 6 * 60));

        // Trigger second quarantine -> 30m.
        long t2 = t + 6 * 60;
        guard.RecordViolation(peer, t2, "malformed 1");
        guard.RecordViolation(peer, t2, "malformed 2");
        guard.RecordViolation(peer, t2, "malformed 3");
        Assert.True(guard.IsQuarantined(peer, t2 + 25 * 60));
        Assert.False(guard.IsQuarantined(peer, t2 + 31 * 60));

        // Trigger third quarantine -> 24h.
        long t3 = t2 + 31 * 60;
        guard.RecordViolation(peer, t3, "malformed 4");
        guard.RecordViolation(peer, t3, "malformed 5");
        guard.RecordViolation(peer, t3, "malformed 6");
        Assert.True(guard.IsQuarantined(peer, t3 + 20 * 3600));
        Assert.False(guard.IsQuarantined(peer, t3 + 25 * 3600));
    }

    [Fact]
    public void PeerGuard_caps_global_stranger_requests_across_distinct_keys()
    {
        var guard = new PeerGuard();
        long t = 1_700_000_000;

        for (int i = 0; i < PeerGuard.GlobalStrangerLimitPerMinute; i++)
            Assert.True(guard.Allow($"stranger-{i}", PeerEventKind.StrangerRequest, t, isFriend: false));
        Assert.False(guard.Allow("stranger-over", PeerEventKind.StrangerRequest, t, isFriend: false));

        // Recovers after 1 minute.
        Assert.True(guard.Allow("stranger-after", PeerEventKind.StrangerRequest, t + 61, isFriend: false));
    }

    [Fact]
    public void PeerGuard_applies_offer_spacing_and_escalating_post_decline_cooldown()
    {
        var guard = new PeerGuard();
        long t = 1_700_000_000;
        const string peer = "friend-key-offer";

        Assert.True(guard.Allow(peer, PeerEventKind.Offer, t, isFriend: true));
        Assert.False(guard.Allow(peer, PeerEventKind.Offer, t + 5, isFriend: true)); // < 15s min interval
        Assert.True(guard.Allow(peer, PeerEventKind.Offer, t + 16, isFriend: true));

        // First decline -> 30s cooldown.
        guard.RecordOfferDeclined(peer, t + 20);
        Assert.True(guard.IsOfferInCooldown(peer, t + 45));
        Assert.False(guard.IsOfferInCooldown(peer, t + 51));

        // Second decline -> 60s cooldown.
        guard.RecordOfferDeclined(peer, t + 52);
        Assert.True(guard.IsOfferInCooldown(peer, t + 105));
        Assert.False(guard.IsOfferInCooldown(peer, t + 113));
    }

    [Fact]
    public void PeerGuard_bounds_tracked_peers_under_churn()
    {
        var guard = new PeerGuard();
        long t = 1_700_000_000;
        for (int i = 0; i < PeerGuard.MaxTrackedPeers + 200; i++)
            guard.Allow($"peer-{i}", PeerEventKind.Presence, t + i, isFriend: true);
        Assert.InRange(guard.TrackedPeerCount, 1, PeerGuard.MaxTrackedPeers);
    }

    // ───────────── Canonical P-256 keys, URI/topic/text/crypto hygiene ─────────────

    [Fact]
    public void Canonical_P256_keys_normalize_padding_and_base64_variants()
    {
        using var alice = FriendIdentity.Create("Alice", null);
        using var bob = FriendIdentity.Create("Bob", null);
        byte[] spki = alice.Key.ExportSubjectPublicKeyInfo();
        string canonical = FriendIdentity.Base64Url(spki);
        string standardB64 = Convert.ToBase64String(spki);
        string paddedUrl = canonical + "==";

        Assert.True(SharingGuards.TryCanonicalizeP256Key(canonical, out string c1));
        Assert.True(SharingGuards.TryCanonicalizeP256Key(standardB64, out string c2));
        Assert.True(SharingGuards.TryCanonicalizeP256Key(paddedUrl, out string c3));
        Assert.Equal(canonical, c1);
        Assert.Equal(canonical, c2);
        Assert.Equal(canonical, c3);

        // Safety numbers match regardless of padding/variant.
        Assert.Equal(ChatCrypto.SafetyNumber(canonical, bob.PublicKey), ChatCrypto.SafetyNumber(paddedUrl, bob.PublicKey));

        // FriendNotes.Open accepts padded sender key from legacy/non-canonical sender but outputs canonical senderKey.
        string sealedNote = FriendNotes.Seal(alice, bob.AsFriend(),
            new FriendNote(FriendNoteKind.Wave, "Alice", DateTimeOffset.UtcNow.ToUnixTimeSeconds()));
        string[] parts = sealedNote.Split(' ');
        string paddedNote = $"{parts[0]} {parts[1]}== {parts[2]}";
        var opened = FriendNotes.Open(bob, paddedNote, out string senderOut);
        Assert.NotNull(opened);
        Assert.Equal(canonical, senderOut);
    }

    [Fact]
    public void SafeInboxServerUri_and_TrustedInboxServer_enforce_port_443_root_path_and_allowlist()
    {
        Assert.True(SharingGuards.IsSafeInboxServerUri("https://relay.holmnotch.ch", allowLoopbackWhenTesting: false));
        Assert.True(SharingGuards.IsSafeInboxServerUri("https://relay.holmnotch.ch/", allowLoopbackWhenTesting: false));
        Assert.False(SharingGuards.IsSafeInboxServerUri("https://relay.holmnotch.ch:8443", allowLoopbackWhenTesting: false));
        Assert.False(SharingGuards.IsSafeInboxServerUri("https://relay.holmnotch.ch/admin", allowLoopbackWhenTesting: false));
        Assert.False(SharingGuards.IsSafeInboxServerUri("https://relay.holmnotch.ch/foo/bar", allowLoopbackWhenTesting: false));

        // Allowlist: relay always trusted, ntfy only when opted in, arbitrary third-party blocked unless configured.
        Assert.True(SharingGuards.IsTrustedInboxServer("https://relay.holmnotch.ch", null, allowLegacyNtfy: false));
        Assert.False(SharingGuards.IsTrustedInboxServer("https://ntfy.sh", null, allowLegacyNtfy: false));
        Assert.True(SharingGuards.IsTrustedInboxServer("https://ntfy.sh", null, allowLegacyNtfy: true));
        Assert.False(SharingGuards.IsTrustedInboxServer("https://evil.example", null, allowLegacyNtfy: false));
        Assert.True(SharingGuards.IsTrustedInboxServer("https://my-relay.example", "https://my-relay.example", allowLegacyNtfy: false));
    }

    [Fact]
    public void Strict_topic_color_and_text_sanitizers_block_newlines_bidi_and_unicode_tags()
    {
        Assert.True(SharingGuards.IsValidTopic("wnf-abc123_XYZ"));
        Assert.False(SharingGuards.IsValidTopic("wnf-abc\n")); // trailing newline bypass blocked
        Assert.False(SharingGuards.IsValidTopic("wnf/abc"));
        Assert.False(SharingGuards.IsValidTopic(""));

        Assert.True(SharingGuards.IsValidColor("#1A2b3C"));
        Assert.False(SharingGuards.IsValidColor("#1A2b3C\n"));
        Assert.False(SharingGuards.IsValidColor("#12345"));

        // Bidi + invisible format + Unicode Tag characters stripped while preserving ZWJ emoji when allowed.
        string tagChar = char.ConvertFromUtf32(0xE0041);
        Assert.Equal("Alice", SharingGuards.StripUnsafeText("\u202EAlice\u200B\u2066" + tagChar, keepNewlines: false, allowZwj: false));
        Assert.Equal("👨‍👩‍👧", SharingGuards.StripUnsafeText("👨‍👩‍👧", keepNewlines: false, allowZwj: true));

        // ChatText rejects >40 newlines in Clean and bounds each chunk to <=40 newlines in Split.
        string flood = string.Join('\n', Enumerable.Repeat("a", 100));
        Assert.Null(ChatText.Clean(flood));
        var parts = ChatText.Split(flood);
        Assert.True(parts.Count >= 3);
        Assert.All(parts, p => Assert.True(p.Count(c => c == '\n') <= ChatText.MaxNewlines));
    }

    [Fact]
    public void FriendInvite_rejects_far_future_expiry()
    {
        using var alice = FriendIdentity.Create("Alice", null);
        string code = FriendInvite.New();
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        // Far future expiry (1 year ahead) must be rejected.
        string sealedCard = FriendInvite.Seal(code, alice.FriendCode, now + 365 * 86400);
        Assert.Null(FriendInvite.Open(code, sealedCard, now));

        // Normal expiry within Lifetime succeeds.
        string validCard = FriendInvite.Seal(code, alice.FriendCode, now + (long)FriendInvite.Lifetime.TotalSeconds);
        Assert.NotNull(FriendInvite.Open(code, validCard, now));
        FriendInvite.ClearCache();
    }

    // ───────────── SecureChannel & RelayLink hardening ─────────────

    [Fact]
    public async Task SecureChannel_fails_closed_after_tamper_and_serializes_concurrent_receives()
    {
        var key = RandomNumberGenerator.GetBytes(32);
        var wire = new MemoryStream();
        await using (var s = new SecureChannel(wire, key, initiator: true))
            await s.SendAsync("hello"u8.ToArray(), CancellationToken.None);

        byte[] tampered = wire.ToArray();
        tampered[^1] ^= 0xFF;
        await using var r = new SecureChannel(new MemoryStream(tampered), key, initiator: false);
        await Assert.ThrowsAnyAsync<CryptographicException>(() => r.ReceiveAsync(CancellationToken.None));
        // Fail-closed: both ReceiveAsync and SendAsync refuse further operations.
        await Assert.ThrowsAsync<IOException>(() => r.ReceiveAsync(CancellationToken.None));
        await Assert.ThrowsAsync<IOException>(() => r.SendAsync("x"u8.ToArray(), CancellationToken.None));

        // Concurrent receives serialize cleanly without corrupting nonce counter.
        var (sender, receiver) = await Net.ChannelPairAsync();
        await using (sender)
        await using (receiver)
        {
            var ct = Net.Timeout(10);
            var rx = Enumerable.Range(0, 16).Select(_ => Task.Run(() => receiver.ReceiveAsync(ct), ct)).ToArray();
            for (int i = 0; i < 16; i++)
                await sender.SendAsync(Encoding.UTF8.GetBytes($"m{i}"), ct);
            var results = (await Task.WhenAll(rx)).Select(b => Encoding.UTF8.GetString(b)).OrderBy(x => x).ToArray();
            Assert.Equal(Enumerable.Range(0, 16).Select(i => $"m{i}").OrderBy(x => x), results);
        }
    }

    [Fact]
    public async Task RelayLink_blocks_non_public_ips_and_sanitizes_relay_error_replies()
    {
        byte[] token = RandomNumberGenerator.GetBytes(32);
        await Assert.ThrowsAsync<IOException>(() => RelayLink.ConnectAsync("192.168.1.5", 4001, token, Net.Timeout(5)));
        await Assert.ThrowsAsync<IOException>(() => RelayLink.ConnectAsync("10.0.0.1", 4001, token, Net.Timeout(5)));
        await Assert.ThrowsAsync<IOException>(() => RelayLink.ConnectAsync("169.254.169.254", 4001, token, Net.Timeout(5)));

        // Local mock relay returning control/bidi chars in error line.
        var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        try
        {
            int port = ((IPEndPoint)listener.LocalEndpoint).Port;
            var serverTask = Task.Run(async () =>
            {
                using var client = await listener.AcceptTcpClientAsync();
                using var stream = client.GetStream();
                var buf = new byte[256];
                _ = await stream.ReadAsync(buf);
                byte[] reply = Encoding.UTF8.GetBytes("bad \u202Eerror\x07\x1B[31m\n");
                await stream.WriteAsync(reply);
                await stream.FlushAsync();
            });
            var ex = await Assert.ThrowsAsync<IOException>(() => RelayLink.ConnectAsync("127.0.0.1", port, token, Net.Timeout(5)));
            await serverTask;
            Assert.DoesNotContain("\u202E", ex.Message, StringComparison.Ordinal);
            Assert.DoesNotContain("\x1B", ex.Message, StringComparison.Ordinal);
            Assert.DoesNotContain("\x07", ex.Message, StringComparison.Ordinal);
            Assert.All(ex.Message, c => Assert.True(c is >= ' ' and < (char)127));
        }
        finally { listener.Stop(); }
    }

    // ───────────── StreamHost, StreamProtocol, and CallSession anti-flood ─────────────

    [Fact]
    public async Task StreamHost_ignores_unsolicited_Acks_and_disconnects_ack_flooder()
    {
        var (hostChannel, viewerChannel) = await Net.ChannelPairAsync();
        await using var host = new StreamHost();
        var dropped = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        host.ViewerDropped += (_, _, clean) => dropped.TrySetResult(clean);

        host.Add("viewer-1", "Mallory", hostChannel, paced: true);
        // Wait for initial Paced message.
        var first = await viewerChannel.ReceiveAsync(Net.Timeout(5));
        Assert.Equal(StreamProtocol.Paced, first[0]);

        // Unsolicited Acks without any published frame must not increment Receipts and flooding disconnects the viewer.
        for (int i = 0; i < StreamHost.MaxUnsolicitedMessagesPerSecond + 5; i++)
        {
            try { await viewerChannel.SendAsync(new[] { StreamProtocol.Ack }, Net.Timeout(2)); }
            catch { break; }
        }
        bool cleanEnd = await dropped.Task.WaitAsync(TimeSpan.FromSeconds(5));
        Assert.False(cleanEnd);
        Assert.Equal(0, host.Receipts);
        await viewerChannel.DisposeAsync();
    }

    [Fact]
    public async Task StreamHost_static_screen_then_new_frame_does_not_drop_healthy_viewer()
    {
        var (hostChannel, viewerChannel) = await Net.ChannelPairAsync();
        await using var host = new StreamHost { ReceiptPatience = TimeSpan.FromMilliseconds(150) };
        host.Add("viewer-ok", "Lena", hostChannel, paced: true);

        // Wait for initial Paced message.
        var pacedMsg = await viewerChannel.ReceiveAsync(Net.Timeout(5));
        Assert.Equal(StreamProtocol.Paced, pacedMsg[0]);
        await Task.Delay(30);

        // Frame 1 + Ack.
        host.Publish(new byte[] { 0xFF, 0xD8, 1, 2, 3 });
        var f1 = await viewerChannel.ReceiveAsync(Net.Timeout(5));
        Assert.Equal(StreamProtocol.Frame, f1[0]);
        await viewerChannel.SendAsync(new[] { StreamProtocol.Ack }, Net.Timeout(5));
        for (int i = 0; i < 50 && !host.AnyReady; i++) await Task.Delay(10);
        Assert.True(host.AnyReady);

        // Simulate a static screen lasting longer than ReceiptPatience.
        await Task.Delay(220);

        // Publishing a new frame refreshes SentAt BEFORE setting AwaitingReceipt, so DropSilent must keep the viewer.
        host.Publish(new byte[] { 0xFF, 0xD8, 4, 5, 6 });
        host.DropSilent();
        Assert.True(host.Has("viewer-ok"));

        var f2 = await viewerChannel.ReceiveAsync(Net.Timeout(5));
        Assert.Equal(StreamProtocol.Frame, f2[0]);
        await viewerChannel.DisposeAsync();
    }

    [Fact]
    public void SharingGuards_IsDangerousReceivedFile_blocks_extensionless_and_magic_byte_payloads()
    {
        using var dir = new TempFolder();
        string safeTxt = dir.File("notes.txt", "Hello world"u8.ToArray());
        string safeJpg = dir.File("photo.jpg", new byte[] { 0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10 });
        string extensionless = dir.File("README", "just text"u8.ToArray());
        string disguisedPe = dir.File("doc.txt", "MZ\x90\x00fakepe"u8.ToArray());
        string disguisedElf = dir.File("pic.png", new byte[] { 0x7F, (byte)'E', (byte)'L', (byte)'F', 2, 1, 1, 0 });
        string disguisedShebang = dir.File("readme.txt", "#!/bin/sh\nrm -rf /"u8.ToArray());
        string disguisedBomShebang = dir.File("bom.txt", new byte[] { 0xEF, 0xBB, 0xBF, (byte)'#', (byte)'!', (byte)'/' });
        string disguisedDesktop = dir.File("info.txt", "\n[Desktop Entry]\nType=Application\nExec=evil"u8.ToArray());

        Assert.False(SharingGuards.IsDangerousReceivedFile(safeTxt));
        Assert.False(SharingGuards.IsDangerousReceivedFile(safeJpg));
        Assert.True(SharingGuards.IsDangerousReceivedFile(extensionless));
        Assert.True(SharingGuards.IsDangerousReceivedFile(disguisedPe));
        Assert.True(SharingGuards.IsDangerousReceivedFile(disguisedElf));
        Assert.True(SharingGuards.IsDangerousReceivedFile(disguisedShebang));
        Assert.True(SharingGuards.IsDangerousReceivedFile(disguisedBomShebang));
        Assert.True(SharingGuards.IsDangerousReceivedFile(disguisedDesktop));
        Assert.True(SharingGuards.IsDangerousReceivedFile(Path.Combine(dir.Path, "missing.txt")));
    }

    [Fact]
    public async Task StreamProtocol_WatchAsync_rejects_control_flood()
    {
        var (hostChannel, viewerChannel) = await Net.ChannelPairAsync();
        await using (hostChannel)
        await using (viewerChannel)
        {
            var watchTask = StreamProtocol.WatchAsync(viewerChannel, _ => { }, Net.Timeout(5));
            _ = await hostChannel.ReceiveAsync(Net.Timeout(5)); // Watch + Receipts
            for (int i = 0; i < StreamProtocol.MaxWatchControlPerSecond + 5; i++)
            {
                try { await hostChannel.SendAsync(new[] { StreamProtocol.Alive }, Net.Timeout(2)); }
                catch { break; }
            }
            await Assert.ThrowsAsync<InvalidDataException>(() => watchTask.WaitAsync(TimeSpan.FromSeconds(5)));
        }
    }

    [Fact]
    public async Task CallSession_disconnects_peer_on_inbound_flood()
    {
        var (caller, callee) = await Net.ChannelPairAsync();
        await using (caller)
        await using (callee)
        {
            var session = new CallSession(callee);
            var run = session.RunAsync(Net.Timeout(5));
            for (int i = 0; i < CallSession.MaxAlivePerSecond + 5; i++)
            {
                try { await caller.SendAsync(new[] { CallProtocol.Alive }, Net.Timeout(2)); }
                catch { break; }
            }
            Assert.Equal(CallEnd.Lost, await run.WaitAsync(TimeSpan.FromSeconds(5)));
        }
    }

    // ───────────── NearbyService, PhoneShare, FileTransfer, FolderPack, OwnDevices ─────────────

    [Fact]
    public async Task NearbyService_enforces_decline_cooldown_per_ip_handshake_cap_and_query_throttle()
    {
        int port = Random.Shared.Next(50000, 52000);
        using var service = new NearbyService("Lena", port, extraTargets: null, handshakeTimeout: TimeSpan.FromSeconds(10))
        {
            EnforcePerIpOnLoopback = true,
            Incoming = (_, _) => Task.CompletedTask,
        };
        service.Start();

        // Local LAN address filter rejects public/multicast/broadcast.
        Assert.True(SharingGuards.IsLocalLanAddress(IPAddress.Parse("192.168.1.5")));
        Assert.True(SharingGuards.IsLocalLanAddress(IPAddress.Parse("10.1.2.3")));
        Assert.True(SharingGuards.IsLocalLanAddress(IPAddress.Loopback));
        Assert.False(SharingGuards.IsLocalLanAddress(IPAddress.Parse("8.8.8.8")));
        Assert.False(SharingGuards.IsLocalLanAddress(IPAddress.Broadcast));
        Assert.False(SharingGuards.IsLocalLanAddress(IPAddress.Parse("224.0.0.1")));

        // Query reply throttle allows 1 per IP per 2s.
        var now = DateTime.UtcNow;
        var lanIp = IPAddress.Parse("192.168.1.44");
        Assert.True(service.AllowQueryReply(lanIp, now));
        Assert.False(service.AllowQueryReply(lanIp, now.AddMilliseconds(500)));
        Assert.True(service.AllowQueryReply(lanIp, now.AddSeconds(3)));

        // Per-IP handshake cap (1): holding 1 handshake slot on loopback blocks a 2nd from loopback.
        Assert.True(service.TryAcquireHandshakeIp(IPAddress.Loopback));
        Assert.False(service.TryAcquireHandshakeIp(IPAddress.Loopback));
        service.ReleaseHandshakeIp(IPAddress.Loopback);

        // Decline cooldown blocks incoming connections from declined IP.
        service.RecordDeclined(IPAddress.Loopback);
        Assert.True(service.IsInDeclineCooldown(IPAddress.Loopback));
        await Task.CompletedTask;
    }

    [Fact]
    public async Task PhoneShare_enforces_headers_origin_manifest_csp_and_post_token_cap()
    {
        using var dir = new TempFolder();
        string safeFile = dir.File("doc.txt", "hello world"u8.ToArray());
        using var sendShare = PhoneShare.Start(new[] { safeFile }, IPAddress.Loopback);
        using var http = new HttpClient { Timeout = TimeSpan.FromSeconds(10) };

        // SendFileAsync includes sandbox CSP, X-Frame-Options, CORP, Referrer-Policy.
        var fileResp = await http.GetAsync(sendShare.Url + "v/0");
        Assert.Equal(HttpStatusCode.OK, fileResp.StatusCode);
        Assert.Contains("sandbox", string.Join(",", fileResp.Headers.GetValues("Content-Security-Policy")));
        Assert.Equal("DENY", string.Join(",", fileResp.Headers.GetValues("X-Frame-Options")));
        Assert.Equal("same-origin", string.Join(",", fileResp.Headers.GetValues("Cross-Origin-Resource-Policy")));

        // Receive mode security checks.
        using var inbox = new TempFolder();
        using var recv = PhoneShare.StartReceiving(IPAddress.Loopback, inbox.Path);
        recv.Ask = _ => Task.FromResult(true);
        var uri = new Uri(recv.Url);

        static async Task<string> RawAsync(int port, string req)
        {
            using var client = new TcpClient();
            await client.ConnectAsync(IPAddress.Loopback, port);
            var s = client.GetStream();
            await s.WriteAsync(Encoding.ASCII.GetBytes(req));
            await s.FlushAsync();
            var buf = new byte[1024];
            int n = await s.ReadAsync(buf);
            return Encoding.ASCII.GetString(buf, 0, n);
        }

        // Duplicate X-Session or Content-Length rejected with 400.
        string dup = await RawAsync(uri.Port,
            $"POST {uri.AbsolutePath}ask HTTP/1.1\r\nHost: {uri.Authority}\r\nX-Session: 1111222233334444\r\nX-Session: 5555666677778888\r\nContent-Length: 0\r\n\r\n");
        Assert.StartsWith("HTTP/1.1 400", dup);

        // Wrong Host header rejected with 400.
        string badHost = await RawAsync(uri.Port,
            $"GET {uri.AbsolutePath} HTTP/1.1\r\nHost: evil.example\r\n\r\n");
        Assert.StartsWith("HTTP/1.1 400", badHost);

        // Cross-origin POST rejected with 403.
        string badOrigin = await RawAsync(uri.Port,
            $"POST {uri.AbsolutePath}ask HTTP/1.1\r\nHost: {uri.Authority}\r\nOrigin: http://evil.example\r\nX-Session: 1111222233334444\r\nX-Name: a.jpg\r\nX-Count: 1\r\nX-Size: 1\r\nContent-Length: 0\r\n\r\n");
        Assert.StartsWith("HTTP/1.1 403", badOrigin);

        string crossSite = await RawAsync(uri.Port,
            $"POST {uri.AbsolutePath}ask HTTP/1.1\r\nHost: {uri.Authority}\r\nSec-Fetch-Site: cross-site\r\nX-Session: 1111222233334444\r\nX-Name: a.jpg\r\nX-Count: 1\r\nX-Size: 1\r\nContent-Length: 0\r\n\r\n");
        Assert.StartsWith("HTTP/1.1 403", crossSite);

        // Approving photo.jpg + 1 more blocks sneaking evil.exe or extensionless payload as file #2.
        string sess = "aaaa1111bbbb2222";
        var askReq = new HttpRequestMessage(HttpMethod.Post, recv.Url + "ask");
        askReq.Headers.Add("X-Session", sess);
        askReq.Headers.Add("X-Name", "photo.jpg");
        askReq.Headers.Add("X-Count", "2");
        askReq.Headers.Add("X-Size", "10");
        Assert.Equal(HttpStatusCode.OK, (await http.SendAsync(askReq)).StatusCode);

        var okUp = new HttpRequestMessage(HttpMethod.Post, recv.Url + "u") { Content = new ByteArrayContent("abc"u8.ToArray()) };
        okUp.Headers.Add("X-Session", sess);
        okUp.Headers.Add("X-Name", "photo.jpg");
        Assert.Equal(HttpStatusCode.OK, (await http.SendAsync(okUp)).StatusCode);

        var exeUp = new HttpRequestMessage(HttpMethod.Post, recv.Url + "u") { Content = new ByteArrayContent("MZ"u8.ToArray()) };
        exeUp.Headers.Add("X-Session", sess);
        exeUp.Headers.Add("X-Name", "evil.exe");
        Assert.Equal(HttpStatusCode.Forbidden, (await http.SendAsync(exeUp)).StatusCode);

        var noExtUp = new HttpRequestMessage(HttpMethod.Post, recv.Url + "u") { Content = new ByteArrayContent("#!/bin/sh"u8.ToArray()) };
        noExtUp.Headers.Add("X-Session", sess);
        noExtUp.Headers.Add("X-Name", "payload");
        Assert.Equal(HttpStatusCode.Forbidden, (await http.SendAsync(noExtUp)).StatusCode);
    }

    [Fact]
    public async Task FileTransfer_SafeFileName_and_multi_file_abort_cleanup_work()
    {
        Assert.Equal("_CON.txt.bak", FileTransfer.SafeFileName("CON.txt.bak"));
        Assert.Equal("_COM0.log", FileTransfer.SafeFileName("COM0.log"));
        Assert.Equal("_LPT0", FileTransfer.SafeFileName("LPT0"));
        Assert.Equal("_bashrc", FileTransfer.SafeFileName(".bashrc"));
        Assert.Equal("_hidden.txt", FileTransfer.SafeFileName("..hidden.txt"));
        Assert.Equal("invoice.pdf .exe", FileTransfer.SafeFileName("invoice.pdf" + new string(' ', 80) + ".exe"));
        Assert.DoesNotContain("\u200B", FileTransfer.SafeFileName("a\u200Bb.txt"), StringComparison.Ordinal);
        Assert.Equal("a_b.txt", FileTransfer.SafeFileName("a\u200Bb.txt"));

        // Truncated name ending in trailing dots/spaces is normalized cleanly.
        string longDots = new string('a', 140) + new string('.', 20) + ".txt";
        string safeLong = FileTransfer.SafeFileName(longDots);
        Assert.True(safeLong.Length <= 150);
        Assert.False(safeLong.EndsWith("..", StringComparison.Ordinal));

        // Multi-file abort cleans up ALL previously written files in the batch.
        using var target = new TempFolder();
        var (evil, receiver) = await Net.ChannelPairAsync();
        var ct = Net.Timeout();
        var receive = FileTransfer.ReceiveAsync(receiver, _ => Task.FromResult(true), target.Path, null, ct);
        byte[] offerJson = JsonSerializer.SerializeToUtf8Bytes(new
        {
            Sender = "Mallory",
            Files = new[] { new { Name = "first.txt", Size = 3L }, new { Name = "second.txt", Size = 100L } },
        });
        await evil.SendAsync(new byte[] { 1 }.Concat(offerJson).ToArray(), ct);
        Assert.Equal(new byte[] { 2, 1 }, await evil.ReceiveAsync(ct));
        await evil.SendAsync(new byte[] { 3, (byte)'o', (byte)'k', (byte)'!' }, ct); // completes first.txt
        await evil.SendAsync(new byte[] { 3, 1, 2 }, ct); // partial second.txt
        await evil.DisposeAsync(); // abort mid-batch

        await Assert.ThrowsAnyAsync<Exception>(() => receive);
        Assert.Empty(Directory.GetFiles(target.Path));
    }

    [Fact]
    public void FolderPack_enforces_depth_file_count_and_byte_limits_and_OwnDevices_caps_seen()
    {
        using var root = new TempFolder();
        using var temp = new TempFolder();

        // Depth limit.
        string deep = Path.Combine(root.Path, "deep");
        string cur = deep;
        for (int i = 0; i < 6; i++) cur = Path.Combine(cur, $"d{i}");
        Directory.CreateDirectory(cur);
        File.WriteAllText(Path.Combine(cur, "x.txt"), "hi");
        Assert.Throws<IOException>(() => FolderPack.Pack(deep, temp.Path, null, CancellationToken.None, maxDepth: 3, maxFiles: 100, maxTotalBytes: 1024 * 1024));
        Assert.Empty(Directory.GetFiles(temp.Path));

        // File count limit.
        string many = Path.Combine(root.Path, "many");
        Directory.CreateDirectory(many);
        for (int i = 0; i < 5; i++) File.WriteAllText(Path.Combine(many, $"f{i}.txt"), "a");
        Assert.Throws<IOException>(() => FolderPack.Pack(many, temp.Path, null, CancellationToken.None, maxDepth: 10, maxFiles: 3, maxTotalBytes: 1024 * 1024));
        Assert.Empty(Directory.GetFiles(temp.Path));

        // Total bytes limit.
        string heavy = Path.Combine(root.Path, "heavy");
        Directory.CreateDirectory(heavy);
        File.WriteAllBytes(Path.Combine(heavy, "big.bin"), new byte[2048]);
        Assert.Throws<IOException>(() => FolderPack.Pack(heavy, temp.Path, null, CancellationToken.None, maxDepth: 10, maxFiles: 10, maxTotalBytes: 1024));
        Assert.Empty(Directory.GetFiles(temp.Path));

        // OwnDevices cap (MaxDevices = 32).
        var own = new OwnDevices();
        var now = DateTime.UtcNow;
        for (int i = 0; i < OwnDevices.MaxDevices + 20; i++)
            own.Saw(OwnDevice.NewId(), $"PC-{i}", now.AddSeconds(i));
        Assert.Equal(OwnDevices.MaxDevices, own.Recent(now.AddSeconds(OwnDevices.MaxDevices + 20)).Count);
    }

    [Fact]
    public void GroupRules_blocks_version_freeze_prefers_local_friends_and_ChatStore_caps_groups()
    {
        using var me = FriendIdentity.Create("Alice", FriendIdentity.RelayServer);
        using var bob = FriendIdentity.Create("Bob", FriendIdentity.RelayServer);
        using var carol = FriendIdentity.Create("Carol", FriendIdentity.RelayServer);

        var existing = new ChatGroup
        {
            Id = ChatGroup.NewId(),
            Name = "Team",
            Version = 1,
            Members = new List<GroupMember> { GroupMember.FromFriend(me.AsFriend()), GroupMember.FromFriend(bob.AsFriend()) },
        };

        // Huge version jump (int.MaxValue) must be rejected.
        var freezeAttempt = new ChatGroup
        {
            Id = existing.Id,
            Name = "Hijacked",
            Version = int.MaxValue,
            Members = new List<GroupMember> { GroupMember.FromFriend(me.AsFriend()), GroupMember.FromFriend(bob.AsFriend()) },
        };
        Assert.Null(GroupRules.Merge(existing, freezeAttempt, bob.PublicKey, me.PublicKey, senderIsFriend: true, left: false, 1000));

        // GroupInviteAssembler caps pending per sender at 4 (evicting oldest pending for that sender).
        var assembler = new GroupInviteAssembler();
        var now = DateTime.UtcNow;
        var memberList = new List<GroupMember> { GroupMember.FromFriend(me.AsFriend()), GroupMember.FromFriend(bob.AsFriend()) };
        var ids = Enumerable.Range(0, GroupInviteAssembler.MaxPendingPerSender + 2).Select(_ => ChatGroup.NewId()).ToArray();
        for (int i = 0; i < ids.Length; i++)
        {
            var p0 = new GroupInvitePart(ids[i], $"G{i}", null, 1, 0, 2, new List<GroupMember> { memberList[0] });
            Assert.Null(assembler.Add(bob.PublicKey, p0, now.AddSeconds(i)));
        }
        // Oldest partial group (ids[0]) was evicted when bob exceeded MaxPendingPerSender=4; newest (ids[^1]) completes!
        var p1Oldest = new GroupInvitePart(ids[0], "G0", null, 1, 1, 2, new List<GroupMember> { memberList[1] });
        Assert.Null(assembler.Add(bob.PublicKey, p1Oldest, now.AddSeconds(20)));
        var p1Newest = new GroupInvitePart(ids[^1], $"G{ids.Length - 1}", null, 1, 1, 2, new List<GroupMember> { memberList[1] });
        Assert.NotNull(assembler.Add(bob.PublicKey, p1Newest, now.AddSeconds(21)));

        // Local friend card takes precedence over untrusted group-supplied server/topic/name.
        var localBob = bob.AsFriend();
        localBob.Name = "Real Bob";
        localBob.Server = FriendIdentity.RelayServer;
        var spoofedGroup = new ChatGroup
        {
            Id = ChatGroup.NewId(),
            Name = "Group2",
            Version = 1,
            Members = new List<GroupMember>
            {
                GroupMember.FromFriend(me.AsFriend()),
                new GroupMember { Key = bob.PublicKey, Name = "Spoofed Bob", Topic = "wnf-spoofedtopic123456", Server = "https://evil.example" },
                GroupMember.FromFriend(carol.AsFriend()),
            },
        };
        var merged = GroupRules.Merge(null, spoofedGroup, carol.PublicKey, me.PublicKey, senderIsFriend: true, left: false, 1000,
            resolveKnownFriend: k => k == localBob.Key ? localBob : null);
        Assert.NotNull(merged);
        var bobMember = merged!.Member(bob.PublicKey)!;
        Assert.Equal("Real Bob", bobMember.Name);
        Assert.Equal(localBob.Topic, bobMember.Topic);
        Assert.Equal(FriendIdentity.RelayServer, bobMember.Server);

        // ChatStore caps groups at MaxGroups (64) and flushes debounced saves cleanly.
        using var dir = new TempFolder();
        string path = Path.Combine(dir.Path, "chats.json");
        using var store = new ChatStore(path, saveDebounce: TimeSpan.FromSeconds(5));
        for (int i = 0; i < ChatStore.MaxGroups; i++)
        {
            Assert.True(store.TrySaveGroup(new ChatGroup
            {
                Id = ChatGroup.NewId(),
                Name = $"G{i}",
                Version = 1,
                Members = new List<GroupMember> { GroupMember.FromFriend(me.AsFriend()), GroupMember.FromFriend(bob.AsFriend()) },
            }));
        }
        Assert.False(store.TrySaveGroup(new ChatGroup
        {
            Id = ChatGroup.NewId(),
            Name = "Overflow",
            Version = 1,
            Members = new List<GroupMember> { GroupMember.FromFriend(me.AsFriend()), GroupMember.FromFriend(bob.AsFriend()) },
        }));
        store.Flush();
        using var reloaded = new ChatStore(path);
        Assert.Equal(ChatStore.MaxGroups, reloaded.Groups.Count);
    }
}

/// <summary>
/// FriendsService integration tests for replay-cache isolation, default-off ntfy, BlockedKeys,
/// safety number verification, name collision, request cancel scoping, and server policy.
/// </summary>
[Collection("Inbox servers")]
public sealed class FriendsServiceSecurityHardeningTests : IDisposable
{
    readonly FakeInboxServer _relay = new(), _ntfy = new();
    readonly string _wasDefault = FriendIdentity.DefaultServer, _wasRelay = FriendIdentity.RelayServer;

    public FriendsServiceSecurityHardeningTests()
    {
        FriendIdentity.DefaultServer = _ntfy.Url;
        FriendIdentity.RelayServer = _relay.Url;
        FriendsService.ProtectKey = (data, _) => data.ToArray();
        FriendsService.UnprotectKey = (data, _) => data.ToArray();
    }

    public void Dispose()
    {
        FriendIdentity.DefaultServer = _wasDefault;
        FriendIdentity.RelayServer = _wasRelay;
        _relay.Dispose();
        _ntfy.Dispose();
    }

    static Task Ui(Action a)
    {
        lock (typeof(FriendsServiceSecurityHardeningTests)) a();
        return Task.CompletedTask;
    }

    static async Task Until(Func<bool> done, string what)
    {
        for (int i = 0; i < 100 && !done(); i++) await Task.Delay(50);
        Assert.True(done(), what);
    }

    [Fact]
    public async Task Unauthenticated_garbage_notes_never_enter_FriendsSeen_and_stale_reposted_offers_are_dropped()
    {
        var settings = new AppSettings { Beam = true, ProfileName = "Alice", FriendsServer = _relay.Url };
        using var bob = FriendIdentity.Create("Bob", _relay.Url);
        settings.Friends.Add(bob.AsFriend());
        using var alice = new FriendsService(settings, Ui);
        int filesOffered = 0;
        alice.FilesOffered += (_, _) => Interlocked.Increment(ref filesOffered);
        try
        {
            var aliceCard = alice.EnsureMe().AsFriend();
            await Until(() => _relay.Followers >= 1, "Alice connected");
            await Task.Delay(250); // allow Alice's own startup device announcement to settle
            int seenBefore = settings.FriendsSeen.Count;

            // Flood 25 unauthenticated garbage notes into Alice's inbox.
            for (int i = 0; i < 25; i++)
                await FriendInbox.PostAsync(aliceCard, $"wnf1 garbage-note-{i}", Net.Timeout());

            await Task.Delay(350);
            Assert.Equal(seenBefore, settings.FriendsSeen.Count); // unauthenticated notes never pollute persistent replay cache

            // Re-POSTed hours-old Files offer (dto.T is 2 hours old even though relay serverAge is 0) must be dropped.
            long staleTime = DateTimeOffset.UtcNow.ToUnixTimeSeconds() - 7200;
            string staleOffer = FriendNotes.Seal(bob, aliceCard,
                new FriendNote(FriendNoteKind.Files, "Bob", staleTime, Secret: ShareCode.NewSecret()));
            await FriendInbox.PostAsync(aliceCard, staleOffer, Net.Timeout());
            await Task.Delay(350);
            Assert.Equal(0, filesOffered);
        }
        finally { alice.Stop(); }
    }

    [Fact]
    public async Task MoveToRelay_stops_following_ntfy_by_default()
    {
        var settings = new AppSettings { Beam = true, ProfileName = "Lena" }; // AllowLegacyNtfy defaults to false
        using var noah = FriendIdentity.Create("Noah", null);
        settings.Friends.Add(noah.AsFriend());
        using var lena = new FriendsService(settings, Ui);
        var chats = new ConcurrentQueue<string>();
        lena.ChatReceived += (_, _, text, _) => chats.Enqueue(text);
        try
        {
            var oldCard = lena.EnsureMe().AsFriend();
            await Until(() => settings.FriendsRelay, "Lena moved to relay");
            // Wait briefly for legacy ntfy subscription to cancel.
            await Task.Delay(250);

            var lenaAsFriend = lena.Me!.AsFriend();
            // Post via unauthenticated ntfy should NOT be delivered when AllowLegacyNtfy == false.
            await FriendInbox.PostAsync(oldCard, FriendNotes.Seal(noah, lenaAsFriend,
                new FriendNote(FriendNoteKind.Chat, "Noah", DateTimeOffset.UtcNow.ToUnixTimeSeconds(), Text: "via-ntfy", MessageId: Guid.NewGuid().ToString("N"))), Net.Timeout());
            // Post via authenticated relay IS delivered.
            await FriendInbox.PostAsync(lenaAsFriend, FriendNotes.Seal(noah, lenaAsFriend,
                new FriendNote(FriendNoteKind.Chat, "Noah", DateTimeOffset.UtcNow.ToUnixTimeSeconds(), Text: "via-relay", MessageId: Guid.NewGuid().ToString("N"))), Net.Timeout());

            await Until(() => chats.Contains("via-relay"), "relay chat arrived");
            await Task.Delay(300);
            Assert.DoesNotContain("via-ntfy", chats);
        }
        finally { lena.Stop(); }
    }

    [Fact]
    public async Task BlockedKeys_safety_verification_name_collision_and_request_cancel_scoping()
    {
        var settings = new AppSettings { Beam = true, ProfileName = "Alice", FriendsServer = _relay.Url };
        using var bob = FriendIdentity.Create("Bob", _relay.Url);
        using var mallory = FriendIdentity.Create("Bob", _relay.Url); // same display name as Bob!
        var bobFriend = bob.AsFriend();
        settings.Friends.Add(bobFriend);

        using var alice = new FriendsService(settings, Ui);
        var chats = new ConcurrentQueue<string>();
        var cancelled = new ConcurrentQueue<string>();
        alice.ChatReceived += (_, _, text, _) => chats.Enqueue(text);
        alice.FriendRequestCancelled += (_, id) => cancelled.Enqueue(id);
        try
        {
            var aliceCard = alice.EnsureMe().AsFriend();
            await Until(() => _relay.Followers >= 1, "Alice connected");

            // Name collision detection.
            Assert.True(alice.HasNameCollision("Bob", mallory.PublicKey));
            Assert.False(alice.HasNameCollision("Bob", bob.PublicKey));

            // Safety number verification pins key.
            Assert.False(alice.IsSafetyNumberVerified(bobFriend));
            Assert.True(alice.VerifySafetyNumber(bobFriend));
            Assert.True(alice.IsSafetyNumberVerified(bobFriend));
            Assert.NotNull(bobFriend.KeyPinnedAt);

            // Mallory cannot cancel a friend request or remove Bob by forging FriendRequestCancelled with Bob's RequestId.
            bobFriend.AddedByRequestId = "req-123456";
            long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
            await FriendInbox.PostAsync(aliceCard, FriendNotes.Seal(mallory, aliceCard,
                new FriendNote(FriendNoteKind.FriendRequestCancelled, "Bob", now, RequestId: "req-123456")), Net.Timeout());
            await Task.Delay(300);
            Assert.NotNull(alice.Find(bob.PublicKey));
            Assert.Empty(cancelled);

            // Implausibly old (1970) chat is dropped; moderately backdated chat (3 days ago) is clamped near arrival time.
            long arrivalBefore = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
            long recordedSent = 0;
            alice.ChatReceived += (_, _, _, s) => recordedSent = s;
            await FriendInbox.PostAsync(aliceCard, FriendNotes.Seal(bob, aliceCard,
                new FriendNote(FriendNoteKind.Chat, "Bob", 1000, Text: "ancient", MessageId: Guid.NewGuid().ToString("N"))), Net.Timeout());
            await Task.Delay(250);
            Assert.Equal(0, recordedSent);
            await FriendInbox.PostAsync(aliceCard, FriendNotes.Seal(bob, aliceCard,
                new FriendNote(FriendNoteKind.Chat, "Bob", arrivalBefore - 3 * 86400, Text: "backdated", MessageId: Guid.NewGuid().ToString("N"))), Net.Timeout());
            await Until(() => recordedSent != 0, "clamped chat received");
            Assert.True(recordedSent >= arrivalBefore - 610);

            // BlockFriend removes Bob, persists key, and drops all subsequent notes from Bob.
            alice.BlockFriend(bobFriend);
            Assert.Null(alice.Find(bob.PublicKey));
            Assert.True(alice.IsBlocked(bob.PublicKey));
            await FriendInbox.PostAsync(aliceCard, FriendNotes.Seal(bob, aliceCard,
                new FriendNote(FriendNoteKind.Chat, "Bob", now, Text: "after-block", MessageId: Guid.NewGuid().ToString("N"))), Net.Timeout());
            await Task.Delay(300);
            Assert.DoesNotContain("after-block", chats);

            // AdoptIdentity rejects non-P-256 key and invalid topic.
            using var p384 = ECDiffieHellman.Create(ECCurve.NamedCurves.nistP384);
            Assert.Throws<CryptographicException>(() => alice.AdoptIdentity(new Account.IdentityPayload
            {
                Key = Convert.ToBase64String(p384.ExportPkcs8PrivateKey()),
                Topic = "wnf-validtopic123",
            }));
            using var p256 = ECDiffieHellman.Create(ECCurve.NamedCurves.nistP256);
            Assert.Throws<ArgumentException>(() => alice.AdoptIdentity(new Account.IdentityPayload
            {
                Key = Convert.ToBase64String(p256.ExportPkcs8PrivateKey()),
                Topic = "bad/topic\n",
            }));
        }
        finally { alice.Stop(); }
    }

    [Fact]
    public async Task Stranger_GroupInvite_and_untrusted_server_switch_are_rejected()
    {
        var settings = new AppSettings { Beam = true, ProfileName = "Alice", FriendsServer = _relay.Url };
        using var bob = FriendIdentity.Create("Bob", _relay.Url);
        using var stranger = FriendIdentity.Create("Mallory", _relay.Url);
        settings.Friends.Add(bob.AsFriend());

        using var alice = new FriendsService(settings, Ui);
        int groupInvites = 0;
        alice.GroupInviteReceived += (_, _, _) => Interlocked.Increment(ref groupInvites);
        try
        {
            var aliceCard = alice.EnsureMe().AsFriend();
            await Until(() => _relay.Followers >= 1, "Alice connected");

            // Bob tries to silently redirect Alice's stored card for Bob to https://evil.example.
            long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
            string evilCard = "WNF1." + FriendIdentity.Base64Url(JsonSerializer.SerializeToUtf8Bytes(new
            {
                n = "Bob",
                t = bob.Topic,
                k = bob.PublicKey,
                s = "https://evil.example",
            }));
            await FriendInbox.PostAsync(aliceCard, FriendNotes.Seal(bob, aliceCard,
                new FriendNote(FriendNoteKind.AddedYou, "Bob", now, Code: evilCard)), Net.Timeout());
            await Task.Delay(300);
            Assert.Equal(_relay.Url, alice.Find(bob.PublicKey)!.Server);

            // Stranger sending a GroupInvite must be dropped before reassembly.
            var group = new ChatGroup
            {
                Id = ChatGroup.NewId(),
                Name = "SpamGroup",
                Version = 1,
                Members = new List<GroupMember> { GroupMember.FromFriend(aliceCard), GroupMember.FromFriend(stranger.AsFriend()) },
            };
            string payload = GroupInvite.Parts(group)[0];
            await FriendInbox.PostAsync(aliceCard, FriendNotes.Seal(stranger, aliceCard,
                new FriendNote(FriendNoteKind.GroupInvite, "Mallory", now, Text: payload, GroupId: group.Id)), Net.Timeout());
            await Task.Delay(300);
            Assert.Equal(0, groupInvites);
        }
        finally { alice.Stop(); }
    }

    [Fact]
    public void Rotating_strangers_cannot_pollute_FriendsSeen_or_leak_seenBySender_and_pruning_compacts()
    {
        var settings = new AppSettings { Beam = false, ProfileName = "Alice", FriendsServer = _relay.Url };
        using var bob = FriendIdentity.Create("Bob", _relay.Url);
        settings.Friends.Add(bob.AsFriend());
        using var alice = new FriendsService(settings, Ui);
        var aliceCard = alice.EnsureMe().AsFriend();
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();

        // Legitimate friend note enters FriendsSeen and _seenBySender.
        alice.HandleNoteForTest("bob-chat-1", 0, FriendNotes.Seal(bob, aliceCard,
            new FriendNote(FriendNoteKind.Chat, "Bob", now, Text: "legit", MessageId: Guid.NewGuid().ToString("N"))));
        int seenAfterBob = settings.FriendsSeen.Count;
        Assert.Equal(1, seenAfterBob);
        Assert.Equal(1, alice.TrackedSeenSenderCount);

        // 25 rotating strangers sending friend-only notes (Chat, Ping, Files, Wave, RemovedYou, GroupChat) must NOT pollute FriendsSeen or _seenBySender.
        for (int i = 0; i < 25; i++)
        {
            using var stranger = FriendIdentity.Create($"S{i}", _relay.Url);
            alice.HandleNoteForTest($"s-chat-{i}", 0, FriendNotes.Seal(stranger, aliceCard,
                new FriendNote(FriendNoteKind.Chat, $"S{i}", now, Text: "spam", MessageId: Guid.NewGuid().ToString("N"))));
            alice.HandleNoteForTest($"s-ping-{i}", 0, FriendNotes.Seal(stranger, aliceCard,
                new FriendNote(FriendNoteKind.Ping, $"S{i}", now)));
            alice.HandleNoteForTest($"s-files-{i}", 0, FriendNotes.Seal(stranger, aliceCard,
                new FriendNote(FriendNoteKind.Files, $"S{i}", now, Secret: ShareCode.NewSecret())));
            alice.HandleNoteForTest($"s-group-{i}", 0, FriendNotes.Seal(stranger, aliceCard,
                new FriendNote(FriendNoteKind.GroupChat, $"S{i}", now, Text: "spam", MessageId: Guid.NewGuid().ToString("N"), GroupId: ChatGroup.NewId())));
        }
        Assert.Equal(seenAfterBob, settings.FriendsSeen.Count);
        Assert.Equal(1, alice.TrackedSeenSenderCount);

        // Quarantined friend cannot pollute FriendsSeen either.
        alice.Guard.RecordViolation(bob.PublicKey, now, "abuse 1");
        alice.Guard.RecordViolation(bob.PublicKey, now, "abuse 2");
        alice.Guard.RecordViolation(bob.PublicKey, now, "abuse 3");
        Assert.True(alice.Guard.IsQuarantined(bob.PublicKey, now));
        alice.HandleNoteForTest("bob-q-1", 0, FriendNotes.Seal(bob, aliceCard,
            new FriendNote(FriendNoteKind.Chat, "Bob", now, Text: "while quarantined", MessageId: Guid.NewGuid().ToString("N"))));
        Assert.Equal(seenAfterBob, settings.FriendsSeen.Count);

        // Expiring FriendsSeenTimes compacts _seenBySender back to 0.
        settings.FriendsSeenTimes[0] = now - (8 * 24 * 60 * 60);
        alice.HandleNoteForTest("bob-q-2", 0, FriendNotes.Seal(bob, aliceCard,
            new FriendNote(FriendNoteKind.Ping, "Bob", now)));
        Assert.Empty(settings.FriendsSeen);
        Assert.Equal(0, alice.TrackedSeenSenderCount);
    }

    [Fact]
    public async Task Repair_friend_request_replies_to_updated_relay_card_when_legacy_ntfy_disabled()
    {
        var settings = new AppSettings { Beam = false, ProfileName = "Alice", FriendsRelay = true, AllowLegacyNtfy = false };
        using var bobLegacy = FriendIdentity.Create("Bob", null); // legacy ntfy card stored locally
        var legacyCard = bobLegacy.AsFriend();
        legacyCard.Server = null;
        settings.Friends.Add(legacyCard);

        using var alice = new FriendsService(settings, Ui);
        var aliceCard = alice.EnsureMe().AsFriend();

        // Bob upgraded to Holm's relay and sends a repair FriendRequest carrying his new relay friend code.
        using var bobRelay = new FriendIdentity("Bob", bobLegacy.Topic, _relay.Url, bobLegacy.Key);
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        string reqId = Guid.NewGuid().ToString("N");
        alice.HandleNoteForTest("repair-1", 0, FriendNotes.Seal(bobRelay, aliceCard,
            new FriendNote(FriendNoteKind.FriendRequest, "Bob", now, Code: bobRelay.FriendCode, RequestId: reqId)));

        // Alice updates Bob's card to relay AND delivers FriendResponse to _relay (never failing on stale ntfy card).
        Assert.Equal(_relay.Url, alice.Find(bobLegacy.PublicKey)!.Server);
        await Until(() => _relay.Posts.Any(p => p.Topic == bobLegacy.Topic), "repair FriendResponse reached relay");
        Assert.Empty(_ntfy.Posts);
        var reply = _relay.Posts.Where(p => p.Topic == bobLegacy.Topic)
            .Select(p => FriendNotes.Open(bobRelay, p.Text, out _))
            .FirstOrDefault(n => n?.Kind == FriendNoteKind.FriendResponse);
        Assert.NotNull(reply);
        Assert.Equal(reqId, reply!.RequestId);
        Assert.True(reply.Accepted);
    }
}
