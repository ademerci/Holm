using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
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
    readonly GroupInviteAssembler _groupInvites = new();

    /// <summary>Our friend identity was created or replaced (e.g. by the Holm account).</summary>
    public event Action? IdentityChanged;

    /// <summary>Another PC of this account sent a chat message (or GIF) to this friend (UI thread).</summary>
    public event Action<Friend, string, string, long, string?>? OwnChatSynced;

    /// <summary>Another PC of this account reacted to a message in this friend's chat (UI thread).</summary>
    public event Action<Friend, string, string?>? OwnReactionSynced;

    /// <summary>A complete E2E group chat invite/update arrived: group, senderKey, senderIsFriend (UI thread).</summary>
    public event Action<ChatGroup, string, bool>? GroupInviteReceived;

    /// <summary>A group chat message or GIF arrived: groupId, senderKey, senderName, messageId, text, sent, gif (UI thread).</summary>
    public event Action<string, string, string, string, string, long, string?>? GroupChatReceived;

    /// <summary>A reaction in a group chat arrived: groupId, senderKey, messageId, emoji (UI thread).</summary>
    public event Action<string, string, string, string?>? GroupReactionReceived;

    /// <summary>A member left a group chat: groupId, memberKey, memberName (UI thread).</summary>
    public event Action<string, string, string>? GroupLeaveReceived;

    /// <summary>Another PC of this account sent a group chat message or GIF (UI thread).</summary>
    public event Action<string, string, string, long, string?>? OwnGroupChatSynced;

    /// <summary>Another PC of this account reacted to a group chat message (UI thread).</summary>
    public event Action<string, string, string?>? OwnGroupReactionSynced;

    /// <summary>Another PC of this account left a group chat (UI thread).</summary>
    public event Action<string>? OwnGroupLeaveSynced;

    /// <summary>A friend edited one of their 1:1 chat messages (UI thread).</summary>
    public event Action<Friend, string, string>? ChatEditReceived;

    /// <summary>Another PC of this account edited one of our 1:1 chat messages (UI thread).</summary>
    public event Action<Friend, string, string>? OwnChatEditSynced;

    /// <summary>A group member edited one of their group chat messages: groupId, senderKey, messageId, newText (UI thread).</summary>
    public event Action<string, string, string, string>? GroupChatEditReceived;

    /// <summary>Another PC of this account edited one of our group chat messages: groupId, messageId, newText (UI thread).</summary>
    public event Action<string, string, string>? OwnGroupChatEditSynced;

    /// <summary>Our public key, once a friend identity exists.</summary>
    public string? MyPublicKey => Me?.PublicKey;

    /// <summary>The 32-byte key for encrypting chats.json on disk, derived from our identity; null before we have one.</summary>
    public byte[]? ChatStorageKey()
    {
        if (Me is not { } me) return null;
        if (!ReferenceEquals(_storageKeyOwner, me) || _storageKey == null)
        {
            ZeroStorageKey();
            _storageKey = ChatCrypto.DeriveStorageKey(me);
            _storageKeyOwner = me;
        }
        return _storageKey;
    }

    void ZeroStorageKey()
    {
        if (_storageKey != null)
        {
            CryptographicOperations.ZeroMemory(_storageKey);
            _storageKey = null;
        }
        _storageKeyOwner = null;
    }

    /// <summary>Sends a group's member list (split into <= 4 KB notes if needed) to every other member and own PCs.</summary>
    public async Task SendGroupInviteAsync(ChatGroup group, CancellationToken ct)
    {
        var me = EnsureMe();
        string deviceId = DeviceId;
        long sent = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        var targets = GroupTargets(group, me);
        foreach (string part in GroupInvite.Parts(group))
        {
            var note = new FriendNote(FriendNoteKind.GroupInvite, me.Name, sent, Text: part, GroupId: group.Id);
            await PostToGroupMembersAsync(me, targets, note, ct).ConfigureAwait(false);
            var echo = new FriendNote(FriendNoteKind.GroupInvite, DeviceName(), sent, Text: part, GroupId: group.Id, Device: deviceId);
            _ = EchoOwnAsync(me, echo);
        }
    }

    /// <summary>Sends a pairwise-sealed group chat message or GIF to every other member and own PCs.</summary>
    public async Task SendGroupChatAsync(ChatGroup group, string messageId, string text, long sent, string? gif, CancellationToken ct)
    {
        var me = EnsureMe();
        string deviceId = DeviceId;
        var note = new FriendNote(FriendNoteKind.GroupChat, me.Name, sent, Text: gif ?? text, MessageId: messageId, Gif: gif, GroupId: group.Id);
        var targets = GroupTargets(group, me);
        await PostToGroupMembersAsync(me, targets, note, ct).ConfigureAwait(false);
        var echo = new FriendNote(FriendNoteKind.GroupChat, DeviceName(), sent, Text: gif ?? text, MessageId: messageId, Gif: gif, GroupId: group.Id, Device: deviceId);
        _ = EchoOwnAsync(me, echo);
    }

    /// <summary>Sends a reaction to a group chat message to every other member and own PCs.</summary>
    public async Task SendGroupReactionAsync(ChatGroup group, string messageId, string? emoji, CancellationToken ct)
    {
        var me = EnsureMe();
        string deviceId = DeviceId;
        long sent = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        var note = new FriendNote(FriendNoteKind.GroupReaction, me.Name, sent, Text: emoji, MessageId: messageId, GroupId: group.Id);
        var targets = GroupTargets(group, me);
        await PostToGroupMembersAsync(me, targets, note, ct).ConfigureAwait(false);
        var echo = new FriendNote(FriendNoteKind.GroupReaction, DeviceName(), sent, Text: emoji, MessageId: messageId, GroupId: group.Id, Device: deviceId);
        _ = EchoOwnAsync(me, echo);
    }

    /// <summary>Tells every other member (and our own other PCs) that we left the group.</summary>
    public async Task SendGroupLeaveAsync(ChatGroup group, CancellationToken ct)
    {
        var me = EnsureMe();
        string deviceId = DeviceId;
        long sent = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        var note = new FriendNote(FriendNoteKind.GroupLeave, me.Name, sent, GroupId: group.Id);
        var targets = GroupTargets(group, me);
        if (targets.Count > 0)
            try { await PostToGroupMembersAsync(me, targets, note, ct).ConfigureAwait(false); }
            catch (Exception ex) when (ex is IOException or OperationCanceledException) { Diag.Log("Group leave delivery failed: " + ex.Message); }
        var echo = new FriendNote(FriendNoteKind.GroupLeave, DeviceName(), sent, GroupId: group.Id, Device: deviceId);
        _ = EchoOwnAsync(me, echo);
    }

    /// <summary>Sends an edit for a previously sent 1:1 chat message and echoes it to own PCs.</summary>
    public async Task SendChatEditAsync(Friend to, string messageId, string newText, CancellationToken ct)
    {
        var me = EnsureMe();
        string deviceId = DeviceId;
        long sent = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        var note = new FriendNote(FriendNoteKind.ChatEdit, me.Name, sent, Text: newText, MessageId: messageId);
        await PostToFriendAsync(to, FriendNotes.Seal(me, to, note), ct).ConfigureAwait(false);
        if (to.Key != me.PublicKey)
            _ = EchoOwnAsync(me, new FriendNote(FriendNoteKind.ChatEdit, DeviceName(), sent, Code: to.Key, Text: newText, MessageId: messageId, Device: deviceId));
    }

    /// <summary>Sends an edit for a previously sent group chat message to every member and echoes it to own PCs.</summary>
    public async Task SendGroupChatEditAsync(ChatGroup group, string messageId, string newText, CancellationToken ct)
    {
        var me = EnsureMe();
        string deviceId = DeviceId;
        long sent = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        var note = new FriendNote(FriendNoteKind.GroupChatEdit, me.Name, sent, Text: newText, MessageId: messageId, GroupId: group.Id);
        var targets = GroupTargets(group, me);
        await PostToGroupMembersAsync(me, targets, note, ct).ConfigureAwait(false);
        var echo = new FriendNote(FriendNoteKind.GroupChatEdit, DeviceName(), sent, Text: newText, MessageId: messageId, GroupId: group.Id, Device: deviceId);
        _ = EchoOwnAsync(me, echo);
    }

    List<Friend> GroupTargets(ChatGroup group, FriendIdentity me)
        => group.Members
            .Where(m => m.Key != me.PublicKey && m.IsValid())
            .Select(m => Find(m.Key) ?? m.ToFriend())
            .Where(f => IsTrustedTargetServer(f.Server))
            .ToList();

    async Task PostToGroupMembersAsync(FriendIdentity me, IReadOnlyList<Friend> targets, FriendNote note, CancellationToken ct)
    {
        if (targets.Count == 0) return;
        Exception? lastError = null;
        int succeeded = 0;
        var tasks = targets.Select(async member =>
        {
            try
            {
                await PostToFriendAsync(member, FriendNotes.Seal(me, member, note), ct).ConfigureAwait(false);
                Interlocked.Increment(ref succeeded);
            }
            catch (Exception ex) when (ex is IOException or OperationCanceledException)
            {
                Interlocked.Exchange(ref lastError, ex);
                Diag.Log($"Group note to {member.Name} failed: {ex.Message}");
            }
        });
        await Task.WhenAll(tasks).ConfigureAwait(false);
        if (succeeded == 0 && lastError != null) throw lastError;
    }

    async Task EchoOwnAsync(FriendIdentity me, FriendNote note)
    {
        try
        {
            var own = OwnCard(me, DeviceName());
            using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(20));
            await PostToFriendAsync(own, FriendNotes.Seal(me, own, note), cts.Token).ConfigureAwait(false);
        }
        catch (Exception ex) when (ex is IOException or OperationCanceledException)
        {
            Diag.Log("Own chat sync echo failed: " + ex.Message);
        }
    }

    bool HandleChatNote(FriendIdentity me, string sender, Friend? friend, FriendNote note, long liveAge, long serverAge)
    {
        long now = Now;
        switch (note.Kind)
        {
            case FriendNoteKind.GroupInvite when note.GroupId is { } invGrpId
                                                 && GroupInvite.ParsePart(note.Text) is { } part
                                                 && part.Id == invGrpId:
                // Reject group invite parts from strangers who are neither a friend nor already a member of this group.
                bool allowedInviter = friend != null || IsGroupMember?.Invoke(invGrpId, sender) == true;
                if (!allowedInviter)
                {
                    Guard.RecordViolation(sender, now, "stranger group-invite part");
                    return false;
                }
                if (!Guard.Allow(sender, PeerEventKind.GroupInvite, now, isFriend: friend != null)) return false;
                if (_groupInvites.Add(sender, part, DateTime.UtcNow) is { } invitedGroup)
                {
                    if (friend != null && liveAge <= FreshSeconds) SawOnline(friend);
                    GroupInviteReceived?.Invoke(invitedGroup, sender, friend != null);
                }
                return true;
            case FriendNoteKind.GroupChat when note.GroupId is { } grpId && note.MessageId is { } grpMsgId && note.Text is { } grpText:
                if (friend == null && IsGroupMember?.Invoke(grpId, sender) != true) return false;
                if (!Guard.Allow(sender, PeerEventKind.GroupChat, now, isFriend: friend != null)) return false;
                if (friend != null && liveAge <= FreshSeconds) SawOnline(friend);
                long arrival = now - serverAge;
                long sent = Math.Clamp(note.Sent, arrival - MaxChatBackdateSeconds, arrival);
                GroupChatReceived?.Invoke(grpId, sender, friend?.Name ?? note.From, grpMsgId, grpText, sent, note.Gif);
                return true;
            case FriendNoteKind.GroupReaction when note.GroupId is { } rGrpId && note.MessageId is { } rMsgId:
                if (friend == null && IsGroupMember?.Invoke(rGrpId, sender) != true) return false;
                if (!Guard.Allow(sender, PeerEventKind.ReactionOrEdit, now, isFriend: friend != null)) return false;
                if (friend != null && liveAge <= FreshSeconds) SawOnline(friend);
                GroupReactionReceived?.Invoke(rGrpId, sender, rMsgId, note.Text);
                return true;
            case FriendNoteKind.GroupLeave when note.GroupId is { } lGrpId:
                if (friend == null && IsGroupMember?.Invoke(lGrpId, sender) != true) return false;
                if (!Guard.Allow(sender, PeerEventKind.ReactionOrEdit, now, isFriend: friend != null)) return false;
                if (friend != null && liveAge <= FreshSeconds) SawOnline(friend);
                GroupLeaveReceived?.Invoke(lGrpId, sender, friend?.Name ?? note.From);
                return true;
            case FriendNoteKind.ChatEdit when friend != null && note.MessageId is { } editId && note.Text is { } editedBody:
                if (!Guard.Allow(sender, PeerEventKind.ReactionOrEdit, now, isFriend: true)) return false;
                if (liveAge <= FreshSeconds) SawOnline(friend);
                ChatEditReceived?.Invoke(friend, editId, editedBody);
                return true;
            case FriendNoteKind.GroupChatEdit when note.GroupId is { } egId && note.MessageId is { } egMsgId && note.Text is { } egText:
                if (friend == null && IsGroupMember?.Invoke(egId, sender) != true) return false;
                if (!Guard.Allow(sender, PeerEventKind.ReactionOrEdit, now, isFriend: friend != null)) return false;
                if (friend != null && liveAge <= FreshSeconds) SawOnline(friend);
                GroupChatEditReceived?.Invoke(egId, sender, egMsgId, egText);
                return true;
            default:
                return false;
        }
    }

    void HandleOwnChatNote(FriendIdentity me, FriendNote note, long serverAge)
    {
        switch (note.Kind)
        {
            case FriendNoteKind.Chat when note.Code is { } peerKey && Find(peerKey) is { } chatFriend
                                          && note.MessageId is { } msgId && note.Text is { } msgText:
                OwnChatSynced?.Invoke(chatFriend, msgId, msgText, Math.Min(note.Sent, Now - serverAge), note.Gif);
                break;
            case FriendNoteKind.Reaction when note.Code is { } reactKey && Find(reactKey) is { } reactFriend
                                              && note.MessageId is { } reactId:
                OwnReactionSynced?.Invoke(reactFriend, reactId, note.Text);
                break;
            case FriendNoteKind.ChatEdit when note.Code is { } editPeerKey && Find(editPeerKey) is { } editFriend
                                              && note.MessageId is { } editMsgId && note.Text is { } editText:
                OwnChatEditSynced?.Invoke(editFriend, editMsgId, editText);
                break;
            case FriendNoteKind.GroupInvite when note.GroupId is { } invGrpId
                                                 && GroupInvite.ParsePart(note.Text) is { } ownPart
                                                 && ownPart.Id == invGrpId:
                if (_groupInvites.Add(me.PublicKey, ownPart, DateTime.UtcNow) is { } syncedGroup)
                    GroupInviteReceived?.Invoke(syncedGroup, me.PublicKey, true);
                break;
            case FriendNoteKind.GroupChat when note.GroupId is { } grpId && note.MessageId is { } grpMsgId && note.Text is { } grpText:
                OwnGroupChatSynced?.Invoke(grpId, grpMsgId, grpText, Math.Min(note.Sent, Now - serverAge), note.Gif);
                break;
            case FriendNoteKind.GroupReaction when note.GroupId is { } rgId && note.MessageId is { } rgMsgId:
                OwnGroupReactionSynced?.Invoke(rgId, rgMsgId, note.Text);
                break;
            case FriendNoteKind.GroupChatEdit when note.GroupId is { } egId && note.MessageId is { } egMsgId && note.Text is { } egText:
                OwnGroupChatEditSynced?.Invoke(egId, egMsgId, egText);
                break;
            case FriendNoteKind.GroupLeave when note.GroupId is { } lgId:
                OwnGroupLeaveSynced?.Invoke(lgId);
                break;
        }
    }

    internal void HandleNoteForTest(string id, long age, string text) => Handle(id, age, text);
}
