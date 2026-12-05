using System.Text.Json;
using WinNotch;
using WinNotch.Sharing;

namespace WinNotch.Tests;

/// <summary>Client-side rejection of HolyNotch, HolyNotch Bridge (commit a24bf32), and fork protocol markers.</summary>
public sealed class BridgeBlockTests
{
    [Theory]
    [InlineData("https://holynotch.62-83-85-236.sslip.io", true)]
    [InlineData("https://holynotch.elifox.ch", true)]
    [InlineData("https://sites.elifox.ch/holynotch", true)]
    [InlineData("https://elifox.ch", true)]
    [InlineData("https://62-83-85-236.sslip.io", true)]
    [InlineData("https://relay.holmnotch.ch", false)]
    [InlineData("https://ntfy.sh", false)]
    [InlineData(null, false)]
    public void Blocked_fork_servers_are_identified_without_affecting_holm_relay(string? server, bool blocked)
        => Assert.Equal(blocked, FriendIdentity.IsBlockedServer(server));

    [Fact]
    public void Friend_cards_pointing_to_holynotch_servers_are_rejected()
    {
        using var fork = FriendIdentity.Create("Fork User", "https://holynotch.62-83-85-236.sslip.io");
        Assert.Null(FriendIdentity.ParseFriendCode(fork.FriendCode));

        using var elifox = FriendIdentity.Create("Fork User", "https://api.elifox.ch");
        Assert.Null(FriendIdentity.ParseFriendCode(elifox.FriendCode));

        using var genuine = FriendIdentity.Create("Holm User", FriendIdentity.RelayServer);
        var parsed = FriendIdentity.ParseFriendCode(genuine.FriendCode);
        Assert.NotNull(parsed);
        Assert.Equal(FriendIdentity.RelayServer, parsed!.Server);
    }

    [Fact]
    public async Task Posting_to_a_blocked_holynotch_server_is_refused_before_connecting()
    {
        var forkFriend = new Friend
        {
            Name = "Fork",
            Topic = "wnf-aaaaaaaaaaaaaaaaaaaaaaaaaa",
            Key = "k",
            Server = "https://holynotch.62-83-85-236.sslip.io",
        };
        var ex = await Assert.ThrowsAsync<IOException>(() => FriendInbox.PostAsync(forkFriend, "wnf1 x", CancellationToken.None));
        Assert.Contains("blocked", ex.Message, StringComparison.OrdinalIgnoreCase);
    }

    [Theory]
    [InlineData("HN-7KQ2-X9XF")]
    [InlineData("HOLM-7KQ2X-9XF4M")]
    public void Holynotch_and_bridge_legacy_invite_codes_are_rejected(string code)
        => Assert.Null(FriendInvite.Find(code));

    [Fact]
    public void Holm_bridge_friend_response_with_embedded_code_is_rejected()
    {
        using var bridge = FriendIdentity.Create("Bridge", FriendIdentity.RelayServer);
        using var victim = FriendIdentity.Create("Lena", FriendIdentity.RelayServer);
        string requestId = Guid.NewGuid().ToString("N");
        // Matches HolmBridgeService.AcceptRequestAsync: sends FriendResponse ("response") carrying Code ("C").
        string bridgePayload = JsonSerializer.Serialize(new
        {
            K = "response",
            F = "Bridge",
            T = DateTimeOffset.UtcNow.ToUnixTimeSeconds(),
            C = bridge.FriendCode,
            R = requestId,
            A = true,
            J = "nonce12345678",
        });
        string sealedBridge = FriendNotes.SealRawForTests(bridge, victim.AsFriend(), bridgePayload);
        Assert.Null(FriendNotes.Open(victim, sealedBridge, out _));

        // Genuine Holm FriendResponse has no C field and opens cleanly.
        string sealedGenuine = FriendNotes.Seal(bridge, victim.AsFriend(),
            new FriendNote(FriendNoteKind.FriendResponse, "Noah", DateTimeOffset.UtcNow.ToUnixTimeSeconds(), RequestId: requestId, Accepted: true));
        var opened = FriendNotes.Open(victim, sealedGenuine, out _);
        Assert.NotNull(opened);
        Assert.Equal(FriendNoteKind.FriendResponse, opened!.Kind);
        Assert.True(opened.Accepted);
    }

    [Fact]
    public void Fork_only_note_markers_and_non_holm_client_markers_are_rejected()
    {
        using var sender = FriendIdentity.Create("Fork", FriendIdentity.RelayServer);
        using var receiver = FriendIdentity.Create("Lena", FriendIdentity.RelayServer);
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        string msgId = Guid.NewGuid().ToString("N");

        // Explicit non-Holm client marker B is rejected.
        string nonHolm = FriendNotes.SealRawForTests(sender, receiver.AsFriend(),
            JsonSerializer.Serialize(new { K = "wave", F = "Fork", T = now, B = "holynotch", J = "nonce12345678" }));
        Assert.Null(FriendNotes.Open(receiver, nonHolm, out _));

        // Fork phone device marker (Y = "phone") is rejected.
        string phoneDev = FriendNotes.SealRawForTests(sender, receiver.AsFriend(),
            JsonSerializer.Serialize(new { K = "device", F = "Phone", T = now, D = "0123456789abcdef", Y = "phone", J = "nonce12345678" }));
        Assert.Null(FriendNotes.Open(receiver, phoneDev, out _));

        // Fork group-chat field (E) is rejected.
        string groupNote = FriendNotes.SealRawForTests(sender, receiver.AsFriend(),
            JsonSerializer.Serialize(new { K = "chat", F = "Fork", T = now, M = Convert.ToBase64String("hi"u8.ToArray()), I = msgId, E = "grp1", J = "nonce12345678" }));
        Assert.Null(FriendNotes.Open(receiver, groupNote, out _));

        // Fork react with C field is rejected.
        string forkReact = FriendNotes.SealRawForTests(sender, receiver.AsFriend(),
            JsonSerializer.Serialize(new { K = "react", F = "Fork", T = now, I = msgId, C = "extra", J = "nonce12345678" }));
        Assert.Null(FriendNotes.Open(receiver, forkReact, out _));
    }

    [Fact]
    public void Genuine_holm_notes_stamp_client_marker_and_strict_mode_rejects_unmarked_notes()
    {
        using var sender = FriendIdentity.Create("Noah", FriendIdentity.RelayServer);
        using var receiver = FriendIdentity.Create("Lena", FriendIdentity.RelayServer);
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();

        string genuine = FriendNotes.Seal(sender, receiver.AsFriend(), new FriendNote(FriendNoteKind.Wave, "Noah", now));
        string legacyUnmarked = FriendNotes.SealRawForTests(sender, receiver.AsFriend(),
            JsonSerializer.Serialize(new { K = "wave", F = "OldHolm", T = now, J = "nonce12345678" }));

        // Default mode accepts both current Holm notes and unmarked older Holm notes.
        Assert.NotNull(FriendNotes.Open(receiver, genuine, out _));
        Assert.NotNull(FriendNotes.Open(receiver, legacyUnmarked, out _));

        // Strict mode accepts genuine Holm notes (stamped B = "holm") and rejects unmarked ones.
        try
        {
            FriendNotes.RequireClientMarker = true;
            Assert.NotNull(FriendNotes.Open(receiver, genuine, out _));
            Assert.Null(FriendNotes.Open(receiver, legacyUnmarked, out _));
        }
        finally
        {
            FriendNotes.RequireClientMarker = false;
        }
    }
}
