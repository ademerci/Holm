using System;
using System.Security.Cryptography;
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

    internal void HandleNoteForTest(string id, long age, string text) => Handle(id, age, text);
}
