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
}
