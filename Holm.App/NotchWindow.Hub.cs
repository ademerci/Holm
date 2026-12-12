using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;
using Avalonia.Threading;
using WinNotch;
using WinNotch.Sharing;

namespace Holm.App;

/// <summary>
/// The friends pages above the settings in the Holm window (the WPF app's MainWindow.Hub.cs), adding friends with
/// invite codes (MainWindow.Invites.cs) and chat (MainWindow.Chat.cs): messages go as sealed friend notes, the
/// history stays on this computer, and a message that comes in while you're not reading it pops out with Reply.
/// </summary>
public sealed partial class NotchWindow
{
    const string FriendGlyph = "", ChatsGlyph = "";

    /// <summary>The friend or group the next page should open with (the chat with them, say).</summary>
    Friend? _hubFriend;
    ChatGroup? _hubGroup;
    SocialContext? _social;
    ChatStore _chats = null!;
    string? _lastOfferedInvite;
    (Friend Friend, string Id)? _taskGif;
    Action? _stopTaskGif;

    void InitHub()
    {
        _chats = new ChatStore(Path.Combine(Diag.Folder, "chats.json"), _friends.ChatStorageKey,
            saveDebounce: TimeSpan.FromMilliseconds(750), scheduleUi: action => Dispatcher.UIThread.Post(action));
        _friends.IsGroupMember = (groupId, key) => _chats.GetGroup(groupId)?.Has(key) == true;
        _chats.Changed += _ => Dispatcher.UIThread.Post(() => _settingsWindow?.RefreshBadges());
        _friends.IdentityChanged += () => _chats.RefreshEncryption();
        _friends.ChatReceived += OnChatReceived;
        _friends.GifReceived += OnGifReceived;
        _friends.ReactionReceived += OnReactionReceived;
        _friends.OwnChatSynced += OnOwnChatSynced;
        _friends.OwnReactionSynced += (friend, id, emoji) => _chats.SetReaction(friend.Key, id, mine: true, emoji);
        _friends.GroupInviteReceived += OnGroupInviteReceived;
        _friends.GroupChatReceived += OnGroupChatReceived;
        _friends.GroupReactionReceived += OnGroupReactionReceived;
        _friends.GroupLeaveReceived += OnGroupLeaveReceived;
        _friends.OwnGroupChatSynced += OnOwnGroupChatSynced;
        _friends.OwnGroupReactionSynced += OnOwnGroupReactionSynced;
        _friends.OwnGroupLeaveSynced += OnOwnGroupLeaveSynced;
        _friends.ChatEditReceived += (friend, id, text) => _chats.Edit(friend.Key, id, text, byMe: false);
        _friends.OwnChatEditSynced += (friend, id, text) => _chats.Edit(friend.Key, id, text, byMe: true);
        _friends.GroupChatEditReceived += OnGroupChatEditReceived;
        _friends.OwnGroupChatEditSynced += OnOwnGroupChatEditSynced;
        _friends.RemovedUs += friend => _chats.Forget(friend.Key);

        _friends.InviteAccepted += card =>
        {
            FriendsChanged();
            ShowPeek(FriendGlyph, L10n.Format("{0} is now your friend", card.Name), "They used your invite code", null, seconds: 5);
        };
        _friends.LateAnswer += (card, yes) =>
        {
            FriendsChanged();
            if (yes) ShowPeek(FriendGlyph, L10n.Format("You and {0} are now friends", card.Name), "They accepted your request", null, seconds: 5);
            else ShowPeek("", L10n.Format("{0} declined your request", card.Name), "", RedBrush, seconds: 4);
        };
        _friends.InvitesChanged += () => _social?.Raise();
        _friends.FriendRequested += (_, _) => _social?.Raise();
        _friends.FriendRequestCancelled += (_, _) => _social?.Raise();
        _friends.FriendOnline += _ => _social?.Raise();
        _friends.ProfileReceived += _ => _social?.Raise();
        _friends.ActivityChanged += _ => _social?.Raise();
        _friends.ListChanged += () => _social?.Raise();
    }

    IReadOnlyList<HubPage> HubPages()
    {
        var social = Social();
        return new List<HubPage>
        {
            new("activity", "\uE716", L10n.T("Active now"), "", () => new ActivityPage(social)),
            new("chat", ChatsGlyph, "Chat", L10n.T("Messages with your friends, sealed so only you two can read them"),
                () =>
                {
                    var page = new ChatPage(social, _hubFriend, _hubGroup,
                        blockFriend: BlockFriendFromChat,
                        verifySafetyNumber: f => _friends.VerifySafetyNumber(f),
                        isSafetyNumberVerified: f => _friends.IsSafetyNumberVerified(f),
                        hasNameCollision: f => _friends.HasNameCollision(f.Name, f.Key),
                        friendFace: f => (FaceText(f), FaceBrush(f)));
                    _hubFriend = null;
                    _hubGroup = null;
                    return page;
                },
                () => social.Chats.UnreadTotal),
            new("achievements", "\uE734", L10n.T("Achievements"), "",
                () => new AchievementsPage(_achievements)),
            new("add", FriendGlyph, L10n.T("Add a friend"), L10n.T("Share your invite code, or type in a friend's"),
                () => new AddFriendPage(social), () => social.Incoming().Count),
        };
    }

    SocialContext Social() => _social ??= new()
    {
        Friends = () => _friends.Friends,
        ActivityOf = _friends.ActivityOf,
        Mine = MyActivity,
        Sharing = () => _settings.ShareActivity,
        Ping = () => _friends.PingAll(30),
        TrophiesOf = _friends.TrophiesOf,
        Chats = _chats,
        Face = name => (FaceText(name), FaceBrush(name)),
        IsOnline = _friends.IsOnline,
        Remove = RemoveFriendFromChatAsync,
        Send = SendChat,
        Retry = RetryChat,
        Invite = GetInviteAsync,
        AddByCode = AddFriendByCodeAsync,
        Incoming = () => _friends.Incoming.Select(request => (request.Card, request.RequestId)).ToList(),
        Pending = () => _friends.Pending,
        AddBackOffers = () => _addBack,
        AddBack = card => _ = AddFriendAsync(card, tellThem: false),
        Answer = (card, id, yes) => _ = AnswerFromHubAsync(card, id, yes),
        Withdraw = p => _ = WithdrawAsync(p),
        LongCode = () => _settings.Beam ? _friends.EnsureMe().FriendCode : null,
        SendFiles = SendChatFiles,
        SendGif = SendGif,
        React = ReactTo,
        Edit = EditChat,
        Wave = WaveAt,
        Stream = StreamTo,
        Call = _callMedia.IsSupported ? CallFriend : null,
        QuickReactions = () => ChatReaction.Quick(_settings.QuickReactions),
        SetQuickReactions = list => { _settings.QuickReactions = list.ToList(); _settings.Save(); },
        RecentGifs = () => _settings.RecentGifs,
        GifKey = () => GifSearch.Key(_settings),
        SetGifKey = key => { _settings.GifSearchKey = string.IsNullOrWhiteSpace(key) ? null : key.Trim(); _settings.Save(); },
        MyKey = () => _friends.MyPublicKey,
        Groups = () => _chats.Groups,
        CreateGroup = CreateGroupAsync,
        SendGroup = SendGroupChat,
        SendGroupGif = SendGroupGif,
        RetryGroup = RetryGroupChat,
        ReactGroup = ReactToGroup,
        EditGroup = EditGroupChat,
        AddGroupMember = AddGroupMemberAsync,
        LeaveGroup = LeaveGroupAsync,
        Animate = () => _settings.Animations,
        Copy = TrySetClipboardAsync,
        Open = (page, friend) => { _hubFriend = friend; _hubGroup = null; ShowHub(page); },
    };

    async Task<bool> RemoveFriendFromChatAsync(Friend friend)
    {
        var notified = _friends.RemoveAsync(friend);
        _chats.Forget(friend.Key);
        return await notified;
    }

    void BlockFriendFromChat(Friend friend)
    {
        _friends.BlockFriend(friend);
        _chats.Forget(friend.Key);
        FriendsChanged();
    }

    void SendChatFiles(Friend friend, string[] paths)
    {
        if (!_settings.Beam)
        {
            ShowPeek("", L10n.T("Turn on Beam to send files"), "", null);
            return;
        }
        if (_busy || _draggingOut)
        {
            ShowPeek("", L10n.T("Wait until the current task finishes"), "", null);
            return;
        }
        SendTo(new ShareTarget(null, friend), paths);
    }

    /// <summary>The friends list changed: the share targets and the Holm window follow.</summary>
    void FriendsChanged()
    {
        if (_sharing) { RefreshShareTargets(); ApplyState(animate: true); }
        _social?.Raise();
    }

    // ───────────── invites ─────────────

    async Task<(OwnInvite? Invite, string? Error)> GetInviteAsync(bool fresh)
    {
        if (!_settings.Beam) return (null, L10n.T("Turn on Beam in Settings to add friends"));
        try { return (await _friends.InviteAsync(fresh, CancellationToken.None), null); }
        catch (IOException ex) { return (null, ex.Message); }
        catch (Exception ex) when (ex is CryptographicException or ArgumentException)
        {
            Diag.Log("Couldn't make a friend invite: " + ex.Message);
            return (null, L10n.T("Your friend identity couldn't be used. Try again or add a new long friend code."));
        }
    }

    /// <summary>Adds the friend behind a typed or pasted code: an invite code, or an old long friend code.</summary>
    async Task<(bool Ok, string Message)> AddFriendByCodeAsync(string text)
    {
        if (!_settings.Beam) return (false, L10n.T("Turn on Beam in Settings to add friends."));
        try
        {
            if (FriendInvite.Find(text) is { } code)
            {
                var (result, card) = await _friends.UseInviteAsync(code, TimeSpan.FromSeconds(25), CancellationToken.None);
                FriendsChanged();
                return result switch
                {
                    InviteResult.Added => (true, L10n.Format("You and {0} are now friends.", card!.Name)),
                    InviteResult.Sent => (true, L10n.Format("Sent to {0}. You'll be friends as soon as their Holm is on.", card!.Name)),
                    InviteResult.AlreadyFriends => (true, L10n.Format("{0} is already your friend.", card!.Name)),
                    InviteResult.OwnCode => (false, L10n.T("That's your own code: send it to a friend.")),
                    _ => (false, L10n.T("That code doesn't work. It may have run out: ask your friend for a new one.")),
                };
            }
            if (FriendIdentity.ParseFriendCode(text) is { } longCard)
            {
                if (_friends.IsMe(longCard)) return (false, L10n.T("That's your own friend code."));
                if (_friends.Find(longCard.Key) != null) return (true, L10n.Format("{0} is already your friend.", longCard.Name));
                var answer = await _friends.RequestAddAsync(longCard, TimeSpan.FromSeconds(25), CancellationToken.None);
                FriendsChanged();
                return answer switch
                {
                    FriendRequestResult.Accepted => (true, L10n.Format("You and {0} are now friends.", longCard.Name)),
                    FriendRequestResult.Declined => (false, L10n.Format("{0} declined.", longCard.Name)),
                    _ => (true, L10n.Format("Request sent to {0}. You'll be friends once they accept it in their notch.", longCard.Name)),
                };
            }
        }
        catch (IOException ex) { return (false, ex.Message + ". Check your connection and try again."); }
        catch (Exception ex) when (ex is CryptographicException or ArgumentException)
        {
            Diag.Log("Add friend rejected invalid card: " + ex.GetType().Name);
            return (false, L10n.T("That code isn't valid."));
        }
        return (false, L10n.T("That isn't a Holm code. Codes look like HOLM-7KQ2-9XF4-M3NP-8VWZ."));
    }

    async Task AnswerFromHubAsync(Friend card, string requestId, bool accept)
    {
        await AnswerFriendRequestAsync(card, requestId, accept);
        FriendsChanged();
    }

    async Task WithdrawAsync(PendingFriendRequest pending)
    {
        await _friends.CancelRequestAsync(pending);
        _social?.Raise();
    }

    /// <summary>An invite code was copied (from a chat, say): offer to add the friend behind it.</summary>
    bool OfferCopiedInvite(string? text)
    {
        if (FriendInvite.FindInMessage(text) is not { } code) return false;
        if (_friends.Invites.Any(i => i.Code == code) || code == _lastOfferedInvite) return true; // ours, or asked already
        _lastOfferedInvite = code;
        ShowTask(FriendGlyph, ShareBlue, L10n.T("Holm invite code copied"), L10n.T("Add the friend who sent it?"), null,
                 ("Add", () => _ = AddCopiedInviteAsync(code)), (L10n.T("Not now"), HideTask));
        _taskHide.Interval = TimeSpan.FromSeconds(20);
        _taskHide.Start();
        return true;
    }

    async Task AddCopiedInviteAsync(string code)
    {
        var cts = BeginTask();
        ShowTask(FriendGlyph, ShareBlue, L10n.T("Adding your friend…"), L10n.T("Looking up the invite"), null, null, (L10n.T("Cancel"), CancelTask));
        var (ok, message) = await AddFriendByCodeAsync(code);
        if (cts.IsCancellationRequested)
        {
            EndTask("", RedBrush, "Cancelled", "");
            return;
        }
        if (ok) EndTask(FriendGlyph, ShareBlue, message.Split(". ")[0].TrimEnd('.'), message.Contains(". ") ? message[(message.IndexOf(". ") + 2)..] : "");
        else EndTask("", RedBrush, L10n.T("Couldn't add the friend"), message);
    }

    // ───────────── chat ─────────────

    /// <summary>Whether the Holm window is in front, showing the chat with this friend.</summary>
    bool Reading(Friend friend)
        => _settingsWindow is { IsActive: true, IsLocked: false, ShownView: ChatPage page } && page.Friend?.Key == friend.Key;

    void OnChatReceived(Friend friend, string id, string text, long sent)
        => Received(friend, new FriendMessage { Id = id, Mine = false, Text = text, Sent = sent, State = ChatState.Received });

    void OnGifReceived(Friend friend, string id, string url, long sent)
    {
        if (ChatGif.Clean(url) is not { } clean) return;
        Received(friend, new FriendMessage { Id = id, Mine = false, Text = clean, Gif = clean, Sent = sent, State = ChatState.Received });
        RememberGif(clean);
    }

    void OnOwnChatSynced(Friend friend, string id, string text, long sent, string? gif)
    {
        string? cleanGif = gif != null ? ChatGif.Clean(gif) : null;
        _chats.Add(friend.Key, new FriendMessage
        {
            Id = id, Mine = true, Text = cleanGif ?? text, Gif = cleanGif, Sent = sent, State = ChatState.Sent,
        }, unread: false);
        if (cleanGif != null) RememberGif(cleanGif);
    }

    void Received(Friend friend, FriendMessage message)
    {
        bool reading = Reading(friend);
        if (!_chats.Add(friend.Key, message, unread: !reading)) return; // a note seen before
        Diag.Log(message.Gif != null ? "Chat GIF from a friend" : "Chat message from a friend");
        if (reading || !_settings.ChatPopups) return;
        if (_busy || _taskVisible || _sharing || _hiddenForFullscreen || HiddenByChoice)
        {
            ShowPeek(null, L10n.Format("Message from {0}", friend.Name), "", null, seconds: 4);
            return;
        }
        string preview = message.Gif != null ? L10n.T("Sent a GIF") : message.Text.Replace('\n', ' ');
        if (preview.Length > 80) preview = preview[..80] + "…";
        // Like Instagram: react right from the notification, with the first two quick reactions.
        var quick = ChatReaction.Quick(_settings.QuickReactions);
        ShowTask(FaceText(friend), FaceBrush(friend), friend.Name, preview, null,
                 (L10n.T("Reply"), () => { HideTask(); OpenChat(friend); }), (quick[1], () => InstantReact(friend, message, quick[1])), textIcon: true);
        ShowTaskExtra(quick[0], () => InstantReact(friend, message, quick[0]));
        if (message.Gif != null)
        {
            _taskGif = (friend, message.Id);
            _ = ShowTaskGifAsync(message.Gif, message.Id);
        }
        _taskHide.Interval = TimeSpan.FromSeconds(10);
        _taskHide.Start();
    }

    void StopTaskGif()
    {
        _stopTaskGif?.Invoke();
        _stopTaskGif = null;
        if (_taskGif != null) _taskThumb.Background = null;
    }

    async Task ShowTaskGifAsync(string url, string messageId)
    {
        if (ChatGif.Clean(url) is not { } clean) return;
        try
        {
            var gif = await GifCache.LoadAsync(clean, 96);
            if (gif == null || gif.Frames.Count == 0 || !_taskVisible || _taskGif?.Id != messageId) return;
            var brush = new Avalonia.Media.ImageBrush(gif.Frames[0]) { Stretch = Avalonia.Media.Stretch.UniformToFill };
            if (_settings.Animations && gif.Frames.Count > 1 && gif.Duration > TimeSpan.Zero)
                _stopTaskGif = GifPlayer.PlayBrush(brush, gif);
            _taskThumb.Background = brush;
            _taskThumb.IsVisible = true;
            _taskIconCircle.IsVisible = false;
        }
        catch (Exception ex) when (ex is not (StackOverflowException or AccessViolationException))
        {
            Diag.Log("GIF not shown in the notch: " + ex.GetType().Name + ": " + ex.Message);
        }
    }

    /// <summary>A reaction from the notification: sent, and the notch says so for a moment.</summary>
    void InstantReact(Friend friend, FriendMessage message, string emoji)
    {
        HideTask();
        if (_chats.Find(friend.Key, message.Id) is { } stored && stored.MyReaction != emoji) ReactTo(friend, stored, emoji);
        ShowPeek(null, L10n.Format("Reacted {0}", emoji), "", null, seconds: 2);
    }

    void OnReactionReceived(Friend friend, string messageId, string? emoji)
    {
        if (!_chats.SetReaction(friend.Key, messageId, mine: false, emoji)) return;
        Diag.Log("Chat reaction from a friend");
        if (emoji == null || Reading(friend) || !_settings.ChatPopups) return;
        if (_chats.Find(friend.Key, messageId) is not { Mine: true }) return; // only reactions to what we wrote are news
        ShowPeek(null, L10n.Format("{0} reacted {1}", friend.Name, emoji), "", null, seconds: 3);
    }

    /// <summary>Our reaction to a message: set at once on this computer, then sent to the friend (tried twice).</summary>
    void ReactTo(Friend friend, FriendMessage message, string? emoji)
    {
        string? clean = ChatReaction.Clean(emoji);
        if (!_chats.SetReaction(friend.Key, message.Id, mine: true, clean)) return;
        _ = DeliverReactionAsync(friend, message.Id, clean);
    }

    async Task DeliverReactionAsync(Friend friend, string messageId, string? emoji)
    {
        for (int attempt = 0; attempt < 2; attempt++)
        {
            try
            {
                using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(30));
                await _friends.SendReactionAsync(friend, messageId, emoji, cts.Token);
                return;
            }
            catch (Exception ex) when (ex is IOException or OperationCanceledException)
            {
                Diag.Log("Chat reaction not sent: " + ex.Message);
                await Task.Delay(TimeSpan.FromSeconds(5));
            }
        }
    }

    /// <summary>Keeps the GIF among the recent ones (the link only).</summary>
    void RememberGif(string url)
    {
        _settings.RecentGifs.Remove(url);
        _settings.RecentGifs.Insert(0, url);
        if (_settings.RecentGifs.Count > 24) _settings.RecentGifs.RemoveRange(24, _settings.RecentGifs.Count - 24);
        _settings.Save();
    }

    /// <summary>Opens the Holm window on the chat with this friend.</summary>
    void OpenChat(Friend? friend)
    {
        _hubFriend = friend;
        _hubGroup = null;
        ShowHub("chat");
        if (friend != null && _settingsWindow?.ShownView is ChatPage page && page.Friend?.Key != friend.Key)
            page.Select(friend);
    }

    /// <summary>Opens the Holm window on this group chat.</summary>
    void OpenGroupChat(ChatGroup group)
    {
        _hubFriend = null;
        _hubGroup = group;
        ShowHub("chat");
        if (_settingsWindow?.ShownView is ChatPage page && page.Group?.Id != group.Id)
            page.SelectGroup(group);
    }

    /// <summary>Sends a text to a friend, as several messages if it's long. Each shows "Sending…" until it's in their inbox.</summary>
    void SendChat(Friend friend, string text)
    {
        if (ChatGif.FromTyped(text) is { } gif)
        {
            SendGif(friend, gif);
            return;
        }
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        foreach (string part in ChatText.Split(text))
        {
            var message = new FriendMessage { Id = Guid.NewGuid().ToString("N"), Mine = true, Text = part, Sent = now, State = ChatState.Sending };
            _chats.Add(friend.Key, message, unread: false);
            _ = DeliverAsync(friend, message);
            Achieve(AchievementBook.Messages);
        }
    }

    /// <summary>Sends a GIF by its link.</summary>
    void SendGif(Friend friend, string url)
    {
        if (ChatGif.Clean(url) is not { } clean) return;
        var message = new FriendMessage
        {
            Id = Guid.NewGuid().ToString("N"), Mine = true, Text = clean, Gif = clean,
            Sent = DateTimeOffset.UtcNow.ToUnixTimeSeconds(), State = ChatState.Sending,
        };
        _chats.Add(friend.Key, message, unread: false);
        RememberGif(clean);
        _ = DeliverAsync(friend, message);
        Achieve(AchievementBook.Messages);
    }

    void RetryChat(Friend friend, FriendMessage message)
    {
        _chats.SetState(friend.Key, message.Id, ChatState.Sending);
        _ = DeliverAsync(friend, message);
    }

    async Task DeliverAsync(Friend friend, FriendMessage message)
    {
        try
        {
            using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(30));
            await _friends.SendChatAsync(friend, message.Id, message.Text, message.Sent, cts.Token, message.Gif);
            _chats.SetState(friend.Key, message.Id, ChatState.Sent);
        }
        catch (Exception ex) when (ex is IOException or OperationCanceledException)
        {
            Diag.Log("Chat message not sent: " + ex.Message);
            _chats.SetState(friend.Key, message.Id, ChatState.Failed);
        }
    }

    // ───────────── group chats ─────────────

    bool ReadingGroup(string groupId)
        => _settingsWindow is { IsActive: true, IsLocked: false, ShownView: ChatPage page } && page.Group?.Id == groupId;

    static Avalonia.Media.IBrush GroupColorBrush(ChatGroup group)
    {
        if (FriendProfile.CleanColor(group.Color) is { } hex && Avalonia.Media.Color.TryParse(hex, out var parsed))
            return new Avalonia.Media.SolidColorBrush(parsed).ToImmutable();
        return AvatarColor(group.Name);
    }

    async Task<ChatGroup?> CreateGroupAsync(string name, IReadOnlyList<Friend> selectedFriends)
    {
        if (ChatGroup.CleanName(name) is not { } cleanName || selectedFriends.Count == 0) return null;
        var me = _friends.EnsureMe();
        var members = new List<GroupMember> { GroupMember.FromFriend(me.AsFriend()) };
        foreach (var f in selectedFriends)
            if (members.Count < ChatGroup.MaxMembers && members.All(m => m.Key != f.Key))
                members.Add(GroupMember.FromFriend(f));
        if (members.Count < 2) return null;
        int hash = 0;
        foreach (char c in cleanName) hash = hash * 31 + c;
        var color = AvatarColors[(hash & int.MaxValue) % AvatarColors.Length];
        var group = new ChatGroup
        {
            Id = ChatGroup.NewId(),
            Name = cleanName,
            Color = $"#{color.R:X2}{color.G:X2}{color.B:X2}",
            Version = 1,
            Members = members,
            Created = DateTimeOffset.UtcNow.ToUnixTimeSeconds(),
        };
        if (!_chats.TrySaveGroup(group)) return null;
        try
        {
            using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(30));
            await _friends.SendGroupInviteAsync(group, cts.Token);
        }
        catch (Exception ex) when (ex is IOException or OperationCanceledException)
        {
            Diag.Log("Group invite delivery partial/failed: " + ex.Message);
        }
        _social?.Raise();
        return group;
    }

    async Task AddGroupMemberAsync(ChatGroup group, Friend friend)
    {
        if (_chats.GetGroup(group.Id) is not { } current) return;
        if (current.Members.Count >= ChatGroup.MaxMembers || current.Has(friend.Key) || current.Gone.Contains(friend.Key)) return;
        current.Members.Add(GroupMember.FromFriend(friend));
        current.Version++;
        _chats.SaveGroup(current);
        try
        {
            using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(30));
            await _friends.SendGroupInviteAsync(current, cts.Token);
        }
        catch (Exception ex) when (ex is IOException or OperationCanceledException)
        {
            Diag.Log("Group member invite failed: " + ex.Message);
        }
        _social?.Raise();
    }

    async Task LeaveGroupAsync(ChatGroup group)
    {
        var current = _chats.GetGroup(group.Id) ?? group;
        using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(15));
        await _friends.SendGroupLeaveAsync(current, cts.Token);
        _chats.LeaveGroup(current.Id);
        _social?.Raise();
    }

    void OnGroupInviteReceived(ChatGroup incoming, string senderKey, bool senderIsFriend)
    {
        if (_friends.MyPublicKey is not { } myKey) return;
        var existing = _chats.GetGroup(incoming.Id);
        var merged = GroupRules.Merge(existing, incoming, senderKey, myKey, senderIsFriend, _chats.HasLeft(incoming.Id),
            DateTimeOffset.UtcNow.ToUnixTimeSeconds(), resolveKnownFriend: _friends.Find);
        if (merged == null) return;
        if (!_chats.TrySaveGroup(merged)) return;
        _social?.Raise();
        if (existing == null && senderKey != myKey && _settings.ChatPopups)
            ShowPeek("\uE716", L10n.Format("Added to group “{0}”", merged.Name), L10n.Format("{0} members · End-to-end encrypted", merged.Members.Count), null, seconds: 5);
    }

    void OnGroupChatReceived(string groupId, string senderKey, string senderName, string messageId, string text, long sent, string? gif)
    {
        if (_chats.GetGroup(groupId) is not { } group || !group.Has(senderKey)) return;
        string? gifUrl = gif != null ? ChatGif.Clean(gif) : null;
        string? cleanText = gifUrl ?? ChatText.Clean(text);
        if (cleanText == null) return;
        string displayName = _friends.Find(senderKey)?.Name ?? group.Member(senderKey)?.Name ?? senderName;
        bool reading = ReadingGroup(groupId);
        var msg = new FriendMessage
        {
            Id = messageId, Mine = false, Text = cleanText, Gif = gifUrl, Sent = sent,
            State = ChatState.Received, SenderKey = senderKey, SenderName = displayName,
        };
        if (!_chats.Add(ChatStore.GroupKey(groupId), msg, unread: !reading)) return;
        if (gifUrl != null) RememberGif(gifUrl);
        if (reading || !_settings.ChatPopups) return;
        if (_busy || _taskVisible || _sharing || _hiddenForFullscreen || HiddenByChoice)
        {
            ShowPeek(null, $"{group.Name} · {displayName}", "", null, seconds: 4);
            return;
        }
        string preview = gifUrl != null ? L10n.Format("{0}: Sent a GIF", displayName) : $"{displayName}: {cleanText.Replace('\n', ' ')}";
        if (preview.Length > 80) preview = preview[..80] + "…";
        ShowTask(Initials(group.Name), GroupColorBrush(group), group.Name, preview, null,
                 (L10n.T("Reply"), () => { HideTask(); OpenGroupChat(group); }), (L10n.T("Dismiss"), HideTask), textIcon: true);
        _taskHide.Interval = TimeSpan.FromSeconds(10);
        _taskHide.Start();
    }

    void OnOwnGroupChatSynced(string groupId, string messageId, string text, long sent, string? gif)
    {
        if (_chats.GetGroup(groupId) == null || _friends.MyPublicKey is not { } myKey) return;
        string? gifUrl = gif != null ? ChatGif.Clean(gif) : null;
        string? cleanText = gifUrl ?? ChatText.Clean(text);
        if (cleanText == null) return;
        _chats.Add(ChatStore.GroupKey(groupId), new FriendMessage
        {
            Id = messageId, Mine = true, Text = cleanText, Gif = gifUrl, Sent = sent, State = ChatState.Sent, SenderKey = myKey,
        }, unread: false);
        if (gifUrl != null) RememberGif(gifUrl);
    }

    void OnGroupReactionReceived(string groupId, string senderKey, string messageId, string? emoji)
    {
        if (_chats.GetGroup(groupId) is not { } group || !group.Has(senderKey)) return;
        _chats.SetGroupReaction(groupId, messageId, senderKey, mine: false, emoji);
    }

    void OnOwnGroupReactionSynced(string groupId, string messageId, string? emoji)
    {
        if (_chats.GetGroup(groupId) == null || _friends.MyPublicKey is not { } myKey) return;
        _chats.SetGroupReaction(groupId, messageId, myKey, mine: true, emoji);
    }

    void OnGroupLeaveReceived(string groupId, string memberKey, string memberName)
    {
        if (_chats.GetGroup(groupId) is not { } group) return;
        if (GroupRules.Leave(group, memberKey))
        {
            _chats.SaveGroup(group);
            _social?.Raise();
        }
    }

    void OnOwnGroupLeaveSynced(string groupId)
    {
        if (_chats.GetGroup(groupId) == null && _chats.HasLeft(groupId)) return;
        _chats.LeaveGroup(groupId);
        _social?.Raise();
    }

    void SendGroupChat(ChatGroup group, string text)
    {
        if (ChatGif.FromTyped(text) is { } gif)
        {
            SendGroupGif(group, gif);
            return;
        }
        var current = _chats.GetGroup(group.Id) ?? group;
        string myKey = _friends.EnsureMe().PublicKey;
        long now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        foreach (string part in ChatText.Split(text))
        {
            var message = new FriendMessage
            {
                Id = Guid.NewGuid().ToString("N"), Mine = true, Text = part, Sent = now,
                State = ChatState.Sending, SenderKey = myKey,
            };
            _chats.Add(ChatStore.GroupKey(current.Id), message, unread: false);
            _ = DeliverGroupAsync(current, message);
            Achieve(AchievementBook.Messages);
        }
    }

    void SendGroupGif(ChatGroup group, string url)
    {
        if (ChatGif.Clean(url) is not { } clean) return;
        var current = _chats.GetGroup(group.Id) ?? group;
        string myKey = _friends.EnsureMe().PublicKey;
        var message = new FriendMessage
        {
            Id = Guid.NewGuid().ToString("N"), Mine = true, Text = clean, Gif = clean,
            Sent = DateTimeOffset.UtcNow.ToUnixTimeSeconds(), State = ChatState.Sending, SenderKey = myKey,
        };
        _chats.Add(ChatStore.GroupKey(current.Id), message, unread: false);
        RememberGif(clean);
        _ = DeliverGroupAsync(current, message);
        Achieve(AchievementBook.Messages);
    }

    void RetryGroupChat(ChatGroup group, FriendMessage message)
    {
        _chats.SetState(ChatStore.GroupKey(group.Id), message.Id, ChatState.Sending);
        _ = DeliverGroupAsync(_chats.GetGroup(group.Id) ?? group, message);
    }

    async Task DeliverGroupAsync(ChatGroup group, FriendMessage message)
    {
        try
        {
            var current = _chats.GetGroup(group.Id) ?? group;
            using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(30));
            await _friends.SendGroupChatAsync(current, message.Id, message.Text, message.Sent, message.Gif, cts.Token);
            _chats.SetState(ChatStore.GroupKey(current.Id), message.Id, ChatState.Sent);
        }
        catch (Exception ex) when (ex is IOException or OperationCanceledException)
        {
            Diag.Log("Group chat message not sent: " + ex.Message);
            _chats.SetState(ChatStore.GroupKey(group.Id), message.Id, ChatState.Failed);
        }
    }

    void ReactToGroup(ChatGroup group, FriendMessage message, string? emoji)
    {
        if (_friends.MyPublicKey is not { } myKey) return;
        string? clean = ChatReaction.Clean(emoji);
        if (!_chats.SetGroupReaction(group.Id, message.Id, myKey, mine: true, clean)) return;
        _ = DeliverGroupReactionAsync(group, message.Id, clean);
    }

    async Task DeliverGroupReactionAsync(ChatGroup group, string messageId, string? emoji)
    {
        for (int attempt = 0; attempt < 2; attempt++)
        {
            try
            {
                var current = _chats.GetGroup(group.Id) ?? group;
                using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(30));
                await _friends.SendGroupReactionAsync(current, messageId, emoji, cts.Token);
                return;
            }
            catch (Exception ex) when (ex is IOException or OperationCanceledException)
            {
                Diag.Log("Group reaction not sent: " + ex.Message);
                await Task.Delay(TimeSpan.FromSeconds(5));
            }
        }
    }

    // ───────────── message edits ─────────────

    void EditChat(Friend friend, FriendMessage message, string newText)
    {
        if (ChatText.Clean(newText) is not { } clean) return;
        if (!_chats.Edit(friend.Key, message.Id, clean, byMe: true)) return;
        _ = DeliverChatEditAsync(friend, message.Id, clean);
    }

    async Task DeliverChatEditAsync(Friend friend, string messageId, string newText)
    {
        for (int attempt = 0; attempt < 2; attempt++)
        {
            try
            {
                using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(30));
                await _friends.SendChatEditAsync(friend, messageId, newText, cts.Token);
                return;
            }
            catch (Exception ex) when (ex is IOException or OperationCanceledException)
            {
                Diag.Log("Chat edit not sent: " + ex.Message);
                await Task.Delay(TimeSpan.FromSeconds(5));
            }
        }
    }

    void EditGroupChat(ChatGroup group, FriendMessage message, string newText)
    {
        if (ChatText.Clean(newText) is not { } clean) return;
        if (!_chats.Edit(ChatStore.GroupKey(group.Id), message.Id, clean, byMe: true)) return;
        _ = DeliverGroupChatEditAsync(group, message.Id, clean);
    }

    async Task DeliverGroupChatEditAsync(ChatGroup group, string messageId, string newText)
    {
        for (int attempt = 0; attempt < 2; attempt++)
        {
            try
            {
                var current = _chats.GetGroup(group.Id) ?? group;
                using var cts = new CancellationTokenSource(TimeSpan.FromSeconds(30));
                await _friends.SendGroupChatEditAsync(current, messageId, newText, cts.Token);
                return;
            }
            catch (Exception ex) when (ex is IOException or OperationCanceledException)
            {
                Diag.Log("Group chat edit not sent: " + ex.Message);
                await Task.Delay(TimeSpan.FromSeconds(5));
            }
        }
    }

    void OnGroupChatEditReceived(string groupId, string senderKey, string messageId, string newText)
    {
        if (_chats.GetGroup(groupId) is not { } group || !group.Has(senderKey)) return;
        _chats.Edit(ChatStore.GroupKey(groupId), messageId, newText, byMe: false, authorKey: senderKey);
    }

    void OnOwnGroupChatEditSynced(string groupId, string messageId, string newText)
    {
        if (_chats.GetGroup(groupId) == null) return;
        _chats.Edit(ChatStore.GroupKey(groupId), messageId, newText, byMe: true);
    }
}
