using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Input.Platform;
using Avalonia.Layout;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using Avalonia.Threading;
using Avalonia.VisualTree;
using Holm.Platform;
using WinNotch;
using WinNotch.Sharing;

namespace Holm.App;

/// <summary>
/// Beam (the WPF app's MainWindow.Share.cs): files dragged onto the notch go to a friend (anywhere, through their
/// inbox and the relay), to someone with Holm on the same network, on the shelf, or with a code that is copied to
/// pass on. Coming the other way, the notch asks before anything is saved into Downloads. The transfer, the
/// encryption, the relay and the friends' inboxes are the WPF app's own code (WinNotch/Sharing, FriendsService).
/// </summary>
public sealed partial class NotchWindow
{
    /// <summary>What a chip in the share view stands for: a friend, a person nearby, or "send with a code" (neither).</summary>
    /// <param name="Place">For the chips that aren't people: <see cref="ShelfPlace"/> (or "send with a code" when null).</param>
    sealed record ShareTarget(NearbyPeer? Peer, Friend? Friend = null, string? Place = null, OwnDevice? Device = null)
    {
        public const string ShelfPlace = "shelf", PhonePlace = "phone";
        public string Name => Device?.Name ?? Friend?.Name ?? Peer?.Name ?? Place switch { ShelfPlace => "Shelf", PhonePlace => "Phone", _ => "Code" };
    }

    static readonly Color[] AvatarColors =
    {
        Color.FromRgb(0xFF, 0x7A, 0x59), Color.FromRgb(0x34, 0xC7, 0x59), Color.FromRgb(0x5E, 0x5C, 0xE6),
        Color.FromRgb(0xFF, 0x2D, 0x55), Color.FromRgb(0x32, 0xAD, 0xE6), Color.FromRgb(0xFF, 0x9F, 0x0A),
    };

    NearbyService? _nearby;
    FriendsService _friends = null!;
    const int MaxAddBack = 32;
    readonly List<Friend> _addBack = new(); // people who added us while the notch was busy (capped)
    string? _shownFriendRequestId;
    readonly DispatcherTimer _shareWatch = new() { Interval = TimeSpan.FromMilliseconds(200) };
    readonly DispatcherTimer _pickClose = new() { Interval = TimeSpan.FromMilliseconds(900) };
    bool _busy, _dragInside;
    DateTime _lastDragEvent, _lastProgressUi;
    string[] _dragFiles = Array.Empty<string>();
    string[]? _pickFiles; // the share view was opened to pick where these go, by clicking
    ShareTarget? _hover;
    string? _shownPeers;
    readonly Dictionary<string, Control> _onlineDots = new(); // by friend key, on the chips shown now
    CancellationTokenSource? _taskCts;
    readonly HashSet<string> _ownCodes = new();
    string? _lastOfferedCode, _lastOfferedFriend;
    long _acceptTick;
    readonly Dictionary<string, IBrush?> _pictures = new();

    /// <summary>ZIPs left over from a Holm that was closed mid-send (the WPF app's ForgetLeftoverZips).</summary>
    static void ForgetLeftoverZips()
    {
        try
        {
            if (Directory.Exists(FolderPack.TempFolder))
                FolderPack.Forget(Directory.GetFiles(FolderPack.TempFolder, "*.zip"), FolderPack.TempFolder);
            string beamTemp = SecurityGuards.GetPrivateTempDirectory("Beam");
            if (Directory.Exists(beamTemp))
                FolderPack.Forget(Directory.GetFiles(beamTemp, "*.zip"), beamTemp);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }

    void InitBeam(IPlatformServices platform)
    {
        ForgetLeftoverZips();
        FriendsService.ProtectKey = platform.Identity.Protect;
        FriendsService.UnprotectKey = platform.Identity.Unprotect;
        FriendsService.AccountName = platform.Identity.AccountName;
        _friends = new FriendsService(_settings, action => Dispatcher.UIThread.InvokeAsync(action).GetTask());
        _friends.FilesOffered += OnFriendFiles;
        _friends.AddedUs += OnFriendAddedUs;
        _friends.FriendRequested += OnFriendRequested;
        _friends.FriendRequestCancelled += OnFriendRequestCancelled;
        _friends.RemovedUs += OnFriendRemovedUs;
        _friends.ProfileReceived += _ => { _pictures.Clear(); if (_sharing) { RefreshShareTargets(); ApplyState(animate: true); } };
        _friends.FriendOnline += _ => { if (_sharing) { RefreshShareTargets(); ApplyState(animate: true); } };
        _friends.OwnDevicesChanged += () => { if (_sharing) { RefreshShareTargets(); ApplyState(animate: true); } };

        // A drag is over once it left the notch (DragLeave without a new DragEnter), or, should that never arrive,
        // once it has been still for a while.
        _shareWatch.Tick += (_, _) =>
        {
            var quiet = DateTime.UtcNow - _lastDragEvent;
            bool over = _dragInside ? quiet > TimeSpan.FromSeconds(3) : quiet > TimeSpan.FromMilliseconds(250);
            if (over) EndShare();
        };
        _pickClose.Tick += (_, _) => { _pickClose.Stop(); EndShare(); };
        // Picking with clicks: leaving means "never mind".
        _island.PointerExited += (_, _) => { if (_pickFiles != null) _pickClose.Start(); };
        _island.PointerEntered += (_, _) =>
        {
            _pickClose.Stop();
            _pickClose.Interval = TimeSpan.FromMilliseconds(900); // in once, leaving again means "never mind"
        };

        DragDrop.SetAllowDrop(_island, true);
        _island.AddHandler(DragDrop.DragEnterEvent, OnDrag);
        _island.AddHandler(DragDrop.DragOverEvent, OnDrag);
        _island.AddHandler(DragDrop.DragLeaveEvent, (_, _) =>
        {
            // Also raised moving between elements inside the notch, right before their DragEnter.
            _dragInside = false;
            _lastDragEvent = DateTime.UtcNow;
        });
        _island.AddHandler(DragDrop.DropEvent, (_, e) =>
        {
            e.Handled = true;
            var dropped = DroppedPaths(e);
            var target = TargetOf(e.Source as Visual);
            Diag.Log($"Dropped on {target?.Name ?? "nothing"}");
            EndShare();
            SendTo(target, dropped.Count > 0 ? dropped.ToArray() : _dragFiles);
        });
    }

    void StartSharing()
    {
        if (!_settings.Beam) return;
        // A damaged friend card in the settings must not take the whole notch down.
        try { _friends.Restart(); }
        catch (Exception ex) when (ex is FormatException or CryptographicException or ArgumentException) { Diag.Log("Friends not started: " + ex.GetType().Name); }
        if (_nearby != null) return;
        var nearby = new NearbyService(_friends.MyName) { Incoming = OnNearbyIncoming };
        nearby.PeersChanged += () => Dispatcher.UIThread.Post(() => { if (_sharing) { RefreshShareTargets(); ApplyState(animate: true); } });
        try
        {
            nearby.Start();
            _nearby = nearby;
        }
        catch (Exception ex)
        {
            Diag.Log("Nearby sharing unavailable: " + ex.Message);
            nearby.Dispose();
        }
    }

    void StopSharing()
    {
        DiscardStreamOffer();
        DiscardCallOffer();
        _liveCall?.HangUp();
        _friends.Stop();
        _friends.FlushPendingSave();
        _chats?.Flush();
        _nearby?.Dispose();
        _nearby = null;
        _taskCts?.Cancel();
    }

    (string Host, int Port) RelayEndpoint()
    {
        var relay = _settings.Relay;
        if (!string.IsNullOrWhiteSpace(relay))
        {
            int colon = relay.LastIndexOf(':');
            if (colon > 0 && int.TryParse(relay[(colon + 1)..], out int port) && port is > 0 and < 65536)
                return (relay[..colon], port);
        }
        return (RelayLink.DefaultHost, RelayLink.DefaultPort);
    }

    void SetBeam(bool on)
    {
        _settings.Beam = on;
        _settings.Save();
        if (on) StartSharing();
        else StopSharing();
        RefreshToolBar();
    }

    // ───────────── dragging files onto the notch ─────────────

    void OnDrag(object? sender, DragEventArgs e)
    {
        e.Handled = true;
        // Without Beam, the shelf is all there is to drop on. Not while dragging off the shelf.
        if (_draggingOut || _busy || _hiddenForFullscreen || PhoneShowing || !e.DataTransfer.Contains(DataFormat.File))
        {
            e.DragEffects = DragDropEffects.None;
            return;
        }
        e.DragEffects = DragDropEffects.Copy;
        _lastDragEvent = DateTime.UtcNow;
        _dragInside = true;
        HighlightChip(e.Source as Visual);
        if (_sharing) return;

        _dragFiles = DroppedPaths(e).ToArray();
        Diag.Log($"Drag entered with {_dragFiles.Length} file(s)");
        _sharing = true;
        if (_taskVisible) HideTask(); // e.g. an old "Sent" message
        EndTyping();
        SetExpanded(false);
        RefreshShareTargets();
        ApplyState(animate: true);
        _shareWatch.Start();
        _ = RefreshPeersAsync();
        if (_settings.Beam) _friends.PingAll(); // green dots for friends whose Holm is running, a second or two later
    }

    async Task RefreshPeersAsync()
    {
        if (_nearby == null) return;
        try { await _nearby.RefreshAsync(); } catch { return; }
        if (_sharing) { RefreshShareTargets(); ApplyState(animate: true); }
    }

    void EndShare()
    {
        _shareWatch.Stop();
        _pickClose.Stop();
        _pickFiles = null;
        ForgetPickedText();
        if (!_sharing) return;
        Diag.Log("Share view closed");
        _sharing = false;
        HighlightChip(null);
        ApplyState(animate: true);
    }

    /// <summary>
    /// The share view, to click where the files go instead of dropping them; it closes when the mouse leaves. After a
    /// file picker (<paramref name="patient"/>) the mouse is still over where the picker was: it waits a while for it.
    /// </summary>
    void PickTarget(string[] files, bool patient = false)
    {
        HideTask();
        _pickFiles = files;
        _dragFiles = files;
        _sharing = true;
        SetExpanded(false);
        RefreshShareTargets();
        ApplyState(animate: true);
        _pickClose.Interval = TimeSpan.FromMilliseconds(patient ? 12000 : 900);
        if (!_island.IsPointerOver) _pickClose.Start();
        _ = RefreshPeersAsync();
        if (_settings.Beam) _friends.PingAll();
    }

    /// <summary>Files dropped (or, after a screenshot, clicked) onto a chip in the share view.</summary>
    void SendTo(ShareTarget? target, string[] dropped, bool text = false)
    {
        if (_draggingOut || _busy) return;
        if (text && target?.Place == ShareTarget.ShelfPlace)
        {
            ShowPeek(null, L10n.T("A text can't go on the shelf"), "", null);
            return;
        }
        if (target?.Place == ShareTarget.ShelfPlace)
        {
            AddToShelf(dropped); // folders too: only the paths are kept
            return;
        }
        if (!_settings.Beam)
        {
            ShowPeek("", L10n.T("Drop it on “Shelf” to keep it here"), "", null);
            return;
        }
        var paths = dropped.Where(File.Exists).ToList();
        var folders = _settings.SendFolders ? dropped.Where(Directory.Exists).ToList() : new List<string>();
        if (paths.Count == 0 && folders.Count == 0)
        {
            ShowPeek("", dropped.Length > 0 ? L10n.T("Folders can't be sent – zip them first") : L10n.T("Nothing to send"), "", null);
            return;
        }
        if (target == null)
        {
            ShowPeek("", L10n.T("Drop it on a person or on “Code”"), "", null);
            return;
        }
        if (folders.Count > 0) _ = PackAndSendAsync(target, paths, folders);
        else if (text) _ = BeamTextFileAsync(target, paths[0]);
        else _ = SendFilesAsync(target, paths);
    }

    /// <summary>Sends to whoever the chip stands for; done when the transfer is over.</summary>
    Task SendFilesAsync(ShareTarget target, List<string> paths, bool text = false)
    {
        if (target.Place == ShareTarget.PhonePlace) { BeamToPhone(paths); return Task.CompletedTask; }
        if (target.Device != null) return SendToFriendAsync(_friends.CardOf(target.Device), paths, text, device: target.Device);
        if (target.Friend != null) return SendToFriendAsync(target.Friend, paths, text);
        if (target.Peer != null) return SendNearbyAsync(target.Peer, paths, text);
        return SendWithCodeAsync(paths, text);
    }

    /// <summary>A folder dropped on a person goes as a ZIP: packed into Holm's temp folder, sent like any file, deleted afterwards.</summary>
    async Task PackAndSendAsync(ShareTarget target, List<string> files, List<string> folders)
    {
        var cts = BeginTask();
        string name = folders.Count == 1 ? Path.GetFileName(folders[0].TrimEnd('\\', '/')) is { Length: > 0 } one ? one : folders[0] : $"{folders.Count} folders";
        ShowTask(FolderGlyph, ShareBlue, L10n.Format("Packing {0}…", name), "As a ZIP, to send", 0, null, ("Cancel", CancelTask));
        var zips = new List<string>();
        int skipped = 0;
        try
        {
            for (int i = 0; i < folders.Count; i++)
            {
                int index = i;
                var progress = new Progress<double>(p => ShowProgress(L10n.Format("Packing {0}", name), "As a ZIP, to send", (index + p) / folders.Count, sending: true));
                var (zip, missed) = await Task.Run(() => FolderPack.Pack(folders[index], FolderPack.TempFolder, progress, cts.Token));
                zips.Add(zip);
                skipped += missed;
            }
        }
        catch (Exception ex)
        {
            FolderPack.Forget(zips, FolderPack.TempFolder);
            Fail(ex, cts, L10n.T("Couldn't pack the folder"));
            return;
        }
        if (skipped > 0) Diag.Log($"Packing: {skipped} file(s) couldn't be read and were left out");
        var all = files.Concat(zips).ToList();
        if (target.Place == ShareTarget.PhonePlace)
        {
            _busy = false;
            HideTask(); // the packing card would stay for good if no link opens (no Wi-Fi)
            BeamToPhone(all);
            if (_phone != null) _phoneZips.AddRange(zips); // until the link closes
            else FolderPack.Forget(zips, FolderPack.TempFolder);
            return;
        }
        try { await SendFilesAsync(target, all); }
        finally { FolderPack.Forget(zips, FolderPack.TempFolder); }
    }

    static ShareTarget? TargetOf(Visual? element)
    {
        for (var at = element; at != null; at = at.GetVisualParent())
            if (at is Control { Tag: ShareTarget target }) return target;
        return null;
    }

    void HighlightChip(Visual? over)
    {
        var target = TargetOf(over);
        _hover = target;
        foreach (var chip in _shareTargets.Children.OfType<Border>())
            chip.Background = target != null && ReferenceEquals(chip.Tag, target) ? ShareBlue : ChipBrush;
    }

    void RefreshShareTargets()
    {
        int files = _dragFiles.Length;
        bool beam = _settings.Beam;
        string what = _pickText != null ? L10n.T("the copied text") : files == 1 ? $"“{Path.GetFileName(_dragFiles[0].TrimEnd(Path.DirectorySeparatorChar))}”" : $"{files} files";
        _shareTitle.Text = beam ? L10n.T("Send ") + what : what;
        var peers = beam ? _nearby?.Peers ?? Array.Empty<NearbyPeer>() : Array.Empty<NearbyPeer>();
        var friends = beam ? _friends.Friends : Array.Empty<Friend>();
        // The account's other PCs, wherever they are. Never let an unauthenticated LAN peer hide an authenticated OwnDevice;
        // instead, hide nearby LAN duplicates of our own authenticated account devices (keep friend LAN peers visible).
        var devices = beam ? _friends.OwnDevicesNow : Array.Empty<OwnDevice>();
        var ownNames = new HashSet<string>(devices.Select(d => d.Name.Trim()), StringComparer.OrdinalIgnoreCase);
        peers = peers.Where(p => !ownNames.Contains(p.Name.Trim())).ToList();
        int online = friends.Count(_friends.IsOnline);
        _shareHint.Text = _pickFiles != null ? (beam ? L10n.T("Click where it should go.") : L10n.T("Click Shelf to keep it here."))
            : !beam ? L10n.T("Drop it on Shelf to keep it here and drag it out later.")
            : friends.Count > 0
            ? L10n.T("Drop it on a friend, on someone nearby, or on Code.") + (online switch { 0 => "", 1 => " One friend is online.", _ => L10n.Format(" {0} friends are online.", online) })
            : peers.Count == 0
                ? L10n.T("No one with Holm on this network – drop it on Code to send it anywhere.")
                : L10n.T("Drop it on a person, or on Code to send it anywhere.");

        // Same people as shown: keep the chips, so the one under a still mouse stays highlighted.
        string shown = beam + "|" + string.Join("|", friends.Select(f => $"{f.Key} {f.Name} {f.Color} {f.Picture?.GetHashCode()}")
                                                     .Concat(devices.Select(d => $"{d.Id} {d.Name}"))
                                                     .Concat(peers.Take(6).Select(p => $"{p.Id} {p.Name} {p.Endpoint}")));
        if (shown == _shownPeers && _shareTargets.Children.Count > 0)
        {
            ShowOnlineDots();
            return;
        }
        _shownPeers = shown;
        _shareTargets.Children.Clear();
        _onlineDots.Clear();
        foreach (var friend in friends)
        {
            var chip = PersonChip(friend.Name, new ShareTarget(null, friend), isFriend: true);
            if (friend.Status != null) ToolTip.SetTip(chip, friend.Status);
            _shareTargets.Children.Add(chip);
        }
        foreach (var device in devices)
        {
            var chip = PersonChip(device.Name, new ShareTarget(null, Device: device));
            ToolTip.SetTip(chip, L10n.T("Your device, signed in to your Holm account"));
            _shareTargets.Children.Add(chip);
        }
        foreach (var peer in peers.Take(6))
        {
            string label = peer.Authenticated ? peer.Name : L10n.Format("{0} (LAN)", peer.Name);
            var chip = PersonChip(peer.Name, new ShareTarget(peer), displayName: label);
            if (!peer.Authenticated)
                ToolTip.SetTip(chip, L10n.T("Unverified device on this local network — check the 6-digit code when sending"));
            _shareTargets.Children.Add(chip);
        }
        if (beam) _shareTargets.Children.Add(PlaceChip("\uE8EA", PhoneIndigo, new ShareTarget(null, Place: ShareTarget.PhonePlace)));
        _shareTargets.Children.Add(PlaceChip(ShelfGlyph, ShelfGray, new ShareTarget(null, Place: ShareTarget.ShelfPlace)));
        if (beam) _shareTargets.Children.Add(PlaceChip("", ShareBlue, new ShareTarget(null)));
        ShowOnlineDots();
        if (_hover != null) HighlightChip(null);
    }

    void ShowOnlineDots()
    {
        foreach (var friend in _friends.Friends)
            if (_onlineDots.TryGetValue(friend.Key, out var dot)) dot.IsVisible = _friends.IsOnline(friend);
    }

    Border PersonChip(string name, ShareTarget target, bool isFriend = false, string? displayName = null)
    {
        // Only authenticated friends resolve profile pictures/colors (keyed by Friend, never by name).
        // Unverified LAN peers and other devices always use neutral initials + hash color to prevent impersonation.
        Control avatar = target.Friend is { } friend
            ? Avatar(FaceText(friend), FaceBrush(friend))
            : Avatar(Initials(name), AvatarColor(name));
        if (isFriend)
        {
            // A small star on the avatar tells friends (anywhere) from people who happen to be nearby.
            var badge = new Grid();
            badge.Children.Add(avatar);
            badge.Children.Add(new Border
            {
                Width = 13, Height = 13, CornerRadius = new CornerRadius(6.5), Background = Brushes.White,
                HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Bottom, Margin = new Thickness(0, 0, -2, -2),
                Child = new TextBlock { Text = "", FontFamily = IconFont, FontSize = 8, Foreground = ShareBlue, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center },
            });
            // A green dot: their Holm answered just now, so they'd see the files right away.
            var dot = new Border
            {
                Width = 11, Height = 11, CornerRadius = new CornerRadius(5.5), Background = GreenBrush,
                BorderBrush = Brushes.Black, BorderThickness = new Thickness(2), IsVisible = false,
                HorizontalAlignment = HorizontalAlignment.Right, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, -2, -2, 0),
            };
            badge.Children.Add(dot);
            _onlineDots[target.Friend!.Key] = dot;
            avatar = badge;
        }
        return ChipFor(avatar, displayName ?? name, target);
    }

    Border PlaceChip(string glyph, IBrush background, ShareTarget target) => ChipFor(Avatar(glyph, background, icon: true), target.Name, target);

    Border ChipFor(Control avatar, string name, ShareTarget target)
    {
        var chip = Chip(avatar, name);
        chip.Tag = target;
        // Picking where a screenshot goes: click instead of drop.
        chip.PointerPressed += (_, e) =>
        {
            if (_pickFiles is not { } files || !e.GetCurrentPoint(chip).Properties.IsLeftButtonPressed) return;
            e.Handled = true;
            Diag.Log($"Picked {target.Name}");
            bool text = _pickText != null;
            _pickText = null; // it's the sending's now
            EndShare();
            SendTo(target, files, text);
        };
        chip.PointerEntered += (_, _) => { if (_pickFiles != null) HighlightChip(chip); };
        chip.PointerExited += (_, _) => { if (_pickFiles != null) HighlightChip(null); };
        return chip;
    }

    static Border Avatar(string text, IBrush background, bool icon = false) => new()
    {
        Width = 30, Height = 30, CornerRadius = new CornerRadius(15), Background = background,
        Child = new TextBlock
        {
            Text = text, FontSize = icon ? 14 : 12, FontWeight = FontWeight.SemiBold,
            FontFamily = icon ? IconFont : FontFamily.Default, Foreground = Look.InkOn(background),
            HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
        },
    };

    /// <summary>"LH" for Lena Hoffmann; whole letters, so an emoji or accented letter isn't cut in half.</summary>
    internal static string Initials(string name)
    {
        var parts = name.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        static string First(string word) => new StringInfo(word).SubstringByTextElements(0, 1);
        string initials = parts.Length switch
        {
            0 => "?",
            1 => First(parts[0]),
            _ => string.Concat(First(parts[0]), First(parts[^1])),
        };
        return initials.ToUpperInvariant();
    }

    static IBrush AvatarColor(string name)
    {
        int hash = 0;
        foreach (char c in name) hash = hash * 31 + c;
        return new SolidColorBrush(AvatarColors[(hash & int.MaxValue) % AvatarColors.Length]).ToImmutable();
    }

    Friend? FriendNamed(string name) => _friends.Friends.FirstOrDefault(f => f.Name == name);

    /// <summary>Key-bound avatar text for a known friend: never matches by display name.</summary>
    string FaceText(Friend friend) => PictureOf(friend.Picture) != null ? "" : Initials(friend.Name);

    /// <summary>Key-bound avatar brush for a known friend: never matches by display name.</summary>
    IBrush FaceBrush(Friend friend)
    {
        if (PictureOf(friend.Picture) is { } picture) return picture;
        if (FriendProfile.CleanColor(friend.Color) is { } color && Color.TryParse(color, out var parsed)) return new SolidColorBrush(parsed).ToImmutable();
        return AvatarColor(friend.Name);
    }

    /// <summary>What goes in someone's circle: nothing over their picture, else their initials.</summary>
    string FaceText(string name) => PictureOf(FriendNamed(name)?.Picture) != null ? "" : Initials(name);

    /// <summary>A friend's picture, else the color they chose, else the color their name gives.</summary>
    IBrush FaceBrush(string name)
    {
        var friend = FriendNamed(name);
        if (PictureOf(friend?.Picture) is { } picture) return picture;
        if (FriendProfile.CleanColor(friend?.Color) is { } color && Color.TryParse(color, out var parsed)) return new SolidColorBrush(parsed).ToImmutable();
        return AvatarColor(name);
    }

    IBrush? PictureOf(string? base64)
    {
        if (base64 == null) return null;
        if (_pictures.TryGetValue(base64, out var cached)) return cached;
        var picture = ImageSecurity.Avatar(base64);
        IBrush? brush = picture == null ? null : new ImageBrush(picture) { Stretch = Stretch.UniformToFill };
        return _pictures[base64] = brush;
    }

    // ───────────── sending ─────────────

    async Task SendNearbyAsync(NearbyPeer peer, List<string> paths, bool text = false)
    {
        var cts = BeginTask();
        ShowTask("", ShareBlue, L10n.Format("Checking if {0} is available…", peer.Name), "Waiting for their notch to answer", null, null, ("Cancel", CancelTask));
        try
        {
            SecureChannel channel;
            try { channel = await NearbyService.ConnectAsync(peer, cts.Token); }
            catch (Exception ex) when (ex is IOException or SocketException || (ex is OperationCanceledException && !cts.IsCancellationRequested))
            {
                Diag.Log($"Nearby availability check for {peer.Name} failed: {ex.Message}");
                // AP/client isolation can block direct LAN TCP even when discovery succeeded: fall back to a uniquely matched authenticated friend.
                if (FriendsService.FindUniqueByName(_friends.Friends, peer.Name) is { } friendFallback)
                {
                    Diag.Log($"Nearby connect to {peer.Name} failed; falling back to authenticated friend relay");
                    _busy = false;
                    await SendToFriendAsync(friendFallback, paths, text);
                    return;
                }
                EndTask("", RedBrush, L10n.Format("{0} isn't available", peer.Name),
                        L10n.Format("Offline, Holm closed, or the offer didn't reach them · Error {0}", ErrorCodes.PartnerNoShow));
                return;
            }
            await using (channel)
            {
                string waitSubtitle = !channel.IsAuthenticated && !string.IsNullOrEmpty(channel.VerificationCode)
                    ? L10n.Format("Check code {0} · waiting for them to accept…", channel.VerificationCode)
                    : L10n.T("Waiting for them to accept…");
                ShowTask("", ShareBlue, L10n.Format("{0}'s notch is open", peer.Name), waitSubtitle, null, null, ("Cancel", CancelTask));
                bool accepted = await FileTransfer.SendAsync(channel, _friends.MyName, paths,
                    new Progress<double>(p => ShowProgress(L10n.Format("Sending to {0}", peer.Name), Summary(paths), p, sending: true)), cts.Token, text);
                if (accepted) { EndTask("", GreenBrush, L10n.Format("Sent to {0}", peer.Name), Summary(paths)); CountSent(paths); }
                else EndTask("", RedBrush, L10n.Format("{0} declined", peer.Name), Summary(paths));
            }
        }
        catch (Exception ex) { Fail(ex, cts, L10n.T("Couldn't send")); }
    }

    async Task SendWithCodeAsync(List<string> paths, bool text = false)
    {
        var cts = BeginTask();
        byte[] secret = ShareCode.NewSecret();
        string code = ShareCode.Format(secret);
        _ownCodes.Add(code);
        bool copied = await TrySetClipboardAsync($"Holm Beam code: {code}");
        ShowTask("", ShareBlue, copied ? L10n.T("Code copied – paste it to your friend") : L10n.T("Send this code to your friend"), code, null, null, (L10n.T("Cancel"), CancelTask));
        try
        {
            var (host, port) = RelayEndpoint();
            await using var stream = await RelayLink.ConnectWithRetryAsync(host, port, ShareCode.RelayToken(secret), TimeSpan.FromMinutes(15), cts.Token);
            byte[] key = ShareCode.Key(secret);
            SecureChannel channel;
            try { channel = new SecureChannel(stream, key, initiator: true); }
            finally { CryptographicOperations.ZeroMemory(key); }
            await using (channel)
            {
                ShowTask("", ShareBlue, L10n.T("Your friend is connected"), L10n.T("Waiting for them to accept…"), null, null, (L10n.T("Cancel"), CancelTask));
                bool accepted = await FileTransfer.SendAsync(channel, _friends.MyName, paths,
                    new Progress<double>(p => ShowProgress(L10n.T("Sending"), Summary(paths), p, sending: true)), cts.Token, text);
                if (accepted) { EndTask("", GreenBrush, "Sent", Summary(paths)); CountSent(paths); }
                else EndTask("", RedBrush, L10n.T("Your friend declined"), Summary(paths));
            }
        }
        catch (OperationCanceledException) when (!cts.IsCancellationRequested)
        {
            EndTask("", RedBrush, L10n.T("The code expired"), L10n.T("No one used it within 15 minutes"));
        }
        catch (Exception ex) { Fail(ex, cts, L10n.T("Couldn't send")); }
    }

    /// <summary>
    /// Like sending with a code, except that nobody has to pass the code on: it goes into the friend's inbox,
    /// sealed for them, and their notch comes to the relay by itself and asks them.
    /// </summary>
    /// <remarks>With <paramref name="device"/>, to another device of our account: the card is our own inbox with its name.</remarks>
    async Task SendToFriendAsync(Friend friend, List<string> paths, bool text = false, QueuedSend? queued = null, OwnDevice? device = null)
    {
        var cts = BeginTask();
        string iconText = device != null ? Initials(friend.Name) : FaceText(friend);
        IBrush iconBrush = device != null ? AvatarColor(friend.Name) : FaceBrush(friend);
        ShowTask(iconText, iconBrush, L10n.Format("Asking {0}…", friend.Name), Summary(paths), null, null, ("Cancel", CancelTask), textIcon: true);
        try
        {
            byte[] secret = ShareCode.NewSecret();
            if (device != null) await _friends.InviteDeviceAsync(device, secret, cts.Token);
            else await _friends.InviteAsync(friend, secret, cts.Token);
            ShowTask(iconText, iconBrush, L10n.Format("Checking if {0} is available…", friend.Name), "Waiting for their notch to answer", null, null, ("Cancel", CancelTask), textIcon: true);
            var (host, port) = RelayEndpoint();
            using var connectedCts = CancellationTokenSource.CreateLinkedTokenSource(cts.Token);
            if (device != null)
            {
                var reInviteToken = connectedCts.Token;
                // Re-send the device invitation after 10 s if the other PC hasn't reached the relay yet.
                _ = Task.Run(async () =>
                {
                    try
                    {
                        await Task.Delay(TimeSpan.FromSeconds(10), reInviteToken).ConfigureAwait(false);
                        await _friends.InviteDeviceAsync(device, secret, reInviteToken).ConfigureAwait(false);
                    }
                    catch { }
                });
            }
            await using var stream = await RelayLink.ConnectWithRetryAsync(host, port, ShareCode.RelayToken(secret), FriendsService.SendPatience, cts.Token);
            connectedCts.Cancel();
            byte[] key = ShareCode.Key(secret);
            SecureChannel channel;
            try { channel = new SecureChannel(stream, key, initiator: true); }
            finally { CryptographicOperations.ZeroMemory(key); }
            await using (channel)
            {
                ShowTask(iconText, iconBrush, L10n.Format("{0}'s notch is open", friend.Name), "Waiting for them to accept…", null, null, ("Cancel", CancelTask), textIcon: true);
                bool accepted = await FileTransfer.SendAsync(channel, _friends.MyName, paths,
                    new Progress<double>(p => ShowProgress(L10n.Format("Sending to {0}", friend.Name), Summary(paths), p, sending: true)), cts.Token, text);
                if (accepted) { EndTask("", GreenBrush, L10n.Format("Sent to {0}", friend.Name), Summary(paths)); CountSent(paths); }
                else EndTask("", RedBrush, L10n.Format("{0} declined", friend.Name), Summary(paths));
                if (queued != null) Unqueue(queued); // delivered, or they said no
            }
        }
        catch (OperationCanceledException) when (!cts.IsCancellationRequested)
        {
            if (queued != null)
            {
                // Still not there: keep waiting, without a word.
                _busy = false;
                _friends.MarkOffline(friend);
                HideTask();
            }
            else if (device != null)
            {
                _friends.AskForDevices();
                EndTask("", RedBrush, L10n.Format("{0} isn't available", friend.Name),
                        L10n.Format("Holm isn't open there right now · Error {0}", ErrorCodes.PartnerNoShow));
            }
            else if (_settings.SendLater)
            {
                var send = Enqueue(friend, paths, text);
                EndTask(LaterGlyph, TimerOrange, L10n.Format("Couldn't reach {0} right now", friend.Name), "It goes once you're both online",
                        (L10n.T("Don't send"), () => { HideTask(); Unqueue(send); }));
                _taskHide.Interval = TimeSpan.FromSeconds(8);
                _taskHide.Start();
            }
            else EndTask("", RedBrush, L10n.Format("{0} isn't available", friend.Name), "They're offline or Holm is closed");
        }
        catch (Exception ex) { Fail(ex, cts, L10n.T("Couldn't send")); }
    }

    // ───────────── receiving ─────────────

    /// <summary>A friend left a note: they want to send something. Their notch waits on the relay.</summary>
    void OnFriendFiles(Friend friend, byte[] secret)
    {
        if (!_friends.IsMe(friend) && _friends.Guard.IsOfferInCooldown(friend.Key, DateTimeOffset.UtcNow.ToUnixTimeSeconds()))
        {
            Diag.Log($"Ignoring file offer from {friend.Name}: in offer cooldown");
            return;
        }
        if (_busy || _hiddenForFullscreen || HiddenByChoice || !_settings.Beam)
        {
            // Say no straight away, rather than leave them waiting (bounded concurrency & timeout).
            Diag.Log($"Declining {friend.Name}: busy");
            _ = DeclineAsync(secret);
            return;
        }
        _ = ReceiveFromFriendAsync(friend, secret);
    }

    async Task ReceiveFromFriendAsync(Friend friend, byte[] secret)
    {
        var cts = BeginTask();
        bool isMe = _friends.IsMe(friend);
        ShowTask(isMe ? Initials(friend.Name) : FaceText(friend), isMe ? AvatarColor(friend.Name) : FaceBrush(friend),
                 L10n.Format("{0} is sending you something", friend.Name), "Connecting…", null, null, ("Cancel", CancelTask), textIcon: true);
        try
        {
            var (host, port) = RelayEndpoint();
            // Cap pre-offer relay wait so a silent peer cannot lock _busy for minutes.
            await using var stream = await RelayLink.ConnectWithRetryAsync(host, port, ShareCode.RelayToken(secret), TimeSpan.FromSeconds(25), cts.Token);
            byte[] key = ShareCode.Key(secret);
            SecureChannel channel;
            try { channel = new SecureChannel(stream, key, initiator: false); }
            finally { CryptographicOperations.ZeroMemory(key); }
            await using (channel)
            {
                // The note proved who it is, so show the name we know them by, not the one their notch sends.
                // Same-account PCs (sealed by our own P-256 identity key) accept non-dangerous files automatically.
                await ReceiveIntoDownloadsAsync(channel, cts, knownSender: friend.Name, autoAccept: isMe, knownFriend: isMe ? null : friend);
            }
        }
        catch (OperationCanceledException) when (!cts.IsCancellationRequested)
        {
            EndTask("", RedBrush, L10n.Format("{0} is gone", friend.Name), "They cancelled or went offline");
        }
        catch (Exception ex) { Fail(ex, cts, L10n.T("Couldn't receive")); }
    }

    async Task DeclineAsync(byte[] secret)
    {
        if (!_declineSlots.Wait(0)) return;
        try
        {
            using var cts = new CancellationTokenSource(DeclineTimeout);
            var (host, port) = RelayEndpoint();
            await using var stream = await RelayLink.ConnectAsync(host, port, ShareCode.RelayToken(secret), cts.Token);
            byte[] key = ShareCode.Key(secret);
            SecureChannel channel;
            try { channel = new SecureChannel(stream, key, initiator: false); }
            finally { CryptographicOperations.ZeroMemory(key); }
            await using (channel)
                await FileTransfer.ReceiveAsync(channel, _ => Task.FromResult(false), _shell.DownloadsFolder(), null, cts.Token);
        }
        catch (Exception ex) { Diag.Log("Couldn't decline: " + ex.Message); }
        finally { _declineSlots.Release(); }
    }

    /// <summary>Someone added us as a friend: keep the offer on Add a friend and pop it out when possible.</summary>
    void OnFriendAddedUs(Friend card)
    {
        if (_friends.Find(card.Key) != null) return;
        _addBack.RemoveAll(f => f.Key == card.Key);
        if (_addBack.Count >= MaxAddBack) _addBack.RemoveAt(0);
        _addBack.Add(card);
        _social?.Raise();
        if (_busy || _taskVisible || _hiddenForFullscreen || HiddenByChoice)
        {
            ShowPeek("", L10n.Format("{0} added you", card.Name), "", null);
            return;
        }
        string subtitle = _friends.HasNameCollision(card.Name, card.Key)
            ? L10n.T("Another friend already uses this name — verify before adding")
            : L10n.T("Add them back to send each other files");
        ShowTask(Initials(card.Name), AvatarColor(card.Name), L10n.Format("{0} added you as a friend", card.Name), subtitle,
                 null, (L10n.T("Add back"), () => { HideTask(); _ = AddFriendAsync(card, tellThem: false); }), (L10n.T("Not now"), HideTask), textIcon: true);
        _taskHide.Interval = TimeSpan.FromSeconds(30);
        _taskHide.Start();
    }

    void OnFriendRequested(Friend card, string requestId)
    {
        if (_friends.Find(card.Key) != null) return;
        if (_busy || _taskVisible || _hiddenForFullscreen || HiddenByChoice)
        {
            ShowPeek("", L10n.Format("{0} wants to be your friend", card.Name), "", null, seconds: 4);
            return;
        }
        ShowFriendRequest(card, requestId);
    }

    void ShowFriendRequest(Friend card, string requestId)
    {
        _shownFriendRequestId = requestId;
        string subtitle = _friends.HasNameCollision(card.Name, card.Key)
            ? L10n.T("Another friend already uses this name — verify before accepting")
            : L10n.T("Accept to add each other to your lists");
        ShowTask(Initials(card.Name), AvatarColor(card.Name), L10n.Format("{0} wants to be your friend", card.Name), subtitle,
            null, (L10n.T("Accept"), () => _ = AnswerFriendRequestAsync(card, requestId, accepted: true)),
            (L10n.T("Decline"), () => _ = AnswerFriendRequestAsync(card, requestId, accepted: false)), textIcon: true);
        _taskHide.Interval = TimeSpan.FromSeconds(30);
        _taskHide.Start();
    }

    void OnFriendRequestCancelled(Friend card, string requestId)
    {
        if (_sharing) { RefreshShareTargets(); ApplyState(animate: true); }
        if (_shownFriendRequestId == requestId)
        {
            _shownFriendRequestId = null;
            HideTask();
        }
        ShowPeek("", L10n.Format("{0} cancelled the friend request", card.Name), "", null, seconds: 4);
        ShowNextFriendRequest();
    }

    void OnFriendRemovedUs(Friend friend)
    {
        if (_addBack.RemoveAll(f => f.Key == friend.Key) > 0) _social?.Raise();
        if (_sharing) { RefreshShareTargets(); ApplyState(animate: true); }
        ShowPeek("", L10n.Format("{0} removed you", friend.Name), "", null, seconds: 4);
    }

    async Task AddFriendAsync(Friend card, bool tellThem)
    {
        if (_addBack.RemoveAll(f => f.Key == card.Key) > 0) _social?.Raise();
        if (_friends.Find(card.Key) != null)
        {
            ShowPeek("", L10n.Format("{0} is already your friend", card.Name), "", null, seconds: 4);
            return;
        }
        if (!tellThem)
        {
            await _friends.AddAsync(card, tellThem: false);
            ShowPeek("", L10n.Format("{0} is now a friend", card.Name), "", null, seconds: 4);
            if (_sharing) { RefreshShareTargets(); ApplyState(animate: true); }
            return;
        }

        var cts = BeginTask();
        ShowTask(Initials(card.Name), AvatarColor(card.Name), L10n.Format("Asking {0}…", card.Name), "Waiting for them to accept or decline",
            null, null, (L10n.T("Cancel"), CancelTask), textIcon: true);
        try
        {
            var result = await _friends.RequestAddAsync(card, TimeSpan.FromMinutes(2), cts.Token);
            if (result == FriendRequestResult.Accepted)
            {
                EndTask("", ShareBlue, L10n.Format("You and {0} are now friends", card.Name), "You can send each other files");
                if (_sharing) { RefreshShareTargets(); ApplyState(animate: true); }
            }
            else if (result == FriendRequestResult.Declined)
                EndTask("", RedBrush, L10n.Format("{0} declined", card.Name), "They weren't added to your friends list");
            else
                EndTask("", ShareBlue, L10n.Format("Request sent to {0}", card.Name), "You'll be friends as soon as they accept");
        }
        catch (Exception ex) { Fail(ex, cts, L10n.T("Couldn't add friend")); }
    }

    async Task AnswerFriendRequestAsync(Friend card, string requestId, bool accepted)
    {
        HideTask();
        if (_shownFriendRequestId == requestId) _shownFriendRequestId = null;
        try
        {
            await _friends.RespondToFriendRequestAsync(card, requestId, accepted);
            if (accepted && _friends.Find(card.Key) != null)
            {
                ShowPeek("", L10n.Format("You and {0} are now friends", card.Name), "", null, seconds: 4);
                if (_sharing) { RefreshShareTargets(); ApplyState(animate: true); }
            }
            else if (!accepted) ShowPeek("", L10n.Format("Declined {0}'s request", card.Name), "", null, seconds: 4);
        }
        catch (Exception ex)
        {
            Diag.Log($"Couldn't answer {card.Name}'s friend request: {ex.Message}");
            ShowPeek("", L10n.T("Couldn't answer friend request"), ex.Message, RedBrush, seconds: 5);
        }
        ShowNextFriendRequest();
    }

    void ShowNextFriendRequest()
    {
        if (!_taskVisible && !_busy && !_hiddenForFullscreen && !HiddenByChoice && _friends.Incoming.FirstOrDefault() is { } request)
            ShowFriendRequest(request.Card, request.RequestId);
    }

    /// <summary>Someone on the network connected (worker thread). Only takes the notch once a valid Offer arrives.</summary>
    async Task OnNearbyIncoming(SecureChannel channel, string from)
    {
        if (!_settings.Beam)
        {
            await FileTransfer.ReceiveAsync(channel, _ => Task.FromResult(false), _shell.DownloadsFolder(), null, CancellationToken.None).ConfigureAwait(false);
            return;
        }
        CancellationTokenSource? taskCts = null;
        CancellationTokenRegistration? cancelLink = null;
        using var receiveCts = new CancellationTokenSource();
        string sender = "";
        string? sas = !channel.IsAuthenticated ? channel.VerificationCode : null;
        bool unverifiedLan = !channel.IsAuthenticated;
        try
        {
            var saved = await FileTransfer.ReceiveAsync(channel,
                (offer, decisionToken) => Dispatcher.UIThread.InvokeAsync(async () =>
                {
                    if (_busy || _hiddenForFullscreen || HiddenByChoice || !_settings.Beam) return false;
                    taskCts = BeginTask();
                    cancelLink = taskCts.Token.Register(() => { try { receiveCts.Cancel(); } catch (ObjectDisposedException) { } });
                    sender = offer.Sender;
                    return await AskAsync(offer, decisionToken, sas, unverifiedLan);
                }),
                offer => offer.IsText && _settings.BeamText ? TextInbox : _shell.DownloadsFolder(),
                new Progress<double>(p => Dispatcher.UIThread.Post(() => ShowProgress(L10n.Format("Receiving from {0}", sender), "Saving to Downloads", p, sending: false))),
                receiveCts.Token).ConfigureAwait(false);

            if (saved == null && taskCts != null) _nearby?.RecordDeclined(from);
            if (taskCts == null) return;
            await Dispatcher.UIThread.InvokeAsync(() => FinishReceivedAsync(saved, sender));
        }
        catch (FileTransfer.SenderCancelledException)
        {
            if (taskCts != null) Dispatcher.UIThread.Post(() => EndTask("", RedBrush, L10n.T("Sender cancelled"), L10n.T("They cancelled before you responded")));
        }
        catch (Exception ex)
        {
            if (taskCts != null) Dispatcher.UIThread.Post(() => Fail(ex, taskCts, L10n.T("Couldn't receive")));
            else Diag.Log("Nearby incoming dropped before offer: " + ex.GetType().Name);
        }
        finally
        {
            cancelLink?.Dispose();
        }
    }

    /// <summary>A copied code: offer to fetch the file, or to add the friend. Our own codes and ones already asked about are skipped.</summary>
    async Task OnClipboardForBeamAsync()
    {
        if (!_settings.Beam || _busy || _taskVisible || _hiddenForFullscreen || HiddenByChoice || Clipboard is not { } clipboard) return;
        try
        {
            if (await PrivacyOfClipboardAsync(clipboard) != ClipPrivacy.Keep) return; // a password: not ours to read
            string? text = await clipboard.TryGetTextAsync();
            if (OfferCopiedInvite(text)) return;
            if (FriendIdentity.ParseFriendCode(text) is { } card)
            {
                if (_friends.IsMe(card) || _friends.Find(card.Key) != null || card.Key == _lastOfferedFriend) return;
                _lastOfferedFriend = card.Key;
                ShowTask(Initials(card.Name), AvatarColor(card.Name), L10n.Format("Add {0} as a friend?", card.Name), "Then you can beam each other files, anywhere",
                         null, ("Add", () => { HideTask(); _ = AddFriendAsync(card, tellThem: true); }), (L10n.T("Not now"), HideTask), textIcon: true);
                _taskHide.Interval = TimeSpan.FromSeconds(20);
                _taskHide.Start();
                return;
            }
            if (!ShareCode.TryFind(text, out var secret, out var code)) return;
            if (_ownCodes.Contains(code) || code == _lastOfferedCode) return;
            _lastOfferedCode = code;
            ShowTask("", ShareBlue, L10n.T("Holm code copied"), L10n.T("Get the file your friend is sending?"), null,
                     ("Receive", () => _ = ReceiveWithCodeAsync(secret)), (L10n.T("Not now"), HideTask));
            _taskHide.Interval = TimeSpan.FromSeconds(20);
            _taskHide.Start();
        }
        catch (Exception ex) when (ex is not OutOfMemoryException) { Diag.Log("Beam clipboard: " + ex.GetType().Name); }
    }

    async Task ReceiveWithCodeAsync(byte[] secret)
    {
        var cts = BeginTask();
        ShowTask("", ShareBlue, L10n.T("Connecting…"), L10n.T("Waiting for the sender"), null, null, (L10n.T("Cancel"), CancelTask));
        try
        {
            var (host, port) = RelayEndpoint();
            await using var stream = await RelayLink.ConnectWithRetryAsync(host, port, ShareCode.RelayToken(secret), TimeSpan.FromMinutes(3), cts.Token);
            byte[] key = ShareCode.Key(secret);
            SecureChannel channel;
            try { channel = new SecureChannel(stream, key, initiator: false); }
            finally { CryptographicOperations.ZeroMemory(key); }
            await using (channel)
                await ReceiveIntoDownloadsAsync(channel, cts);
        }
        catch (OperationCanceledException) when (!cts.IsCancellationRequested)
        {
            EndTask("", RedBrush, L10n.T("No sender found"), L10n.T("The code expired or was already used"));
        }
        catch (Exception ex) { Fail(ex, cts, L10n.T("Couldn't receive")); }
    }

    async Task ReceiveIntoDownloadsAsync(SecureChannel channel, CancellationTokenSource cts, string? knownSender = null, bool autoAccept = false, Friend? knownFriend = null)
    {
        string sender = "";
        IReadOnlyList<string>? saved;
        try
        {
            // The transfer continues on worker threads, so the question has to be asked on the UI thread.
            saved = await FileTransfer.ReceiveAsync(channel,
                (offer, decisionToken) => Dispatcher.UIThread.InvokeAsync(() =>
                {
                    if (knownSender != null) offer = offer with { Sender = knownSender };
                    sender = offer.Sender;
                    bool requirePrompt = !autoAccept || (!offer.IsText && offer.Files.Any(f => SharingGuards.IsDangerousOrExtensionlessFile(f.Name)));
                    if (!requirePrompt)
                    {
                        bool text = offer.IsText && _settings.BeamText;
                        ShowTask("", ShareBlue, L10n.Format("Receiving from {0}", offer.Sender),
                                 text ? L10n.T("Copying it") : L10n.T("Saving to Downloads"), 0, null, (L10n.T("Cancel"), CancelTask), beamTransfer: true);
                        return Task.FromResult(true);
                    }
                    return AskAsync(offer, decisionToken, knownFriend: knownFriend);
                }),
                offer => offer.IsText && _settings.BeamText ? TextInbox : _shell.DownloadsFolder(),
                new Progress<double>(p => ShowProgress(L10n.Format("Receiving from {0}", sender), "Saving to Downloads", p, sending: false)), cts.Token);
        }
        catch (FileTransfer.SenderCancelledException)
        {
            EndTask("", RedBrush, L10n.T("Sender cancelled"), L10n.T("They cancelled before you responded"));
            return;
        }
        if (saved == null && knownFriend != null)
            _friends.Guard.RecordOfferDeclined(knownFriend.Key, DateTimeOffset.UtcNow.ToUnixTimeSeconds());
        await FinishReceivedAsync(saved, sender);
    }

    async Task FinishReceivedAsync(IReadOnlyList<string>? saved, string sender)
    {
        if (saved != null && saved.Count == 1 && saved[0].StartsWith(TextInbox, StringComparison.OrdinalIgnoreCase))
        {
            await TakeBeamedTextAsync(saved[0], sender);
            return;
        }
        if (saved == null) { EndTask("", RedBrush, "Declined", L10n.Format("Nothing was saved from {0}", sender)); return; }
        string first = saved[0];
        string firstName = Path.GetFileName(first);
        string title = saved.Count == 1 ? L10n.Format("Saved {0}", firstName) : L10n.Format("Saved {0} +{1} more", firstName, saved.Count - 1);
        string subtitle = L10n.Format("From {0} · in Downloads", sender);
        if (SharingGuards.IsDangerousReceivedFile(first))
        {
            EndTask("", GreenBrush, title, subtitle,
                    (L10n.T("Show"), () => { HideTask(); Try(() => _shell.Reveal(first)); }));
        }
        else
        {
            EndTask("", GreenBrush, title, subtitle,
                    (L10n.T("Open"), () => { HideTask(); Try(() => _shell.Open(first)); }),
                    (L10n.T("Show"), () => { HideTask(); Try(() => _shell.Reveal(first)); }));
        }
        _taskHide.Interval = TimeSpan.FromSeconds(8);
        _taskHide.Start();
    }

    /// <summary>The question in the notch. No answer within a minute counts as no.</summary>
    async Task<bool> AskAsync(ShareOffer offer, CancellationToken ct, string? verificationCode = null, bool unverifiedLan = false, Friend? knownFriend = null)
    {
        var answer = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        bool text = offer.IsText && _settings.BeamText;
        string who = unverifiedLan ? L10n.Format("{0} (LAN)", offer.Sender) : offer.Sender;
        string title = text ? L10n.Format("Text from {0}", who) : L10n.Format("{0} wants to send you", who);
        string detail = text ? L10n.T("Copy it to your clipboard?") : Summary(offer);
        string subtitle = !string.IsNullOrEmpty(verificationCode) ? L10n.Format("Code {0} · {1}", verificationCode, detail) : detail;
        string iconText = !unverifiedLan && knownFriend != null ? FaceText(knownFriend) : Initials(offer.Sender);
        IBrush iconBrush = !unverifiedLan && knownFriend != null ? FaceBrush(knownFriend) : AvatarColor(offer.Sender);
        ShowTask(iconText, iconBrush, title, subtitle, null,
                 (text ? "Copy" : L10n.T("Accept"), () => { _acceptTick = Environment.TickCount64; answer.TrySetResult(true); }), (L10n.T("Decline"), () => answer.TrySetResult(false)), textIcon: true);
        PlayIncomingFileSound();
        using (ct.Register(() => answer.TrySetResult(false)))
        {
            var finished = await Task.WhenAny(answer.Task, Task.Delay(TimeSpan.FromSeconds(60), CancellationToken.None));
            bool accepted = finished == answer.Task && answer.Task.Result;
            if (accepted) ShowTask("", ShareBlue, L10n.Format("Receiving from {0}", who), text ? "Copying it" : "Saving to Downloads", 0, null, ("Cancel", CancelTask), beamTransfer: true);
            return accepted;
        }
    }

    // ───────────── the task view ─────────────

    CancellationTokenSource BeginTask()
    {
        _taskHide.Stop();
        _taskHide.Interval = TimeSpan.FromSeconds(5);
        _taskCts?.Dispose();
        _taskCts = new CancellationTokenSource();
        _busy = true;
        return _taskCts;
    }

    // Ignore the second click of a double-click on Accept, which lands on the Cancel that replaces it.
    void CancelTask() { if (Environment.TickCount64 - _acceptTick > 600) _taskCts?.Cancel(); }

    /// <summary>Progress, at most a few times a second (every 64 KB would be far too many redraws).</summary>
    void ShowProgress(string title, string subtitle, double fraction, bool sending)
    {
        if (!_busy) return;
        var now = DateTime.UtcNow;
        if (fraction > 0 && fraction < 1 && now - _lastProgressUi < TimeSpan.FromMilliseconds(150)) return;
        _lastProgressUi = now;
        ShowTask(sending ? "" : "", ShareBlue, title, $"{subtitle} · {Math.Round(fraction * 100)}%", fraction, null, (L10n.T("Cancel"), CancelTask), beamTransfer: true);
    }

    void EndTask(string icon, IBrush circle, string title, string subtitle,
                 (string Label, Action Act)? primary = null, (string Label, Action Act)? secondary = null, bool textIcon = false)
    {
        _busy = false;
        ShowTask(icon, circle, title, subtitle, null, primary, secondary ?? (L10n.T("OK"), HideTask), textIcon: textIcon);
        _taskHide.Interval = TimeSpan.FromSeconds(5);
        _taskHide.Start();
    }

    static string DescribeError(Exception ex)
    {
        var (code, reason) = ErrorCodes.Of(ex);
        return L10n.Format("Error {0} · {1}", code, L10n.T(reason));
    }

    void Fail(Exception ex, CancellationTokenSource cts, string title)
    {
        if (ex is OperationCanceledException && cts.IsCancellationRequested)
        {
            EndTask("", RedBrush, L10n.T("Cancelled"), "");
            return;
        }
        Diag.Log($"{title}: {ErrorCodes.Of(ex).Code}: {ex}");
        EndTask("", RedBrush, title, DescribeError(ex));
        // Long enough to read (or photograph) the code.
        _taskHide.Interval = TimeSpan.FromSeconds(10);
        _taskHide.Start();
    }

    // ───────────── menu ─────────────

    async Task ReceiveCopiedCodeAsync()
    {
        if (_busy) return; // a second task would dispose the running one's cancellation and share its card
        string? text = Clipboard is { } clipboard ? await clipboard.TryGetTextAsync() : null;
        if (_busy || !ShareCode.TryFind(text, out var secret, out var code))
        {
            ShowPeek("", L10n.T("Copy your friend's Holm code first"), "", null);
            return;
        }
        if (_ownCodes.Contains(code))
        {
            ShowPeek("", L10n.T("That's your own code – send it to a friend"), "", null);
            return;
        }
        _lastOfferedCode = code;
        _ = ReceiveWithCodeAsync(secret);
    }

    // ───────────── helpers ─────────────

    static string Summary(IReadOnlyList<string> paths)
    {
        long bytes = paths.Sum(p => { try { return new FileInfo(p).Length; } catch { return 0L; } });
        return paths.Count == 1 ? $"{Path.GetFileName(paths[0])} · {Size(bytes)}" : $"{paths.Count} files · {Size(bytes)}";
    }

    static string Summary(ShareOffer offer)
        => offer.Files.Count == 1 ? $"{offer.Files[0].Name} · {Size(offer.TotalBytes)}" : L10n.Format("{0} +{1} more · {2}", offer.Files[0].Name, offer.Files.Count - 1, Size(offer.TotalBytes));

    static string Size(long bytes) => bytes switch
    {
        < 1024 => $"{bytes} B",
        < 1024 * 1024 => $"{bytes / 1024.0:0.#} KB",
        < 1024L * 1024 * 1024 => $"{bytes / (1024.0 * 1024):0.#} MB",
        _ => $"{bytes / (1024.0 * 1024 * 1024):0.##} GB",
    };

    async Task<bool> TrySetClipboardAsync(string text)
    {
        if (Clipboard is not { } clipboard) return false;
        for (int attempt = 0; attempt < 3; attempt++)
        {
            try { await clipboard.SetTextAsync(text); return true; }
            catch (Exception ex) when (ex is not OutOfMemoryException) { await Task.Delay(30); } // another app has it open
        }
        return false;
    }
}
