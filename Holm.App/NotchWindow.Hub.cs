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

    /// <summary>The friend the next page should open with (the chat with them, say).</summary>
    Friend? _hubFriend;
    SocialContext? _social;
    ChatStore _chats = null!;
    string? _lastOfferedInvite;
    (Friend Friend, string Id)? _taskGif;
    Action? _stopTaskGif;

    void InitHub()
    {
        _chats = new ChatStore(Path.Combine(Diag.Folder, "chats.json"), _friends.ChatStorageKey);
        _chats.Changed += _ => Dispatcher.UIThread.Post(() => _settingsWindow?.RefreshBadges());
        _friends.IdentityChanged += () => _chats.RefreshEncryption();
        _friends.ChatReceived += OnChatReceived;
        _friends.GifReceived += OnGifReceived;
        _friends.ReactionReceived += OnReactionReceived;
        _friends.OwnChatSynced += OnOwnChatSynced;
        _friends.OwnReactionSynced += (friend, id, emoji) => _chats.SetReaction(friend.Key, id, mine: true, emoji);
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
                () => { var page = new ChatPage(social, _hubFriend); _hubFriend = null; return page; },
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
        Wave = WaveAt,
        Stream = StreamTo,
        QuickReactions = () => ChatReaction.Quick(_settings.QuickReactions),
        SetQuickReactions = list => { _settings.QuickReactions = list.ToList(); _settings.Save(); },
        RecentGifs = () => _settings.RecentGifs,
        GifKey = () => GifSearch.Key(_settings),
        SetGifKey = key => { _settings.GifSearchKey = string.IsNullOrWhiteSpace(key) ? null : key.Trim(); _settings.Save(); },
        MyKey = () => _friends.MyPublicKey,
        Animate = () => _settings.Animations,
        Copy = TrySetClipboardAsync,
        Open = (page, friend) => { _hubFriend = friend; ShowHub(page); },
    };

    async Task<bool> RemoveFriendFromChatAsync(Friend friend)
    {
        var notified = _friends.RemoveAsync(friend);
        _chats.Forget(friend.Key);
        return await notified;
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
        => _settingsWindow is { IsActive: true, ShownView: ChatPage page } && page.Friend?.Key == friend.Key;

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
        if (_busy || _taskVisible || _sharing || _hiddenForFullscreen)
        {
            ShowPeek(null, L10n.Format("Message from {0}", friend.Name), "", null, seconds: 4);
            return;
        }
        string preview = message.Gif != null ? L10n.T("Sent a GIF") : message.Text.Replace('\n', ' ');
        if (preview.Length > 80) preview = preview[..80] + "…";
        // Like Instagram: react right from the notification, with the first two quick reactions.
        var quick = ChatReaction.Quick(_settings.QuickReactions);
        ShowTask(FaceText(friend.Name), FaceBrush(friend.Name), friend.Name, preview, null,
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
        ShowHub("chat");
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
}
