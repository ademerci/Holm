using System.Text;
using WinNotch;
using WinNotch.Sharing;

namespace WinNotch.Tests;

public class ChatTests
{
    static string Id() => Guid.NewGuid().ToString("N");

    [Theory]
    [InlineData('"')]   // JSON doubles quotes and backslashes
    [InlineData('\\')]
    [InlineData('x')]
    public void The_largest_message_still_fits_one_inbox_message(char fill)
    {
        using var me = FriendIdentity.Create("Noah", null);
        using var lena = FriendIdentity.Create("Lena", null);
        string text = new string(fill, ChatText.MaxBytes);
        string id = Id();

        string sealedNote = FriendNotes.Seal(me, lena.AsFriend(), new FriendNote(FriendNoteKind.Chat, "Noah", 5, Text: text, MessageId: id));

        Assert.True(sealedNote.Length < 4096, $"{sealedNote.Length} characters");
        var note = FriendNotes.Open(lena, sealedNote, out _);
        Assert.Equal(FriendNoteKind.Chat, note!.Kind);
        Assert.Equal(text, note.Text);
        Assert.Equal(id, note.MessageId);
    }

    [Fact]
    public void Emoji_and_line_breaks_arrive_as_typed()
    {
        using var me = FriendIdentity.Create("Noah", null);
        using var lena = FriendIdentity.Create("Lena", null);
        string text = string.Concat(Enumerable.Repeat("🎉", ChatText.MaxBytes / 4 - 3)) + "\nsee you"; // 988 + 8 bytes
        var note = FriendNotes.Open(lena, FriendNotes.Seal(me, lena.AsFriend(), new FriendNote(FriendNoteKind.Chat, "Noah", 5, Text: text, MessageId: Id())), out _);
        Assert.Equal(text, note!.Text);
    }

    [Fact]
    public void A_note_with_a_bad_id_or_too_much_text_is_left_unopened()
    {
        using var me = FriendIdentity.Create("Noah", null);
        using var lena = FriendIdentity.Create("Lena", null);
        Assert.Null(FriendNotes.Open(lena, FriendNotes.Seal(me, lena.AsFriend(), new FriendNote(FriendNoteKind.Chat, "Noah", 5, Text: "hi", MessageId: "nope")), out _));
        Assert.Null(FriendNotes.Open(lena, FriendNotes.Seal(me, lena.AsFriend(), new FriendNote(FriendNoteKind.Chat, "Noah", 5, Text: "  ", MessageId: Id())), out _));
    }

    [Fact]
    public void Control_characters_go_but_line_breaks_stay()
    {
        Assert.Equal("a\nb c", ChatText.Clean("a\r\nb\u0007 c"));
        Assert.Null(ChatText.Clean("\u0001\u0002"));
        Assert.Null(ChatText.Clean(new string('x', ChatText.MaxBytes + 1)));
    }

    [Fact]
    public void A_long_text_is_split_between_words_and_whole_characters()
    {
        string words = string.Join(' ', Enumerable.Repeat("holiday", 800)); // about 6400 bytes
        var parts = ChatText.Split(words);
        Assert.True(parts.Count >= 4);
        Assert.All(parts, p => Assert.True(Encoding.UTF8.GetByteCount(p) <= ChatText.MaxBytes));
        Assert.All(parts, p => Assert.DoesNotContain("holida ", p + " ")); // no word cut in half
        Assert.Equal(words.Replace(" ", ""), string.Concat(parts).Replace(" ", ""));

        string emoji = string.Concat(Enumerable.Repeat("👨‍👩‍👧", 200)); // one character of 18 bytes each
        var emojiParts = ChatText.Split(emoji);
        Assert.Equal(emoji, string.Concat(emojiParts));
        Assert.All(emojiParts, p => Assert.Equal(0, p.Length % "👨‍👩‍👧".Length));
    }

    [Fact]
    public void The_store_keeps_order_drops_repeats_and_counts_unread()
    {
        var store = new ChatStore(null);
        Assert.True(store.Add("k", new FriendMessage { Id = "b", Text = "second", Sent = 20 }, unread: true));
        Assert.True(store.Add("k", new FriendMessage { Id = "a", Text = "first", Sent = 10 }, unread: true)); // came late
        Assert.False(store.Add("k", new FriendMessage { Id = "a", Text = "first", Sent = 10 }, unread: true)); // the same note again
        Assert.Equal(new[] { "first", "second" }, store.With("k").Select(m => m.Text));
        Assert.Equal(2, store.Unread("k"));
        Assert.Equal(2, store.UnreadTotal);
        store.MarkRead("k");
        Assert.Equal(0, store.UnreadTotal);
        store.Forget("k");
        Assert.Empty(store.With("k"));
    }

    [Fact]
    public void The_store_keeps_the_last_messages_only()
    {
        var store = new ChatStore(null);
        for (int i = 0; i < ChatStore.Keep + 20; i++) store.Add("k", new FriendMessage { Id = i.ToString(), Text = i.ToString(), Sent = i }, unread: false);
        Assert.Equal(ChatStore.Keep, store.With("k").Count);
        Assert.Equal("20", store.With("k")[0].Text);
    }

    [Fact]
    public void A_message_from_a_slow_clock_is_kept_when_the_history_is_full()
    {
        var store = new ChatStore(null);
        for (int i = 0; i < ChatStore.Keep; i++) store.Add("k", new FriendMessage { Id = i.ToString(), Text = i.ToString(), Sent = 1000 + i }, unread: false);
        Assert.True(store.Add("k", new FriendMessage { Id = "old", Text = "old clock", Sent = 5 }, unread: true));
        Assert.Equal(ChatStore.Keep, store.With("k").Count);
        Assert.Contains(store.With("k"), m => m.Id == "old");
    }

    [Fact]
    public void Messages_of_the_same_second_keep_their_order()
    {
        var store = new ChatStore(null);
        for (int i = 0; i < 40; i++) store.Add("k", new FriendMessage { Id = "p" + i, Text = i.ToString(), Sent = 50 }, unread: false);
        store.Add("k", new FriendMessage { Id = "late", Text = "late", Sent = 10 }, unread: false);
        Assert.Equal(new[] { "late" }.Concat(Enumerable.Range(0, 40).Select(i => i.ToString())), store.With("k").Select(m => m.Text));
    }

    [Fact]
    public void Splitting_ends_on_one_character_longer_than_a_message()
    {
        string monster = "a" + new string('́', 2000); // one letter under 2000 accents: one text element, 4001 bytes
        var parts = ChatText.Split(monster);
        Assert.True(parts.Count > 1);
        Assert.All(parts, p => Assert.True(System.Text.Encoding.UTF8.GetByteCount(p) <= ChatText.MaxBytes));
    }

    [Fact]
    public void The_history_survives_a_restart()
    {
        string path = Path.Combine(Path.GetTempPath(), "holm-chat-test-" + Guid.NewGuid().ToString("N") + ".json");
        try
        {
            var store = new ChatStore(path);
            store.Add("k", new FriendMessage { Id = "1", Mine = true, Text = "hi 👋", Sent = 1, State = ChatState.Sending }, unread: false);
            store.SetState("k", "1", ChatState.Failed);
            store.Add("k", new FriendMessage { Id = "2", Text = "hey", Sent = 2, State = ChatState.Received }, unread: true);

            var again = new ChatStore(path);
            Assert.Equal(new[] { "hi 👋", "hey" }, again.With("k").Select(m => m.Text));
            Assert.Equal(ChatState.Failed, again.With("k")[0].State);
            Assert.Equal(1, again.Unread("k"));
        }
        finally { File.Delete(path); }
    }

    [Fact]
    public void A_damaged_history_file_starts_empty()
    {
        string path = Path.Combine(Path.GetTempPath(), "holm-chat-test-" + Guid.NewGuid().ToString("N") + ".json");
        try
        {
            File.WriteAllText(path, "{ not json");
            Assert.Empty(new ChatStore(path).With("k"));
        }
        finally { File.Delete(path); }
    }

    [Fact]
    public void Safety_numbers_are_60_digits_and_symmetric()
    {
        using var alice = FriendIdentity.Create("Alice", null);
        using var bob = FriendIdentity.Create("Bob", null);
        using var carol = FriendIdentity.Create("Carol", null);

        string ab = ChatCrypto.SafetyNumber(alice.PublicKey, bob.PublicKey);
        string ba = ChatCrypto.SafetyNumber(bob.PublicKey, alice.PublicKey);
        string ac = ChatCrypto.SafetyNumber(alice.PublicKey, carol.PublicKey);

        Assert.Equal(ab, ba);
        Assert.NotEqual(ab, ac);
        Assert.Matches(@"^\d{5}( \d{5}){5}\n\d{5}( \d{5}){5}$", ab);

        string groupId = Id();
        string g1 = ChatCrypto.GroupSafetyNumber(groupId, new[] { alice.PublicKey, bob.PublicKey, carol.PublicKey });
        string g2 = ChatCrypto.GroupSafetyNumber(groupId, new[] { carol.PublicKey, alice.PublicKey, bob.PublicKey, alice.PublicKey });
        string g3 = ChatCrypto.GroupSafetyNumber(groupId, new[] { alice.PublicKey, bob.PublicKey });
        Assert.Equal(g1, g2);
        Assert.NotEqual(g1, g3);
        Assert.Matches(@"^\d{5}( \d{5}){5}\n\d{5}( \d{5}){5}$", g1);
    }

    [Fact]
    public void Chat_store_encrypts_at_rest_and_migrates_plaintext()
    {
        string path = Path.Combine(Path.GetTempPath(), "holm-chat-enc-" + Guid.NewGuid().ToString("N") + ".json");
        try
        {
            using var id = FriendIdentity.Create("Elias", null);
            byte[] key = ChatCrypto.DeriveStorageKey(id);

            // Legacy plaintext file migrates to encrypted format as soon as an identity key is provided.
            var legacy = new ChatStore(path);
            legacy.Add("k", new FriendMessage { Id = "1", Mine = true, Text = "secret message", Sent = 10, State = ChatState.Sent }, unread: false);
            Assert.Contains("secret message", File.ReadAllText(path));

            var migrated = new ChatStore(path, () => key);
            Assert.True(migrated.IsEncryptedAtRest);
            string encryptedOnDisk = File.ReadAllText(path);
            Assert.StartsWith(ChatCrypto.StorageHeader, encryptedOnDisk);
            Assert.DoesNotContain("secret message", encryptedOnDisk);
            Assert.Equal("secret message", migrated.With("k")[0].Text);

            var reloaded = new ChatStore(path, () => key);
            Assert.Equal("secret message", reloaded.With("k")[0].Text);

            // Tampering with ciphertext causes decryption to fail cleanly.
            char flipped = encryptedOnDisk[^2] == 'A' ? 'B' : 'A';
            Assert.Null(ChatCrypto.DecryptStorage(key, encryptedOnDisk[..^2] + flipped + encryptedOnDisk[^1]));
        }
        finally
        {
            if (File.Exists(path)) File.Delete(path);
            if (File.Exists(path + ".corrupt")) File.Delete(path + ".corrupt");
        }
    }

    [Fact]
    public void Locked_encrypted_chat_store_protects_file_until_identity_returns()
    {
        string path = Path.Combine(Path.GetTempPath(), "holm-chat-lock-" + Guid.NewGuid().ToString("N") + ".json");
        try
        {
            using var id = FriendIdentity.Create("Noah", null);
            byte[] key = ChatCrypto.DeriveStorageKey(id);

            var initial = new ChatStore(path, () => key);
            initial.Add("k", new FriendMessage { Id = "1", Mine = true, Text = "before restart", Sent = 10, State = ChatState.Sent }, unread: false);
            string diskBefore = File.ReadAllText(path);

            // Opened before the identity key is available: must stay locked and never overwrite the encrypted file.
            byte[]? activeKey = null;
            var locked = new ChatStore(path, () => activeKey);
            Assert.True(locked.IsLocked);
            Assert.False(locked.IsEncryptedAtRest);
            Assert.Empty(locked.With("k"));
            locked.Add("k", new FriendMessage { Id = "2", Mine = false, Text = "while locked", Sent = 20, State = ChatState.Received }, unread: true);
            Assert.Equal(diskBefore, File.ReadAllText(path));

            // Identity returns: unlocks, merges in-memory messages, and saves encrypted.
            activeKey = key;
            locked.RefreshEncryption();
            Assert.False(locked.IsLocked);
            Assert.True(locked.IsEncryptedAtRest);
            Assert.Equal(new[] { "before restart", "while locked" }, locked.With("k").Select(m => m.Text));
            Assert.Equal(1, locked.Unread("k"));

            var reopened = new ChatStore(path, () => key);
            Assert.Equal(new[] { "before restart", "while locked" }, reopened.With("k").Select(m => m.Text));
        }
        finally
        {
            if (File.Exists(path)) File.Delete(path);
            if (File.Exists(path + ".corrupt")) File.Delete(path + ".corrupt");
        }
    }

    [Fact]
    public void Chat_store_reencrypts_on_identity_change_and_backs_up_undecryptable_files()
    {
        string path = Path.Combine(Path.GetTempPath(), "holm-chat-rekey-" + Guid.NewGuid().ToString("N") + ".json");
        try
        {
            using var idA = FriendIdentity.Create("Alice", null);
            using var idB = FriendIdentity.Create("Bob", null);
            byte[] keyA = ChatCrypto.DeriveStorageKey(idA);
            byte[] keyB = ChatCrypto.DeriveStorageKey(idB);

            byte[]? activeKey = keyA;
            var store = new ChatStore(path, () => activeKey);
            store.Add("k", new FriendMessage { Id = "1", Mine = true, Text = "hello", Sent = 10, State = ChatState.Sent }, unread: false);

            // Account identity adopted: re-encrypt immediately under the new key.
            activeKey = keyB;
            store.RefreshEncryption();

            var withB = new ChatStore(path, () => keyB);
            Assert.Equal("hello", Assert.Single(withB.With("k")).Text);

            // Opening with the old key backs up the undecryptable file to .corrupt and starts empty.
            var withWrongKey = new ChatStore(path, () => keyA);
            Assert.False(withWrongKey.IsLocked);
            Assert.Empty(withWrongKey.With("k"));
            Assert.True(File.Exists(path + ".corrupt"));
            Assert.NotNull(ChatCrypto.DecryptStorage(keyB, File.ReadAllText(path + ".corrupt")));
        }
        finally
        {
            if (File.Exists(path)) File.Delete(path);
            if (File.Exists(path + ".corrupt")) File.Delete(path + ".corrupt");
        }
    }

    [Fact]
    public void Group_invite_of_16_members_splits_under_4KB_and_reassembles_out_of_order()
    {
        var ids = Enumerable.Range(0, ChatGroup.MaxMembers)
            .Select(i => FriendIdentity.Create($"Member {i:00} 🎉", FriendIdentity.RelayServer))
            .ToList();
        try
        {
            var alice = ids[0];
            var bob = ids[1];
            var group = new ChatGroup
            {
                Id = ChatGroup.NewId(),
                Name = "Weekend Squad",
                Color = "#34C759",
                Version = 1,
                Members = ids.Select(id => GroupMember.FromFriend(id.AsFriend())).ToList(),
            };

            var parts = GroupInvite.Parts(group);
            Assert.True(parts.Count >= 2);
            Assert.All(parts, p => Assert.True(Encoding.UTF8.GetByteCount(p) <= GroupInvite.MaxPartBytes));

            var sealedNotes = parts
                .Select(p => FriendNotes.Seal(alice, bob.AsFriend(), new FriendNote(FriendNoteKind.GroupInvite, alice.Name, 100, Text: p, GroupId: group.Id)))
                .ToList();
            Assert.All(sealedNotes, n => Assert.True(n.Length < 4096, $"{n.Length} characters"));

            var assembler = new GroupInviteAssembler();
            var now = new DateTime(2026, 12, 1, 12, 0, 0, DateTimeKind.Utc);
            ChatGroup? assembled = null;
            // Deliver in reverse order: must stay null until the final part arrives.
            for (int i = sealedNotes.Count - 1; i >= 0; i--)
            {
                var opened = FriendNotes.Open(bob, sealedNotes[i], out string sender);
                Assert.NotNull(opened);
                Assert.Equal(alice.PublicKey, sender);
                Assert.Equal(FriendNoteKind.GroupInvite, opened!.Kind);
                var parsed = GroupInvite.ParsePart(opened.Text);
                Assert.NotNull(parsed);
                assembled = assembler.Add(sender, parsed!, now);
                if (i > 0) Assert.Null(assembled);
            }

            Assert.NotNull(assembled);
            Assert.Equal(group.Id, assembled!.Id);
            Assert.Equal("Weekend Squad", assembled.Name);
            Assert.Equal("#34C759", assembled.Color);
            Assert.Equal(ChatGroup.MaxMembers, assembled.Members.Count);
            Assert.Equal(ids.Select(x => x.PublicKey).OrderBy(k => k), assembled.Members.Select(m => m.Key).OrderBy(k => k));
        }
        finally { foreach (var id in ids) id.Dispose(); }
    }

    [Fact]
    public void Group_rules_enforce_membership_authorization_and_leave_tombstones()
    {
        using var alice = FriendIdentity.Create("Alice", null);
        using var bob = FriendIdentity.Create("Bob", null);
        using var carol = FriendIdentity.Create("Carol", null);
        using var dave = FriendIdentity.Create("Dave", null);
        using var outsider = FriendIdentity.Create("Outsider", null);

        var initial = new ChatGroup
        {
            Id = ChatGroup.NewId(),
            Name = "Crew",
            Version = 1,
            Members = new() { GroupMember.FromFriend(alice.AsFriend()), GroupMember.FromFriend(bob.AsFriend()) },
        };

        // A stranger cannot add us to a brand-new group.
        Assert.Null(GroupRules.Merge(null, initial, alice.PublicKey, bob.PublicKey, senderIsFriend: false, left: false, now: 10));

        // A friend can invite us.
        var joined = GroupRules.Merge(null, initial, alice.PublicKey, bob.PublicKey, senderIsFriend: true, left: false, now: 10);
        Assert.NotNull(joined);
        Assert.Equal(2, joined!.Members.Count);

        // Even a 1:1 friend who is NOT a member of the existing group cannot overwrite or bump its version.
        var hijack = new ChatGroup
        {
            Id = initial.Id,
            Name = "Hijacked",
            Version = 99,
            Members = new() { GroupMember.FromFriend(outsider.AsFriend()), GroupMember.FromFriend(bob.AsFriend()) },
        };
        Assert.Null(GroupRules.Merge(joined, hijack, outsider.PublicKey, bob.PublicKey, senderIsFriend: true, left: false, now: 20));

        // An existing member adds Carol -> merged cleanly.
        var withCarol = new ChatGroup
        {
            Id = initial.Id,
            Name = "Crew",
            Version = 2,
            Members = new() { GroupMember.FromFriend(alice.AsFriend()), GroupMember.FromFriend(bob.AsFriend()), GroupMember.FromFriend(carol.AsFriend()) },
        };
        var merged = GroupRules.Merge(joined, withCarol, alice.PublicKey, bob.PublicKey, senderIsFriend: true, left: false, now: 30);
        Assert.NotNull(merged);
        Assert.Equal(3, merged!.Members.Count);
        Assert.True(merged.Has(carol.PublicKey));

        // Carol leaves: a stale invite that still includes Carol must not re-add her, while a new member Dave still merges.
        Assert.True(GroupRules.Leave(merged, carol.PublicKey));
        Assert.False(merged.Has(carol.PublicKey));
        var staleWithDave = new ChatGroup
        {
            Id = initial.Id,
            Name = "Crew",
            Version = 3,
            Members = new()
            {
                GroupMember.FromFriend(alice.AsFriend()), GroupMember.FromFriend(bob.AsFriend()),
                GroupMember.FromFriend(carol.AsFriend()), GroupMember.FromFriend(dave.AsFriend()),
            },
        };
        var afterLeave = GroupRules.Merge(merged, staleWithDave, alice.PublicKey, bob.PublicKey, senderIsFriend: true, left: false, now: 40);
        Assert.NotNull(afterLeave);
        Assert.False(afterLeave!.Has(carol.PublicKey));
        Assert.True(afterLeave.Has(dave.PublicKey));

        // Once we leave, later invites do not bring us back.
        Assert.Null(GroupRules.Merge(null, staleWithDave, alice.PublicKey, bob.PublicKey, senderIsFriend: true, left: true, now: 50));
    }

    [Fact]
    public void Group_chat_gif_and_reaction_notes_round_trip_and_validate_gif_hosts()
    {
        using var alice = FriendIdentity.Create("Alice", null);
        using var bob = FriendIdentity.Create("Bob", null);
        string groupId = ChatGroup.NewId();
        string msgId = Id();

        // Full max-length group message fits in one 4 KB note.
        string maxText = new string('x', ChatText.MaxBytes);
        string sealedMax = FriendNotes.Seal(alice, bob.AsFriend(), new FriendNote(FriendNoteKind.GroupChat, "Alice", 100, Text: maxText, MessageId: msgId, GroupId: groupId));
        Assert.True(sealedMax.Length < 4096, $"{sealedMax.Length} characters");
        var openedMax = FriendNotes.Open(bob, sealedMax, out string sender);
        Assert.NotNull(openedMax);
        Assert.Equal(alice.PublicKey, sender);
        Assert.Equal(FriendNoteKind.GroupChat, openedMax!.Kind);
        Assert.Equal(maxText, openedMax.Text);
        Assert.Equal(groupId, openedMax.GroupId);

        // Trusted GIF host opens with Gif set; untrusted host drops Gif cleanly.
        string goodGif = "https://media.giphy.com/media/abc123/giphy.gif";
        var openedGoodGif = FriendNotes.Open(bob, FriendNotes.Seal(alice, bob.AsFriend(),
            new FriendNote(FriendNoteKind.GroupChat, "Alice", 101, Text: goodGif, MessageId: Id(), Gif: goodGif, GroupId: groupId)), out _);
        Assert.Equal(goodGif, openedGoodGif!.Gif);

        string evilGif = "https://evil.example/tracker.gif";
        var openedEvilGif = FriendNotes.Open(bob, FriendNotes.Seal(alice, bob.AsFriend(),
            new FriendNote(FriendNoteKind.GroupChat, "Alice", 102, Text: evilGif, MessageId: Id(), Gif: evilGif, GroupId: groupId)), out _);
        Assert.Null(openedEvilGif!.Gif);

        // Group reaction and leave notes round-trip.
        var react = FriendNotes.Open(bob, FriendNotes.Seal(alice, bob.AsFriend(),
            new FriendNote(FriendNoteKind.GroupReaction, "Alice", 103, Text: "🔥", MessageId: msgId, GroupId: groupId)), out _);
        Assert.Equal(FriendNoteKind.GroupReaction, react!.Kind);
        Assert.Equal("🔥", react.Text);

        var leave = FriendNotes.Open(bob, FriendNotes.Seal(alice, bob.AsFriend(),
            new FriendNote(FriendNoteKind.GroupLeave, "Alice", 104, GroupId: groupId)), out _);
        Assert.Equal(FriendNoteKind.GroupLeave, leave!.Kind);
        Assert.Equal(groupId, leave.GroupId);

        // ChatStore stores per-member group reactions and cleans up on leave.
        var store = new ChatStore(null);
        store.SaveGroup(new ChatGroup { Id = groupId, Name = "Team" });
        store.Add(ChatStore.GroupKey(groupId), new FriendMessage { Id = msgId, Mine = false, Text = "yo", Sent = 100, SenderKey = alice.PublicKey }, unread: true);
        Assert.True(store.SetGroupReaction(groupId, msgId, alice.PublicKey, mine: false, "🔥"));
        Assert.True(store.SetGroupReaction(groupId, msgId, bob.PublicKey, mine: true, "❤️"));
        var stored = store.Find(ChatStore.GroupKey(groupId), msgId)!;
        Assert.Equal(2, stored.GroupReactions!.Count);
        Assert.Equal("❤️", stored.MyReaction);
        Assert.True(store.SetGroupReaction(groupId, msgId, bob.PublicKey, mine: true, null));
        Assert.Null(stored.MyReaction);
        Assert.Single(stored.GroupReactions!);

        store.LeaveGroup(groupId);
        Assert.True(store.HasLeft(groupId));
        Assert.Null(store.GetGroup(groupId));
        Assert.Empty(store.With(ChatStore.GroupKey(groupId)));
    }

    [Fact]
    public void FriendsService_handles_group_notes_clamps_clock_skew_and_syncs_own_devices()
    {
        FriendsService.ProtectKey = (data, _) => data.ToArray();
        FriendsService.UnprotectKey = (data, _) => data.ToArray();
        using var alice = FriendIdentity.Create("Alice", null);
        var settings = new AppSettings { Beam = false };
        settings.Friends.Add(alice.AsFriend());
        var svc = new FriendsService(settings, a => { a(); return Task.CompletedTask; });
        var me = svc.EnsureMe();

        ChatGroup? receivedInvite = null;
        bool receivedInviteFromFriend = false;
        (string GroupId, string SenderKey, string Text, long Sent)? receivedMsg = null;
        (string GroupId, string SenderKey, string MsgId, string? Emoji)? receivedReact = null;
        (string GroupId, string MemberKey)? receivedLeave = null;
        (string GroupId, string MsgId, string Text)? ownMsg = null;
        (string GroupId, string MsgId, string? Emoji)? ownReact = null;
        string? ownLeave = null;

        svc.GroupInviteReceived += (g, _, isFriend) => { receivedInvite = g; receivedInviteFromFriend = isFriend; };
        svc.GroupChatReceived += (gId, sKey, _, _, text, sent, _) => receivedMsg = (gId, sKey, text, sent);
        svc.GroupReactionReceived += (gId, sKey, mId, emoji) => receivedReact = (gId, sKey, mId, emoji);
        svc.GroupLeaveReceived += (gId, mKey, _) => receivedLeave = (gId, mKey);
        svc.OwnGroupChatSynced += (gId, mId, text, _, _) => ownMsg = (gId, mId, text);
        svc.OwnGroupReactionSynced += (gId, mId, emoji) => ownReact = (gId, mId, emoji);
        svc.OwnGroupLeaveSynced += gId => ownLeave = gId;

        var group = new ChatGroup
        {
            Id = ChatGroup.NewId(), Name = "Design", Version = 1,
            Members = new() { GroupMember.FromFriend(alice.AsFriend()), GroupMember.FromFriend(me.AsFriend()) },
        };
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        string part = Assert.Single(GroupInvite.Parts(group));
        svc.HandleNoteForTest("inv-1", 0, FriendNotes.Seal(alice, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupInvite, "Alice", now, Text: part, GroupId: group.Id)));
        Assert.NotNull(receivedInvite);
        Assert.True(receivedInviteFromFriend);

        // A sender clock a little ahead (within the 5-minute skew notes may have) is clamped to arrival time.
        string msgId = Id();
        svc.HandleNoteForTest("msg-1", 5, FriendNotes.Seal(alice, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupChat, "Alice", now + 120, Text: "hi team", MessageId: msgId, GroupId: group.Id)));
        Assert.NotNull(receivedMsg);
        Assert.Equal("hi team", receivedMsg!.Value.Text);
        Assert.True(receivedMsg.Value.Sent <= now);

        svc.HandleNoteForTest("react-1", 0, FriendNotes.Seal(alice, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupReaction, "Alice", now, Text: "👍", MessageId: msgId, GroupId: group.Id)));
        Assert.Equal((group.Id, alice.PublicKey, msgId, "👍"), receivedReact);

        svc.HandleNoteForTest("leave-1", 0, FriendNotes.Seal(alice, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupLeave, "Alice", now, GroupId: group.Id)));
        Assert.Equal((group.Id, alice.PublicKey), receivedLeave);

        // Echoes from another PC of our own account sync group messages, reactions and leaves.
        string otherDevice = OwnDevice.NewId();
        string ownMsgId = Id();
        svc.HandleNoteForTest("own-gmsg", 0, FriendNotes.Seal(me, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupChat, "Laptop", now, Text: "from laptop", MessageId: ownMsgId, GroupId: group.Id, Device: otherDevice)));
        Assert.Equal((group.Id, ownMsgId, "from laptop"), ownMsg);

        svc.HandleNoteForTest("own-greact", 0, FriendNotes.Seal(me, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupReaction, "Laptop", now, Text: "❤️", MessageId: ownMsgId, GroupId: group.Id, Device: otherDevice)));
        Assert.Equal((group.Id, ownMsgId, "❤️"), ownReact);

        svc.HandleNoteForTest("own-gleave", 0, FriendNotes.Seal(me, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupLeave, "Laptop", now, GroupId: group.Id, Device: otherDevice)));
        Assert.Equal(group.Id, ownLeave);
    }

    [Fact]
    public void Chat_edit_checks_authorship_ignores_gifs_and_persists_edited_flag()
    {
        string path = Path.Combine(Path.GetTempPath(), "holm-chat-edit-" + Guid.NewGuid().ToString("N") + ".json");
        try
        {
            var store = new ChatStore(path);
            string groupKey = ChatStore.GroupKey(ChatGroup.NewId());

            store.Add("friendA", new FriendMessage { Id = "m1", Mine = true, Text = "helo", Sent = 10, State = ChatState.Sent }, unread: false);
            store.Add("friendA", new FriendMessage { Id = "m2", Mine = false, Text = "hi there", Sent = 11, State = ChatState.Received }, unread: true);
            store.Add("friendA", new FriendMessage { Id = "g1", Mine = true, Text = "https://media.giphy.com/media/abc/giphy.gif", Gif = "https://media.giphy.com/media/abc/giphy.gif", Sent = 12, State = ChatState.Sent }, unread: false);

            // Friend cannot edit our message, and we cannot edit the friend's message.
            Assert.False(store.Edit("friendA", "m1", "spoofed", byMe: false));
            Assert.False(store.Edit("friendA", "m2", "spoofed", byMe: true));
            // GIFs cannot be edited; identical text is a no-op.
            Assert.False(store.Edit("friendA", "g1", "not a gif", byMe: true));
            Assert.False(store.Edit("friendA", "m1", "helo", byMe: true));
            Assert.False(store.Find("friendA", "m1")!.Edited);

            // Valid 1:1 edits succeed for each author.
            Assert.True(store.Edit("friendA", "m1", "hello", byMe: true));
            Assert.True(store.Edit("friendA", "m2", "hi everyone", byMe: false));
            Assert.Equal("hello", store.Find("friendA", "m1")!.Text);
            Assert.True(store.Find("friendA", "m1")!.Edited);
            Assert.Equal("hi everyone", store.Find("friendA", "m2")!.Text);
            Assert.True(store.Find("friendA", "m2")!.Edited);

            // Group message edits require exact SenderKey match when not mine.
            store.Add(groupKey, new FriendMessage { Id = "gm1", Mine = false, Text = "orig", Sent = 20, SenderKey = "aliceKey" }, unread: true);
            store.Add(groupKey, new FriendMessage { Id = "gm2", Mine = true, Text = "mine", Sent = 21, SenderKey = "meKey" }, unread: false);
            Assert.False(store.Edit(groupKey, "gm1", "tampered", byMe: false, authorKey: "bobKey"));
            Assert.False(store.Edit(groupKey, "gm1", "tampered", byMe: false, authorKey: null));
            Assert.False(store.Edit(groupKey, "gm2", "tampered", byMe: false, authorKey: "aliceKey"));
            Assert.True(store.Edit(groupKey, "gm1", "fixed", byMe: false, authorKey: "aliceKey"));
            Assert.True(store.Edit(groupKey, "gm2", "my fix", byMe: true));

            var reloaded = new ChatStore(path);
            Assert.Equal("hello", reloaded.Find("friendA", "m1")!.Text);
            Assert.True(reloaded.Find("friendA", "m1")!.Edited);
            Assert.Equal("fixed", reloaded.Find(groupKey, "gm1")!.Text);
            Assert.True(reloaded.Find(groupKey, "gm1")!.Edited);
            Assert.Equal("my fix", reloaded.Find(groupKey, "gm2")!.Text);
            Assert.True(reloaded.Find(groupKey, "gm2")!.Edited);
        }
        finally { if (File.Exists(path)) File.Delete(path); }
    }

    [Fact]
    public void Chat_edit_and_group_edit_notes_round_trip_and_sync_across_own_PCs()
    {
        FriendsService.ProtectKey = (data, _) => data.ToArray();
        FriendsService.UnprotectKey = (data, _) => data.ToArray();
        using var alice = FriendIdentity.Create("Alice", null);
        var settings = new AppSettings { Beam = false };
        settings.Friends.Add(alice.AsFriend());
        var svc = new FriendsService(settings, a => { a(); return Task.CompletedTask; });
        var me = svc.EnsureMe();

        (string Key, string Id, string Text)? friendEdit = null;
        (string Key, string Id, string Text)? ownEdit = null;
        (string GroupId, string SenderKey, string Id, string Text)? groupEdit = null;
        (string GroupId, string Id, string Text)? ownGroupEdit = null;

        svc.ChatEditReceived += (f, id, text) => friendEdit = (f.Key, id, text);
        svc.OwnChatEditSynced += (f, id, text) => ownEdit = (f.Key, id, text);
        svc.GroupChatEditReceived += (g, s, id, text) => groupEdit = (g, s, id, text);
        svc.OwnGroupChatEditSynced += (g, id, text) => ownGroupEdit = (g, id, text);

        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        string msgId = Id(), gMsgId = Id(), groupId = ChatGroup.NewId(), otherDevice = OwnDevice.NewId();

        // Invalid ids or empty text are left unopened.
        Assert.Null(FriendNotes.Open(me, FriendNotes.Seal(alice, me.AsFriend(),
            new FriendNote(FriendNoteKind.ChatEdit, "Alice", now, Text: "ok", MessageId: "bad")), out _));
        Assert.Null(FriendNotes.Open(me, FriendNotes.Seal(alice, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupChatEdit, "Alice", now, Text: "  ", MessageId: gMsgId, GroupId: groupId)), out _));

        // 1:1 edit from Alice + own-PC echo.
        svc.HandleNoteForTest("e1", 0, FriendNotes.Seal(alice, me.AsFriend(),
            new FriendNote(FriendNoteKind.ChatEdit, "Alice", now, Text: "corrected", MessageId: msgId)));
        Assert.Equal((alice.PublicKey, msgId, "corrected"), friendEdit);

        svc.HandleNoteForTest("e2", 0, FriendNotes.Seal(me, me.AsFriend(),
            new FriendNote(FriendNoteKind.ChatEdit, "Laptop", now, Code: alice.PublicKey, Text: "my correction", MessageId: msgId, Device: otherDevice)));
        Assert.Equal((alice.PublicKey, msgId, "my correction"), ownEdit);

        // Group edit from Alice + own-PC echo.
        svc.HandleNoteForTest("e3", 0, FriendNotes.Seal(alice, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupChatEdit, "Alice", now, Text: "group fix", MessageId: gMsgId, GroupId: groupId)));
        Assert.Equal((groupId, alice.PublicKey, gMsgId, "group fix"), groupEdit);

        svc.HandleNoteForTest("e4", 0, FriendNotes.Seal(me, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupChatEdit, "Laptop", now, Text: "my group fix", MessageId: gMsgId, GroupId: groupId, Device: otherDevice)));
        Assert.Equal((groupId, gMsgId, "my group fix"), ownGroupEdit);
    }

    [Fact]
    public void Chat_and_own_sync_clamp_timestamps_to_server_arrival_and_use_live_age_for_presence()
    {
        FriendsService.ProtectKey = (data, _) => data.ToArray();
        FriendsService.UnprotectKey = (data, _) => data.ToArray();
        using var alice = FriendIdentity.Create("Alice", null);
        using var bob = FriendIdentity.Create("Bob", null);
        var aliceFriend = alice.AsFriend();
        var bobFriend = bob.AsFriend();
        var settings = new AppSettings { Beam = false };
        settings.Friends.Add(aliceFriend);
        settings.Friends.Add(bobFriend);
        var svc = new FriendsService(settings, a => { a(); return Task.CompletedTask; });
        var me = svc.EnsureMe();

        long? ownChatSent = null;
        long? ownGroupSent = null;
        long? groupSent = null;
        svc.OwnChatSynced += (_, _, _, sent, _) => ownChatSent = sent;
        svc.OwnGroupChatSynced += (_, _, _, sent, _) => ownGroupSent = sent;
        svc.GroupChatReceived += (_, _, _, _, _, sent, _) => groupSent = sent;

        string groupId = ChatGroup.NewId();
        string otherDevice = OwnDevice.NewId();

        // Own PC whose clock is 50s ahead: sent 60s ago (serverAge=60) with note.Sent = now - 10 must clamp to now - 60.
        long before = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        svc.HandleNoteForTest("own-fast-1to1", 60, FriendNotes.Seal(me, me.AsFriend(),
            new FriendNote(FriendNoteKind.Chat, "Laptop", before - 10, Code: alice.PublicKey, Text: "synced 1:1", MessageId: Id(), Device: otherDevice)));
        svc.HandleNoteForTest("own-fast-group", 60, FriendNotes.Seal(me, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupChat, "Laptop", before - 10, Text: "synced group", MessageId: Id(), GroupId: groupId, Device: otherDevice)));
        long after = DateTimeOffset.UtcNow.ToUnixTimeSeconds();

        Assert.NotNull(ownChatSent);
        Assert.InRange(ownChatSent!.Value, before - 60, after - 60);
        Assert.NotNull(ownGroupSent);
        Assert.InRange(ownGroupSent!.Value, before - 60, after - 60);

        // Negative raw server age must clamp serverAge to 0 so future sender timestamps cannot exceed now.
        before = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        svc.HandleNoteForTest("grp-neg-age", -60, FriendNotes.Seal(alice, me.AsFriend(),
            new FriendNote(FriendNoteKind.GroupChat, "Alice", before + 30, Text: "skewed", MessageId: Id(), GroupId: groupId)));
        after = DateTimeOffset.UtcNow.ToUnixTimeSeconds();

        Assert.NotNull(groupSent);
        Assert.InRange(groupSent!.Value, before, after);

        // Online presence uses liveAge: Alice's fresh note marked her online, while Bob's stale note (both ages > 30s) does not.
        Assert.True(svc.IsOnline(aliceFriend));
        svc.HandleNoteForTest("bob-stale-edit", 120, FriendNotes.Seal(bob, me.AsFriend(),
            new FriendNote(FriendNoteKind.ChatEdit, "Bob", before - 120, Text: "old edit", MessageId: Id())));
        Assert.False(svc.IsOnline(bobFriend));

        // If Bob's sender timestamp is fresh (liveAge <= 30s) even with a larger server age, liveAge marks Bob online, matching 1:1 Chat.
        svc.HandleNoteForTest("bob-live-edit", 120, FriendNotes.Seal(bob, me.AsFriend(),
            new FriendNote(FriendNoteKind.ChatEdit, "Bob", after - 5, Text: "live edit", MessageId: Id())));
        Assert.True(svc.IsOnline(bobFriend));
    }
}
