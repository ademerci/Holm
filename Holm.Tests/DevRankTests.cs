using System;
using WinNotch.Sharing;

namespace WinNotch.Tests;

public sealed class DevRankTests
{
    static long Now => DateTimeOffset.UtcNow.ToUnixTimeSeconds();

    [Fact]
    public void Every_listed_key_is_a_real_friend_key_and_there_is_an_admin()
    {
        Assert.Contains(DevRanks.Keys, entry => entry.Value == DevRank.Admin);
        foreach (var (key, rank) in DevRanks.Keys)
        {
            Assert.True(SecurityGuards.IsP256Spki(FriendIdentity.FromBase64Url(key)), key);
            Assert.Equal(rank, DevRanks.Of(key));
        }
    }

    [Fact]
    public void A_listed_key_gets_its_rank_from_the_note_it_sealed()
    {
        using var dev = FriendIdentity.Create("Dev", null);
        using var me = FriendIdentity.Create("Me", null);
        DevRanks.Keys[dev.PublicKey] = DevRank.Dev;
        try
        {
            string note = FriendNotes.Seal(dev, me.AsFriend(), new FriendNote(FriendNoteKind.Wave, "Dev", Now));
            Assert.NotNull(FriendNotes.Open(me, note, out string sender));
            Assert.Equal(DevRank.Dev, DevRanks.Of(sender));
        }
        finally { DevRanks.Keys.Remove(dev.PublicKey); }
    }

    [Fact]
    public void An_unlisted_key_has_no_rank()
    {
        using var someone = FriendIdentity.Create("Someone", null);
        Assert.Equal(DevRank.None, DevRanks.Of(someone.PublicKey));
        Assert.Equal(DevRank.None, DevRanks.Of(null));
        Assert.Equal(DevRank.None, DevRanks.Of(""));
    }

    [Fact]
    public void A_profile_claiming_a_rank_without_a_listed_key_gets_none()
    {
        using var faker = FriendIdentity.Create("Admin", null);
        using var me = FriendIdentity.Create("Me", null);
        var claim = new FriendProfile("Admin", "Dev · Admin", null, null);
        string note = FriendNotes.Seal(faker, me.AsFriend(), new FriendNote(FriendNoteKind.Profile, "Admin", Now, Profile: claim));

        var opened = FriendNotes.Open(me, note, out string sender);
        Assert.NotNull(opened);
        var friend = faker.AsFriend();
        friend.TakeProfile(opened!.Profile!);
        Assert.Equal("Admin", friend.Name);
        Assert.Equal(DevRank.None, DevRanks.Of(sender));
        Assert.Equal(DevRank.None, DevRanks.Of(friend.Key));

        // Putting a listed key in front of the note doesn't help: it no longer opens.
        string listed = DevRanks.Keys.First(entry => entry.Value == DevRank.Admin).Key;
        string forged = FriendNotes.Prefix + listed + note[note.IndexOf(' ', FriendNotes.Prefix.Length)..];
        Assert.Null(FriendNotes.Open(me, forged, out _));
    }
}
