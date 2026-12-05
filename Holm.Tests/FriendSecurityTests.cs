using System;
using System.IO;
using System.Security.Cryptography;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using WinNotch;
using WinNotch.Sharing;

namespace WinNotch.Tests;

[Collection("Inbox servers")]
public sealed class FriendSecurityTests
{
    public FriendSecurityTests()
    {
        FriendsService.ProtectKey = (data, _) => data.ToArray();
        FriendsService.UnprotectKey = (data, _) => data.ToArray();
    }

    static string Card(string key, string? server = "https://example.org")
        => "WNF1." + FriendIdentity.Base64Url(JsonSerializer.SerializeToUtf8Bytes(new
        {
            n = "Friend",
            t = "wnf-1234567890abcdefghijklmnopqrst",
            k = key,
            s = server,
        }));

    [Theory]
    [InlineData("https://@example.org")]
    [InlineData("https://example.org?")]
    [InlineData("https://example.org#")]
    [InlineData("https://router.home")]
    [InlineData("https://box.test")]
    [InlineData("https://bad.invalid")]
    [InlineData("https://foo.local")]
    [InlineData("https://foo.lan")]
    [InlineData("https://foo.internal")]
    [InlineData("http://example.org")]
    public void Unsafe_friend_inbox_urls_and_reserved_tlds_are_rejected(string server)
    {
        using var me = FriendIdentity.Create("Me", null);
        Assert.False(SecurityGuards.IsSafePublicHttpsUri(server, allowLoopbackWhenTesting: false));
        Assert.Null(FriendIdentity.ParseFriendCode(Card(me.PublicKey, server)));
    }

    [Fact]
    public async Task Add_friend_boundaries_reject_non_p256_or_unsafe_cards_before_saving_or_networking()
    {
        using var p384 = ECDiffieHellman.Create(ECCurve.NamedCurves.nistP384);
        var badCurve = new Friend
        {
            Name = "Bad curve",
            Topic = "wnf-1234567890abcdefghijklmnopqrst",
            Key = FriendIdentity.Base64Url(p384.ExportSubjectPublicKeyInfo()),
            Server = "https://example.org",
        };
        using var valid = FriendIdentity.Create("Valid", null);
        var badServer = new Friend
        {
            Name = "Bad server",
            Topic = "wnf-1234567890abcdefghijklmnopqrst",
            Key = valid.PublicKey,
            Server = "https://router.home",
        };
        var settings = new AppSettings { Beam = false };
        var service = new FriendsService(settings, _ => Task.CompletedTask);
        service.EnsureMe();

        await Assert.ThrowsAsync<ArgumentException>(() => service.RequestAddAsync(badCurve, TimeSpan.Zero, CancellationToken.None));
        await Assert.ThrowsAsync<ArgumentException>(() => service.AddAsync(badCurve, tellThem: false));
        await Assert.ThrowsAsync<ArgumentException>(() => service.RequestAddAsync(badServer, TimeSpan.Zero, CancellationToken.None));
        await Assert.ThrowsAsync<ArgumentException>(() => service.AddAsync(badServer, tellThem: false));
        Assert.Empty(service.Friends);
        Assert.Empty(service.Pending);
    }

    [Fact]
    public async Task An_inbox_post_rejects_http_and_private_destinations_before_connecting()
    {
        var friend = new Friend { Topic = "wnf-test", Server = "http://example.org" };
        await Assert.ThrowsAsync<IOException>(() => FriendInbox.PostAsync(friend, "wnf1 test", CancellationToken.None));
        friend.Server = "https://169.254.169.254";
        await Assert.ThrowsAsync<IOException>(() => FriendInbox.PostAsync(friend, "wnf1 test", CancellationToken.None));
        friend.Server = "https://router.home";
        await Assert.ThrowsAsync<IOException>(() => FriendInbox.PostAsync(friend, "wnf1 test", CancellationToken.None));
    }

    [Fact]
    public async Task Renewing_an_invite_revokes_earlier_codes()
    {
        using var relay = new FakeInboxServer();
        string wasRelay = FriendIdentity.RelayServer;
        FriendIdentity.RelayServer = relay.Url;
        try
        {
            var settings = new AppSettings { Beam = false };
            var service = new FriendsService(settings, _ => Task.CompletedTask);
            var first = await service.InviteAsync(fresh: false, Net.Timeout());
            var second = await service.InviteAsync(fresh: true, Net.Timeout());

            Assert.NotEqual(first.Code, second.Code);
            Assert.Same(second, Assert.Single(service.Invites));
            Assert.DoesNotContain(settings.FriendInvites, i => i.Code == first.Code);
        }
        finally { FriendIdentity.RelayServer = wasRelay; }
    }

    [Fact]
    public void Wrong_invite_proofs_are_throttled_per_sender_and_globally()
    {
        var limit = new FriendProofAttempts();
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        for (int i = 0; i < FriendProofAttempts.PerSender; i++) Assert.True(limit.Allow("sender", now));
        Assert.False(limit.Allow("sender", now));
        Assert.True(limit.Allow("other", now));
        Assert.True(limit.Allow("sender", now + 601));

        var global = new FriendProofAttempts();
        for (int sender = 0; sender < FriendProofAttempts.PerGlobal / FriendProofAttempts.PerSender; sender++)
            for (int i = 0; i < FriendProofAttempts.PerSender; i++) Assert.True(global.Allow($"sender-{sender}", now));
        Assert.False(global.Allow("one-too-many", now));
        Assert.True(global.Allow("after-a-minute", now + 61));
    }
}
