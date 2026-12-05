using System;
using System.IO;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;
using WinNotch.Sharing;

namespace WinNotch;

// Chat cryptography, own-device chat sync, group chats and message edits: kept in its own partial file so changes here
// stay cleanly separated from the core friend-inbox networking in FriendsService.cs.
internal sealed partial class FriendsService
{
    FriendIdentity? _storageKeyOwner;
    byte[]? _storageKey;

    /// <summary>Our friend identity was created or replaced (e.g. by the Holm account).</summary>
    public event Action? IdentityChanged;

    /// <summary>Another PC of this account sent a chat message (or GIF) to this friend (UI thread).</summary>
    public event Action<Friend, string, string, long, string?>? OwnChatSynced;

    /// <summary>Another PC of this account reacted to a message in this friend's chat (UI thread).</summary>
    public event Action<Friend, string, string?>? OwnReactionSynced;

    /// <summary>Our public key, once a friend identity exists.</summary>
    public string? MyPublicKey => Me?.PublicKey;

    /// <summary>The 32-byte key for encrypting chats.json on disk, derived from our identity; null before we have one.</summary>
    public byte[]? ChatStorageKey()
    {
        if (Me is not { } me) return null;
        if (!ReferenceEquals(_storageKeyOwner, me) || _storageKey == null)
        {
            if (_storageKey != null) CryptographicOperations.ZeroMemory(_storageKey);
            _storageKey = ChatCrypto.DeriveStorageKey(me);
            _storageKeyOwner = me;
        }
        return _storageKey;
    }

    async Task EchoOwnAsync(FriendIdentity me, FriendNote note)
    {
        try
        {
            var own = OwnCard(me, DeviceName());
            using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(20));
            await FriendInbox.PostAsync(own, FriendNotes.Seal(me, own, note), cts.Token).ConfigureAwait(false);
        }
        catch (Exception ex) when (ex is IOException or OperationCanceledException)
        {
            Diag.Log("Own chat sync echo failed: " + ex.Message);
        }
    }

    void HandleOwnChatNote(FriendIdentity me, FriendNote note, long age)
    {
        switch (note.Kind)
        {
            case FriendNoteKind.Chat when note.Code is { } peerKey && Find(peerKey) is { } chatFriend
                                          && note.MessageId is { } msgId && note.Text is { } msgText:
                OwnChatSynced?.Invoke(chatFriend, msgId, msgText, Math.Min(note.Sent, Now - age), note.Gif);
                break;
            case FriendNoteKind.Reaction when note.Code is { } reactKey && Find(reactKey) is { } reactFriend
                                              && note.MessageId is { } reactId:
                OwnReactionSynced?.Invoke(reactFriend, reactId, note.Text);
                break;
        }
    }

    internal void HandleNoteForTest(string id, long age, string text) => Handle(id, age, text);
}
