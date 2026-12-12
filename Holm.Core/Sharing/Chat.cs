using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace WinNotch.Sharing;

// Chat between friends: each message is one sealed friend note (see FriendNotes), so it goes through the same inbox
// as file offers and waves, and a friend whose Holm is closed gets it when it starts (the inbox keeps notes for about
// 12 hours). The history stays on this PC, in chats.json next to the settings.

/// <summary>Message text as it may travel: one note's worth, without control characters other than line breaks.</summary>
public static class ChatText
{
    /// <summary>
    /// The most UTF-8 bytes in one message: the sealed note carries them as base64 and has to stay under the inbox
    /// server's 4 KB message size. A longer text goes as several messages.
    /// </summary>
    public const int MaxBytes = 1500;
    /// <summary>Maximum line breaks in one message to prevent tall-bubble rendering DoS.</summary>
    public const int MaxNewlines = 40;

    /// <summary>The text a note carries (base64 of its UTF-8); null if it isn't one.</summary>
    public static string? FromNote(string? base64)
    {
        if (base64 == null || base64.Length > (MaxBytes + 2) / 3 * 4) return null;
        try { return Encoding.UTF8.GetString(Convert.FromBase64String(base64)); }
        catch (FormatException) { return null; }
    }

    /// <summary>The text with line breaks kept and control/bidi/format spoof chars dropped; null if empty, too long, or > <see cref="MaxNewlines"/> breaks.</summary>
    public static string? Clean(string? text)
    {
        if (text == null) return null;
        string clean = SharingGuards.StripUnsafeText(text, keepNewlines: true, allowZwj: true).Trim();
        if (clean.Length == 0 || Encoding.UTF8.GetByteCount(clean) > MaxBytes) return null;
        int newlines = 0;
        foreach (char c in clean)
            if (c == '\n' && ++newlines > MaxNewlines) return null;
        return clean;
    }

    /// <summary>Splits a long text into messages of at most <see cref="MaxBytes"/> and <see cref="MaxNewlines"/> breaks, between whole characters, preferring spaces.</summary>
    public static List<string> Split(string text)
    {
        var parts = new List<string>();
        string rest = SharingGuards.StripUnsafeText(text, keepNewlines: true, allowZwj: true).Trim();
        while (rest.Length > 0)
        {
            if (Encoding.UTF8.GetByteCount(rest) <= MaxBytes && rest.Count(c => c == '\n') <= MaxNewlines) { parts.Add(rest); break; }
            var elements = StringInfo.GetTextElementEnumerator(rest);
            int bytes = 0, newlines = 0, cut = 0, lastSpace = -1;
            while (elements.MoveNext())
            {
                string element = elements.GetTextElement();
                int size = Encoding.UTF8.GetByteCount(element);
                int nl = element == "\n" ? 1 : 0;
                if (bytes + size > MaxBytes || newlines + nl > MaxNewlines) break;
                bytes += size;
                newlines += nl;
                cut = elements.ElementIndex + element.Length;
                if (char.IsWhiteSpace(element[0])) lastSpace = cut;
            }
            if (cut == 0)
            {
                // One "character" alone is too long (a letter under hundreds of accents): cut inside it, or this never ends.
                cut = Math.Min(rest.Length, MaxBytes / 3); // a UTF-16 unit is at most 3 bytes of UTF-8
                if (char.IsHighSurrogate(rest[cut - 1])) cut--;
            }
            if (lastSpace > cut / 2 && newlines < MaxNewlines) cut = lastSpace; // don't cut a word if a space is near enough
            parts.Add(rest[..cut].Trim());
            rest = rest[cut..].Trim();
        }
        parts.RemoveAll(p => p.Length == 0);
        return parts;
    }
}

/// <summary>
/// Reactions to a message, as on Instagram: each side has at most one emoji on a message, a double click gives a heart,
/// and the quick reactions in the bar can be changed.
/// </summary>
public static class ChatReaction
{
    /// <summary>Instagram's quick reactions, in its order.</summary>
    public static readonly IReadOnlyList<string> Defaults = new[] { "❤️", "😂", "😮", "😢", "😡", "👍" };

    /// <summary>How many quick reactions the bar has.</summary>
    public const int QuickCount = 6;

    /// <summary>What a double click on a message gives.</summary>
    public const string DoubleClick = "❤️";

    /// <summary>More emoji to pick from with “+”, and to choose quick reactions from.</summary>
    public static readonly IReadOnlyList<string> Picker = new[]
    {
        "❤️", "😂", "😮", "😢", "😡", "👍", "🔥", "😍", "🥰", "😘", "😊", "😁", "🤣", "😅", "😭", "🥺",
        "😎", "🤔", "🙄", "😴", "🤯", "😱", "🥳", "😇", "😈", "💀", "🤡", "👀", "👏", "🙌", "🙏", "💪",
        "👎", "👌", "✌️", "🤝", "💯", "✨", "🎉", "💔", "💕", "💙", "💚", "💜", "🖤", "🤍", "⭐", "⚡",
        "✅", "❌", "❓", "‼️", "😬", "🫠", "🫡", "🤗", "🤩", "😤", "🤤", "🤪", "😜", "🐐", "🍕", "⚽",
    };

    /// <summary>One emoji as a reaction may carry it; null if it isn't a single short emoji.</summary>
    public static string? Clean(string? emoji)
    {
        if (emoji == null) return null;
        string text = emoji.Trim();
        if (text.Length is 0 or > 16 || text.Any(c => char.IsControl(c) || char.IsWhiteSpace(c) || SharingGuards.IsUnsafeFormatChar(c, allowZwj: true))) return null;
        if (new StringInfo(text).LengthInTextElements != 1) return null;
        // Letters and digits aren't reactions (a keycap emoji starts with a digit but goes on with a combining mark).
        if (text.Length == 1 && char.IsLetterOrDigit(text[0])) return null;
        if (char.IsLetter(text, 0)) return null;
        // Block ASCII punctuation + excessive combining marks (Zalgo spoof reactions).
        if (text[0] < 0x80 && char.IsPunctuation(text[0]) && text.Length > 3) return null;
        return text;
    }

    /// <summary>The quick reactions as saved, cleaned and filled up to <see cref="QuickCount"/> with the defaults.</summary>
    public static List<string> Quick(IEnumerable<string>? saved)
    {
        var quick = new List<string>();
        foreach (string emoji in saved ?? Enumerable.Empty<string>())
            if (Clean(emoji) is { } clean && !quick.Contains(clean) && quick.Count < QuickCount) quick.Add(clean);
        foreach (string emoji in Defaults)
            if (quick.Count < QuickCount && !quick.Contains(emoji)) quick.Add(emoji);
        return quick;
    }
}

/// <summary>GIFs in the chat: a message carries the link to the GIF, its picture is fetched by whoever shows it.</summary>
public static class ChatGif
{
    /// <summary>The longest link a GIF message may have.</summary>
    public const int MaxUrl = 600;

    static readonly HashSet<string> TrustedHosts = new(StringComparer.OrdinalIgnoreCase)
    {
        "media.giphy.com", "media0.giphy.com", "media1.giphy.com", "media2.giphy.com", "media3.giphy.com", "media4.giphy.com",
        "i.giphy.com",
        "media.tenor.com", "c.tenor.com", "media1.tenor.com", "media2.tenor.com",
    };

    /// <summary>True if <paramref name="host"/> is an allowlisted GIPHY or Tenor GIF CDN host (HOLM-SEC-008).</summary>
    public static bool IsTrustedHost(string? host) => !string.IsNullOrEmpty(host) && TrustedHosts.Contains(host.TrimEnd('.'));

    /// <summary>The link as it may travel: https on a trusted GIF CDN host, no spaces or control characters, not too long; null otherwise.</summary>
    public static string? Clean(string? url)
    {
        if (url == null) return null;
        string text = url.Trim();
        if (text.Length is 0 or > MaxUrl || text.Any(c => char.IsControl(c) || char.IsWhiteSpace(c))) return null;
        if (!Uri.TryCreate(text, UriKind.Absolute, out var uri) || uri.Scheme != Uri.UriSchemeHttps || uri.HostNameType != UriHostNameType.Dns || !uri.IsDefaultPort) return null;
        if (!string.IsNullOrEmpty(uri.UserInfo) || !IsTrustedHost(uri.Host)) return null;
        return uri.AbsoluteUri;
    }

    /// <summary>
    /// Whether a typed or pasted text is a link to a GIF on GIPHY or Tenor (turned into the CDN link of the picture
    /// where that is possible). Arbitrary third-party hosts are rejected to prevent SSRF and IP disclosure.
    /// </summary>
    public static string? FromTyped(string? text)
    {
        if (text == null) return null;
        string trimmed = text.Trim();
        if (trimmed.Length is 0 or > MaxUrl || trimmed.Any(c => char.IsControl(c) || char.IsWhiteSpace(c))) return null;
        if (!Uri.TryCreate(trimmed, UriKind.Absolute, out var uri) || uri.Scheme != Uri.UriSchemeHttps || uri.HostNameType != UriHostNameType.Dns || !uri.IsDefaultPort) return null;
        if (!string.IsNullOrEmpty(uri.UserInfo)) return null;
        string host = uri.Host.ToLowerInvariant();
        string path = uri.AbsolutePath;
        // giphy.com/gifs/some-words-ID  or  giphy.com/gifs/ID  →  the picture itself
        if (host is "giphy.com" or "www.giphy.com" && path.StartsWith("/gifs/", StringComparison.Ordinal))
        {
            string last = path.TrimEnd('/').Split('/')[^1];
            string id = last.Contains('-') ? last[(last.LastIndexOf('-') + 1)..] : last;
            if (id.Length is > 4 and < 40 && id.All(char.IsLetterOrDigit)) return Clean($"https://media.giphy.com/media/{id}/giphy.gif");
            return null;
        }
        return Clean(trimmed);
    }
}

public enum ChatState { Sending, Sent, Failed, Received }

/// <summary>One message in a conversation. <see cref="Sent"/> is a Unix time.</summary>
public sealed class FriendMessage
{
    public string Id { get; set; } = "";
    public bool Mine { get; set; }
    public string Text { get; set; } = "";
    public long Sent { get; set; }
    public ChatState State { get; set; }
    /// <summary>Our reaction to the message (an emoji), if any.</summary>
    public string? MyReaction { get; set; }
    /// <summary>The friend's reaction to the message, if any.</summary>
    public string? TheirReaction { get; set; }
    /// <summary>The link to the GIF this message is; <see cref="Text"/> holds it too, for Holm before 1.9.2.</summary>
    public string? Gif { get; set; }
    /// <summary>In a group chat: the sender's public key (ours on our own messages).</summary>
    public string? SenderKey { get; set; }
    /// <summary>In a group chat: the sender's name when the message came.</summary>
    public string? SenderName { get; set; }
    /// <summary>In a group chat: each member's reaction, by their public key (ours too).</summary>
    public Dictionary<string, string>? GroupReactions { get; set; }
    /// <summary>The text was changed after it was sent.</summary>
    public bool Edited { get; set; }
}

/// <summary>
/// The conversations with friends, by their public key, and with groups (by <see cref="GroupKey"/>), and which have
/// unread messages. On disk the history is encrypted (AES-256-GCM, <see cref="ChatCrypto"/>) once we have a friend
/// identity to make the key from. UI thread only.
/// </summary>
public sealed class ChatStore : IDisposable
{
    /// <summary>Older messages are dropped: a notch chat, not an archive.</summary>
    public const int Keep = 300;
    /// <summary>Hard upper bound on total saved groups so a malicious friend cannot bloat chats.json.</summary>
    public const int MaxGroups = 64;
    /// <summary>A group's conversation is kept under this and its id, beside the friends' public keys.</summary>
    public const string GroupKeyPrefix = "group:";
    const int KeepLeft = 500;

    public static string GroupKey(string groupId) => GroupKeyPrefix + groupId;

    public static bool IsGroupKey(string key) => key.StartsWith(GroupKeyPrefix, StringComparison.Ordinal);

    readonly string? _path;
    readonly Func<byte[]?>? _storageKey;
    readonly TimeSpan? _saveDebounce;
    readonly Action<Action>? _scheduleUi;
    readonly object _saveTimerGate = new();
    System.Threading.Timer? _saveTimer;
    bool _dirty, _disposed;
    bool _locked;
    Data _data = new();

    /// <summary>A message or group was added or changed; the friend's key, or the group's (<see cref="GroupKey"/>).</summary>
    public event Action<string>? Changed;

    /// <param name="path">Where the history is kept; null keeps it in memory only (snapshots, tests).</param>
    /// <param name="storageKey">
    /// The 32-byte key to encrypt the file with (<see cref="ChatCrypto.DeriveStorageKey"/>), asked for on every save, so a
    /// new identity (the Holm account's, say) re-encrypts the history; null while there is none: the file stays plain.
    /// </param>
    /// <param name="saveDebounce">
    /// Optional debounce interval for high-frequency saves (null saves immediately, e.g. in tests).
    /// When set, <paramref name="scheduleUi"/> dispatches the deferred save onto the UI thread, and <see cref="Flush"/>
    /// or <see cref="Dispose"/> writes immediately.
    /// </param>
    public ChatStore(string? path, Func<byte[]?>? storageKey = null, TimeSpan? saveDebounce = null, Action<Action>? scheduleUi = null)
    {
        _path = path;
        _storageKey = storageKey;
        _saveDebounce = saveDebounce is { Ticks: > 0 } ? saveDebounce : null;
        _scheduleUi = scheduleUi;
        if (path == null || !File.Exists(path)) return;
        SecurityGuards.SetPrivatePermissions(path);
        string raw;
        try { raw = File.ReadAllText(path); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            Diag.Log("Chats unreadable, starting empty: " + ex.Message);
            return;
        }
        bool encrypted = raw.StartsWith(ChatCrypto.StorageHeader, StringComparison.Ordinal);
        string? json = raw;
        if (encrypted)
        {
            if (StorageKey() is not { } key)
            {
                _locked = true;
                Diag.Log("Chats are encrypted and no friend identity is ready yet; keeping file untouched");
                return;
            }
            json = ChatCrypto.DecryptStorage(key, raw);
            if (json == null)
            {
                BackupCorrupt(path, "Chats encrypted for another friend identity or damaged, kept as chats.json.corrupt; starting empty");
                return;
            }
        }
        try { _data = JsonSerializer.Deserialize<Data>(json, Json) ?? new Data(); }
        catch (JsonException ex)
        {
            Diag.Log("Chats unreadable, starting empty: " + ex.Message);
            _data = new Data();
            return;
        }
        NormalizeLoadedData(_data);
        if (!encrypted && StorageKey() != null) SaveNow(); // the plain history of an older Holm: encrypted from now on
    }

    static void NormalizeLoadedData(Data data)
    {
        if (data.Groups.Count > MaxGroups)
            data.Groups.RemoveRange(MaxGroups, data.Groups.Count - MaxGroups);
        if (data.LeftGroups.Count > KeepLeft)
            data.LeftGroups.RemoveRange(0, data.LeftGroups.Count - KeepLeft);
        foreach (var group in data.Groups)
        {
            foreach (var member in group.Members)
                if (SharingGuards.TryCanonicalizeP256Key(member.Key, out string canon)) member.Key = canon;
            for (int i = 0; i < group.Gone.Count; i++)
                if (SharingGuards.TryCanonicalizeP256Key(group.Gone[i], out string canon)) group.Gone[i] = canon;
        }
    }

    /// <summary>The key to encrypt with, if there is one and it's a proper 32-byte key.</summary>
    byte[]? StorageKey() => _storageKey?.Invoke() is { Length: 32 } key ? key : null;

    /// <summary>Whether the history goes to disk encrypted (we have a friend identity to make its key from).</summary>
    public bool IsEncryptedAtRest => !_locked && StorageKey() != null;

    /// <summary>Whether an encrypted chats.json on disk is waiting for an identity key before writes may overwrite it.</summary>
    public bool IsLocked => _locked;

    /// <summary>
    /// Called once our friend identity becomes available or changes (e.g. account sign-in): unlocks an encrypted file
    /// that couldn't be opened before, migrates a legacy plaintext file, or re-encrypts history under the new identity.
    /// </summary>
    public void RefreshEncryption()
    {
        if (_path == null || StorageKey() is not { } key) return;
        if (_locked)
        {
            if (!File.Exists(_path))
            {
                _locked = false;
                if (_data.Chats.Count > 0 || _data.Groups.Count > 0) Save();
                return;
            }
            string raw;
            try { raw = File.ReadAllText(_path); }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return; }
            bool encrypted = raw.StartsWith(ChatCrypto.StorageHeader, StringComparison.Ordinal);
            string? json = encrypted ? ChatCrypto.DecryptStorage(key, raw) : raw;
            Data? loaded = null;
            if (json != null)
            {
                try { loaded = JsonSerializer.Deserialize<Data>(json, Json) ?? new Data(); }
                catch (JsonException) { }
            }
            if (loaded == null)
            {
                BackupCorrupt(_path, "Chats encrypted for another friend identity or damaged, kept as chats.json.corrupt; starting empty");
                _locked = false;
                SaveNow();
                return;
            }
            NormalizeLoadedData(loaded);
            bool hadMemory = MergeMemoryInto(loaded);
            _data = loaded;
            _locked = false;
            if (hadMemory || !encrypted) SaveNow();
            foreach (string conversation in _data.Chats.Keys.Concat(_data.Groups.Select(g => GroupKey(g.Id))).Distinct().ToList())
                Changed?.Invoke(conversation);
            return;
        }
        if (File.Exists(_path) || _data.Chats.Count > 0 || _data.Groups.Count > 0) SaveNow();
    }

    bool MergeMemoryInto(Data target)
    {
        bool changed = false;
        foreach (var (key, messages) in _data.Chats)
        {
            if (!target.Chats.TryGetValue(key, out var list)) target.Chats[key] = list = new List<FriendMessage>();
            foreach (var message in messages)
            {
                if (list.Any(m => m.Id == message.Id)) continue;
                if (list.Count >= Keep) list.RemoveRange(0, list.Count - Keep + 1);
                int at = list.Count;
                while (at > 0 && list[at - 1].Sent > message.Sent) at--;
                list.Insert(at, message);
                changed = true;
            }
        }
        foreach (var (key, count) in _data.Unread)
            if (count > 0) { target.Unread[key] = target.Unread.GetValueOrDefault(key) + count; changed = true; }
        foreach (var group in _data.Groups)
        {
            if (target.Groups.All(g => g.Id != group.Id) && !target.LeftGroups.Contains(group.Id))
            {
                target.Groups.Add(group);
                changed = true;
            }
        }
        foreach (string left in _data.LeftGroups)
        {
            if (!target.LeftGroups.Contains(left)) { target.LeftGroups.Add(left); changed = true; }
            if (target.Groups.RemoveAll(g => g.Id == left) > 0) changed = true;
            target.Chats.Remove(GroupKey(left));
            target.Unread.Remove(GroupKey(left));
        }
        if (target.LeftGroups.Count > KeepLeft) target.LeftGroups.RemoveRange(0, target.LeftGroups.Count - KeepLeft);
        return changed;
    }

    // ── group chats ──

    public IReadOnlyList<ChatGroup> Groups => _data.Groups;

    public ChatGroup? GetGroup(string groupId) => _data.Groups.FirstOrDefault(g => g.Id == groupId);

    /// <summary>Whether we left this group: a member list from it doesn't bring us back.</summary>
    public bool HasLeft(string groupId) => _data.LeftGroups.Contains(groupId);

    /// <summary>Adds the group, or puts this one in place of the one with its id. Returns false when <see cref="MaxGroups"/> is reached.</summary>
    public bool TrySaveGroup(ChatGroup group)
    {
        int at = _data.Groups.FindIndex(g => g.Id == group.Id);
        if (at >= 0) _data.Groups[at] = group;
        else
        {
            if (_data.Groups.Count >= MaxGroups) return false;
            _data.Groups.Add(group);
        }
        Save();
        Changed?.Invoke(GroupKey(group.Id));
        return true;
    }

    /// <summary>Adds the group, or puts this one in place of the one with its id.</summary>
    public void SaveGroup(ChatGroup group) => TrySaveGroup(group);

    /// <summary>We left the group: it goes with its conversation, and it is remembered as left.</summary>
    public void LeaveGroup(string groupId)
    {
        string key = GroupKey(groupId);
        _data.Groups.RemoveAll(g => g.Id == groupId);
        _data.Chats.Remove(key);
        _data.Unread.Remove(key);
        if (!_data.LeftGroups.Contains(groupId)) _data.LeftGroups.Add(groupId);
        if (_data.LeftGroups.Count > KeepLeft) _data.LeftGroups.RemoveRange(0, _data.LeftGroups.Count - KeepLeft);
        SaveNow();
        Changed?.Invoke(key);
    }

    /// <summary>
    /// Sets a member's reaction to a group message (null takes it away); <paramref name="mine"/> when it's ours. False
    /// if there is no such message or nothing changed.
    /// </summary>
    public bool SetGroupReaction(string groupId, string messageId, string reactorKey, bool mine, string? emoji)
    {
        string key = GroupKey(groupId);
        if (Find(key, messageId) is not { } message) return false;
        string? clean = ChatReaction.Clean(emoji);
        bool changed;
        if (clean == null) changed = message.GroupReactions?.Remove(reactorKey) == true;
        else
        {
            message.GroupReactions ??= new Dictionary<string, string>(StringComparer.Ordinal);
            if (!message.GroupReactions.ContainsKey(reactorKey) && message.GroupReactions.Count >= ChatGroup.MaxMembers) return false;
            changed = !message.GroupReactions.TryGetValue(reactorKey, out var before) || before != clean;
            message.GroupReactions[reactorKey] = clean;
        }
        if (message.GroupReactions is { Count: 0 }) message.GroupReactions = null;
        if (mine && message.MyReaction != clean) { message.MyReaction = clean; changed = true; }
        if (!changed) return false;
        Save();
        Changed?.Invoke(key);
        return true;
    }

    /// <summary>
    /// A new text for a message that was sent already, marked edited. Only its author may: <paramref name="byMe"/> for
    /// our own (from this PC or another of ours), else <paramref name="authorKey"/> must be who wrote it (the friend in
    /// a 1:1 chat, where any of theirs counts; the member in a group). A GIF stays a GIF. False if nothing changed.
    /// </summary>
    public bool Edit(string key, string id, string newText, bool byMe, string? authorKey = null)
    {
        if (ChatText.Clean(newText) is not { } clean || Find(key, id) is not { } message || message.Gif != null) return false;
        if (message.Mine != byMe) return false;
        if (!byMe && IsGroupKey(key) && (string.IsNullOrEmpty(authorKey) || message.SenderKey != authorKey)) return false;
        if (message.Text == clean) return false;
        message.Text = clean;
        message.Edited = true;
        Save();
        Changed?.Invoke(key);
        return true;
    }

    static void BackupCorrupt(string path, string logMessage)
    {
        Diag.Log(logMessage);
        try
        {
            File.Copy(path, path + ".corrupt", overwrite: true);
            SecurityGuards.SetPrivatePermissions(path + ".corrupt");
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }

    public IReadOnlyList<FriendMessage> With(string key) => _data.Chats.TryGetValue(key, out var list) ? list : Array.Empty<FriendMessage>();

    public FriendMessage? Last(string key) => _data.Chats.TryGetValue(key, out var list) && list.Count > 0 ? list[^1] : null;

    public int Unread(string key) => _data.Unread.TryGetValue(key, out int n) ? n : 0;

    public int UnreadTotal => _data.Unread.Values.Sum();

    /// <summary>Adds a message; false if one with its id is there already (a note can come twice).</summary>
    public bool Add(string key, FriendMessage message, bool unread)
    {
        if (!_data.Chats.TryGetValue(key, out var list)) _data.Chats[key] = list = new List<FriendMessage>();
        if (list.Any(m => m.Id == message.Id)) return false;
        // The oldest go first, before the new one is placed: a sender with a slow clock mustn't lose its message at once.
        if (list.Count >= Keep) list.RemoveRange(0, list.Count - Keep + 1);
        // A message from a while ago (Holm was closed) goes where it belongs in time, after those of the same second.
        int at = list.Count;
        while (at > 0 && list[at - 1].Sent > message.Sent) at--;
        list.Insert(at, message);
        if (unread) _data.Unread[key] = Unread(key) + 1;
        Save();
        Changed?.Invoke(key);
        return true;
    }

    public void SetState(string key, string id, ChatState state)
    {
        if (With(key).FirstOrDefault(m => m.Id == id) is not { } message || message.State == state) return;
        message.State = state;
        Save();
        Changed?.Invoke(key);
    }

    /// <summary>
    /// Sets our reaction (<paramref name="mine"/>) or the friend's on a message; null takes it away. False if there is
    /// no such message or nothing changed.
    /// </summary>
    public bool SetReaction(string key, string id, bool mine, string? emoji)
    {
        if (With(key).FirstOrDefault(m => m.Id == id) is not { } message) return false;
        string? clean = ChatReaction.Clean(emoji);
        if ((mine ? message.MyReaction : message.TheirReaction) == clean) return false;
        if (mine) message.MyReaction = clean;
        else message.TheirReaction = clean;
        Save();
        Changed?.Invoke(key);
        return true;
    }

    public FriendMessage? Find(string key, string id) => With(key).FirstOrDefault(m => m.Id == id);

    public void MarkRead(string key)
    {
        if (!_data.Unread.Remove(key)) return;
        Save();
        Changed?.Invoke(key);
    }

    /// <summary>A friend was removed: their conversation goes too.</summary>
    public void Forget(string key)
    {
        bool had = _data.Chats.Remove(key) | _data.Unread.Remove(key);
        if (!had) return;
        SaveNow();
        Changed?.Invoke(key);
    }

    void Save()
    {
        if (_path == null || AppSettings.ReadOnly || _locked) return;
        if (_saveDebounce is not { } delay)
        {
            SaveNow();
            return;
        }
        _dirty = true;
        lock (_saveTimerGate)
        {
            if (_disposed) return;
            _saveTimer ??= new System.Threading.Timer(_ => OnSaveTimer(), null, System.Threading.Timeout.InfiniteTimeSpan, System.Threading.Timeout.InfiniteTimeSpan);
            _saveTimer.Change(delay, System.Threading.Timeout.InfiniteTimeSpan);
        }
    }

    void OnSaveTimer()
    {
        if (_scheduleUi != null) _scheduleUi(Flush);
        else Flush();
    }

    /// <summary>Writes any debounced changes immediately.</summary>
    public void Flush()
    {
        lock (_saveTimerGate)
        {
            _saveTimer?.Change(System.Threading.Timeout.InfiniteTimeSpan, System.Threading.Timeout.InfiniteTimeSpan);
        }
        if (!_dirty) return;
        SaveNow();
    }

    void SaveNow()
    {
        _dirty = false;
        if (_path == null || AppSettings.ReadOnly || _locked) return;
        try
        {
            string? dir = Path.GetDirectoryName(_path);
            if (!string.IsNullOrEmpty(dir) && string.Equals(Path.GetFullPath(dir), Path.GetFullPath(Diag.Folder), StringComparison.OrdinalIgnoreCase))
                SecurityGuards.EnsurePrivateDirectory(dir);
            string json = JsonSerializer.Serialize(_data, Json);
            SecurityGuards.WritePrivateFile(_path, StorageKey() is { } key ? ChatCrypto.EncryptStorage(key, json) : json);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            Diag.Log("Couldn't save chats: " + ex.Message);
        }
    }

    public void Dispose()
    {
        lock (_saveTimerGate)
        {
            if (_disposed) return;
            _disposed = true;
            _saveTimer?.Dispose();
            _saveTimer = null;
        }
        Flush();
    }

    static readonly JsonSerializerOptions Json = new() { Converters = { new JsonStringEnumConverter() } };

    sealed class Data
    {
        public Dictionary<string, List<FriendMessage>> Chats { get; set; } = new();
        public Dictionary<string, int> Unread { get; set; } = new();
        public List<ChatGroup> Groups { get; set; } = new();
        public List<string> LeftGroups { get; set; } = new();
    }
}
