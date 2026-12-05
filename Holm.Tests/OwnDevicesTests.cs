using System;
using System.Security.Cryptography;
using System.Text;
using WinNotch.Sharing;

namespace WinNotch.Tests;

/// <summary>Notes between the devices of one account (PCs signed in to the same account), which share one identity and inbox.</summary>
public class OwnDevicesTests
{
    static readonly DateTime T0 = new(2026, 11, 24, 12, 0, 0, DateTimeKind.Utc);
    static readonly string Pc = OwnDevice.NewId(), Laptop = OwnDevice.NewId();

    [Fact]
    public void A_device_note_sealed_for_ourselves_opens_with_its_id_and_question()
    {
        using var me = FriendIdentity.Create("Elias", null);
        string text = FriendNotes.Seal(me, me.AsFriend(), new FriendNote(FriendNoteKind.Device, "Work Laptop", 10, Device: Laptop, Query: true));
        var note = FriendNotes.Open(me, text, out string sender);
        Assert.NotNull(note);
        Assert.Equal(FriendNoteKind.Device, note!.Kind);
        Assert.Equal("Work Laptop", note.From);
        Assert.Equal(Laptop, note.Device);
        Assert.True(note.Query);
        Assert.Equal(me.PublicKey, sender); // sealed by our own identity: one of our devices
    }

    [Fact]
    public void Legacy_phone_note_is_silently_ignored()
    {
        using var me = FriendIdentity.Create("Elias", null);
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();

        string minimal = FriendNotes.SealKind(me, me.AsFriend(), "phone", "Old Phone", now);
        Assert.Null(FriendNotes.Open(me, minimal, out _));

        // Full legacy "phone" payload carrying a valid device id and status fields must still open as null without throwing.
        byte[] plain = Encoding.UTF8.GetBytes(
            $$"""{"K":"phone","F":"Old Phone","T":{{now}},"D":"{{Laptop}}","Y":"notification","V":"Lena","W":"WhatsApp · Hi","Z":0,"A":true,"I":"0|com.whatsapp|1"}""");
        byte[] sharedKey = me.Key.DeriveKeyFromHash(me.Key.PublicKey, HashAlgorithmName.SHA256, "WinNotch friends v1"u8.ToArray(), null);
        byte[] sealedNote = new byte[12 + 16 + plain.Length];
        RandomNumberGenerator.Fill(sealedNote.AsSpan(0, 12));
        using (var aes = new AesGcm(sharedKey, 16))
            aes.Encrypt(sealedNote.AsSpan(0, 12), plain, sealedNote.AsSpan(28), sealedNote.AsSpan(12, 16), Encoding.UTF8.GetBytes(me.Topic));
        string fullLegacy = FriendNotes.Prefix + me.PublicKey + " " + FriendIdentity.Base64Url(sealedNote);

        Assert.Null(FriendNotes.Open(me, fullLegacy, out _));
    }

    [Fact]
    public void A_device_note_without_a_valid_id_is_left_unopened()
    {
        using var me = FriendIdentity.Create("Elias", null);
        string text = FriendNotes.Seal(me, me.AsFriend(), new FriendNote(FriendNoteKind.Device, "Work Laptop", 10, Device: "not-an-id"));
        Assert.Null(FriendNotes.Open(me, text, out _));
    }

    [Fact]
    public void Files_for_one_device_say_which_and_from_which()
    {
        using var me = FriendIdentity.Create("Elias", null);
        var secret = ShareCode.NewSecret();
        string text = FriendNotes.Seal(me, me.AsFriend(), new FriendNote(FriendNoteKind.Files, "Work Laptop", 10, Secret: secret, Device: Laptop, ForDevice: Pc));
        var note = FriendNotes.Open(me, text, out _)!;
        Assert.Equal(FriendNoteKind.Files, note.Kind);
        Assert.Equal(secret, note.Secret);
        Assert.Equal(Laptop, note.Device);
        Assert.Equal(Pc, note.ForDevice);
    }

    [Fact]
    public void Notes_between_friends_carry_no_device()
    {
        using var me = FriendIdentity.Create("Elias", null);
        using var lena = FriendIdentity.Create("Lena", null);
        string text = FriendNotes.Seal(me, lena.AsFriend(), new FriendNote(FriendNoteKind.Files, "Elias", 10, Secret: ShareCode.NewSecret()));
        var note = FriendNotes.Open(lena, text, out _)!;
        Assert.Null(note.Device);
        Assert.Null(note.ForDevice);
    }

    [Fact]
    public void Devices_count_while_they_spoke_lately()
    {
        var devices = new OwnDevices();
        Assert.True(devices.Saw(Laptop, "Work Laptop", T0));
        Assert.False(devices.Saw(Laptop, "Work Laptop", T0.AddMinutes(1))); // nothing new to show
        Assert.True(devices.Saw(Laptop, "Studio Laptop", T0.AddMinutes(2))); // a new name is
        Assert.Single(devices.Recent(T0.AddMinutes(5)));
        Assert.Empty(devices.Recent(T0.AddMinutes(2) + OwnDevices.Fresh));
        Assert.False(devices.Saw("nope", "Work Laptop", T0));
    }

    [Fact]
    public void The_same_device_under_a_new_id_replaces_the_old_one()
    {
        // A PC after a reinstall: same name, new id. The old one would stay as a device that never answers.
        var devices = new OwnDevices();
        devices.Saw(Laptop, "Work Laptop", T0);
        devices.Saw(Pc, "Office PC", T0);
        string updated = Guid.NewGuid().ToString("N");
        Assert.True(devices.Saw(updated, "work laptop", T0.AddMinutes(1)));
        var now = devices.Recent(T0.AddMinutes(2));
        Assert.Equal(2, now.Count);
        Assert.Contains(now, d => d.Id == updated);
        Assert.DoesNotContain(now, d => d.Id == Laptop);
    }

    [Fact]
    public void Names_are_cleaned_and_a_failed_send_forgets_the_device()
    {
        var devices = new OwnDevices();
        devices.Saw(Pc, "  Office\u0007\u202EPC  ", T0);
        Assert.Equal("OfficePC", devices.Find(Pc)!.Name);
        devices.Saw(Laptop, "\u0001\u200F", T0);
        Assert.Equal("Holm", devices.Find(Laptop)!.Name);
        devices.Forget(Pc);
        Assert.Null(devices.Find(Pc));
        Assert.Equal(TimeSpan.FromMinutes(30), OwnDevices.Fresh);
    }

    [Fact]
    public void Unique_friend_fallback_matches_only_unambiguous_names()
    {
        var lena = new Friend { Name = "Lena", Key = "k1" };
        var noah1 = new Friend { Name = "Noah", Key = "k2" };
        var noah2 = new Friend { Name = "noah ", Key = "k3" };
        var friends = new[] { lena, noah1, noah2 };

        Assert.Same(lena, FriendsService.FindUniqueByName(friends, " lena "));
        Assert.Null(FriendsService.FindUniqueByName(friends, "Noah")); // ambiguous: two friends share the name
        Assert.Null(FriendsService.FindUniqueByName(friends, "Unknown"));
        Assert.Null(FriendsService.FindUniqueByName(friends, "   "));
    }

    [Fact]
    public void Own_chat_and_reaction_sync_notes_round_trip()
    {
        using var me = FriendIdentity.Create("Elias", null);
        using var friend = FriendIdentity.Create("Lena", null);
        var own = me.AsFriend();

        string msgId = Guid.NewGuid().ToString("N");
        string chatSealed = FriendNotes.Seal(me, own, new FriendNote(FriendNoteKind.Chat, "Work Laptop", 20, Code: friend.PublicKey, Text: "synced hello", MessageId: msgId, Device: Laptop));
        var chatNote = FriendNotes.Open(me, chatSealed, out string sender);
        Assert.NotNull(chatNote);
        Assert.Equal(me.PublicKey, sender);
        Assert.Equal(FriendNoteKind.Chat, chatNote!.Kind);
        Assert.Equal(friend.PublicKey, chatNote.Code);
        Assert.Equal("synced hello", chatNote.Text);
        Assert.Equal(msgId, chatNote.MessageId);
        Assert.Equal(Laptop, chatNote.Device);

        string gifUrl = "https://media.giphy.com/media/abc123/giphy.gif";
        string gifSealed = FriendNotes.Seal(me, own, new FriendNote(FriendNoteKind.Chat, "Work Laptop", 25, Code: friend.PublicKey, Text: gifUrl, MessageId: Guid.NewGuid().ToString("N"), Gif: gifUrl, Device: Laptop));
        var gifNote = FriendNotes.Open(me, gifSealed, out _);
        Assert.NotNull(gifNote);
        Assert.Equal(gifUrl, gifNote!.Gif);
        Assert.Equal(friend.PublicKey, gifNote.Code);

        string reactSealed = FriendNotes.Seal(me, own, new FriendNote(FriendNoteKind.Reaction, "Work Laptop", 30, Code: friend.PublicKey, Text: "❤️", MessageId: msgId, Device: Laptop));
        var reactNote = FriendNotes.Open(me, reactSealed, out _);
        Assert.NotNull(reactNote);
        Assert.Equal(FriendNoteKind.Reaction, reactNote!.Kind);
        Assert.Equal(friend.PublicKey, reactNote.Code);
        Assert.Equal("❤️", reactNote.Text);
        Assert.Equal(msgId, reactNote.MessageId);
        Assert.Equal(Laptop, reactNote.Device);
    }

    [Fact]
    public void A_message_and_reaction_sent_from_another_PC_sync_into_this_PCs_chat()
    {
        FriendsService.ProtectKey = (data, _) => data.ToArray();
        FriendsService.UnprotectKey = (data, _) => data.ToArray();
        using var lena = FriendIdentity.Create("Lena", null);
        using var stranger = FriendIdentity.Create("Stranger", null);
        var settings = new AppSettings { Beam = false };
        settings.Friends.Add(lena.AsFriend());
        var pc = new FriendsService(settings, a => { a(); return System.Threading.Tasks.Task.CompletedTask; });
        var me = pc.EnsureMe();

        (string Key, string Id, string Text)? syncedChat = null;
        (string Key, string Id, string? Emoji)? syncedReaction = null;
        pc.OwnChatSynced += (friend, id, text, _, _) => syncedChat = (friend.Key, id, text);
        pc.OwnReactionSynced += (friend, id, emoji) => syncedReaction = (friend.Key, id, emoji);

        string msgId = Guid.NewGuid().ToString("N");
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        string otherDevice = Laptop == pc.DeviceId ? Pc : Laptop;

        // Echo from our own DeviceId must be ignored.
        string selfEcho = FriendNotes.Seal(me, me.AsFriend(), new FriendNote(FriendNoteKind.Chat, "This PC", now, Code: lena.PublicKey, Text: "self", MessageId: msgId, Device: pc.DeviceId));
        pc.HandleNoteForTest("self-echo", 0, selfEcho);
        Assert.Null(syncedChat);

        // Echo for someone not in our friends list must be ignored.
        string unknownEcho = FriendNotes.Seal(me, me.AsFriend(), new FriendNote(FriendNoteKind.Chat, "Work Laptop", now, Code: stranger.PublicKey, Text: "unknown", MessageId: msgId, Device: otherDevice));
        pc.HandleNoteForTest("unknown-echo", 0, unknownEcho);
        Assert.Null(syncedChat);

        // Echo from our other PC syncs the chat and reaction.
        string chatEcho = FriendNotes.Seal(me, me.AsFriend(), new FriendNote(FriendNoteKind.Chat, "Work Laptop", now, Code: lena.PublicKey, Text: "from my laptop", MessageId: msgId, Device: otherDevice));
        pc.HandleNoteForTest("laptop-chat", 0, chatEcho);
        Assert.Equal((lena.PublicKey, msgId, "from my laptop"), syncedChat);

        string reactEcho = FriendNotes.Seal(me, me.AsFriend(), new FriendNote(FriendNoteKind.Reaction, "Work Laptop", now, Code: lena.PublicKey, Text: "🔥", MessageId: msgId, Device: otherDevice));
        pc.HandleNoteForTest("laptop-react", 0, reactEcho);
        Assert.Equal((lena.PublicKey, msgId, "🔥"), syncedReaction);
    }
}
