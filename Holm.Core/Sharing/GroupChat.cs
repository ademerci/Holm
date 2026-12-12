using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

namespace WinNotch.Sharing;

// Group chats: up to 16 friends in one conversation, without a server of our own. A group message is a sealed friend
// note like any chat message, posted to the inbox of each member, so it is end-to-end encrypted pair by pair (ECDH
// P-256 + AES-256-GCM, see FriendNotes) and a member's Holm proves who sent it. The member list travels in
// "group-invite" notes; anyone in the group may add friends of theirs, nobody can take someone else out (a member
// leaves on their own), so the lists of all members only ever grow towards the same set.

/// <summary>One member of a group chat: enough to seal a note for them and leave it in their inbox.</summary>
public sealed class GroupMember
{
    public string Key { get; set; } = "";
    public string Name { get; set; } = "";
    public string Topic { get; set; } = "";
    public string? Server { get; set; }

    public Friend ToFriend() => new() { Key = Key, Name = Name, Topic = Topic, Server = Server };

    public static GroupMember FromFriend(Friend friend) => new() { Key = friend.Key, Name = friend.Name, Topic = friend.Topic, Server = friend.Server };

    /// <summary>Whether this member has a valid P-256 public key, inbox topic and safe public server URL.</summary>
    public bool IsValid()
    {
        if (!SharingGuards.IsValidTopic(Topic) || !SharingGuards.TryCanonicalizeP256Key(Key, out _))
            return false;
        if (Server != null)
        {
            string normalized = FriendIdentity.NormalizeServer(Server);
            if (normalized.Length > 200 || !SharingGuards.IsSafeInboxServerUri(normalized, allowLoopbackWhenTesting: true)) return false;
        }
        return true;
    }
}

/// <summary>A group chat, as this PC knows it. Kept with the chat history (chats.json).</summary>
public sealed class ChatGroup
{
    public const int MaxName = 40;
    public const int MaxMembers = 16;

    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    /// <summary>The colour of the group's picture, "#RRGGBB"; null for the one its name gives.</summary>
    public string? Color { get; set; }
    /// <summary>Goes up with every change a member sends around; a name or colour from an older one is ignored.</summary>
    public int Version { get; set; } = 1;
    public List<GroupMember> Members { get; set; } = new();
    /// <summary>Members who left: an older member list from someone who missed it doesn't bring them back.</summary>
    public List<string> Gone { get; set; } = new();
    public long Created { get; set; }

    public bool Has(string key) => Members.Any(m => m.Key == key);

    public GroupMember? Member(string key) => Members.FirstOrDefault(m => m.Key == key);

    public static string? CleanName(string? name) => FriendProfile.CleanText(name, MaxName);

    public static string NewId() => Guid.NewGuid().ToString("N");

    public static bool IsId(string? id) => Guid.TryParseExact(id, "N", out _);
}

/// <summary>One "group-invite" note's worth of a group: its name and a share of its members.</summary>
public sealed record GroupInvitePart(string Id, string Name, string? Color, int Version, int Index, int Count, IReadOnlyList<GroupMember> Members);

/// <summary>
/// The member list as it travels: a P-256 key alone is 122 characters, so 16 members don't fit one 4 KB note. The list
/// goes in as few parts as it takes, each a note of its own, and the receiver puts them together.
/// </summary>
public static class GroupInvite
{
    /// <summary>
    /// The most UTF-8 bytes of one part's JSON: the note carries them as base64 and, sealed, has to stay under the
    /// inbox server's 4 KB message size, also with the longest sender name.
    /// </summary>
    public const int MaxPartBytes = 1600;

    internal static bool IsValidTopic(string topic) => SharingGuards.IsValidTopic(topic);

    static readonly JsonSerializerOptions Json = new()
    {
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
        Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
    };

    sealed class Dto
    {
        [JsonPropertyName("id")] public string? Id { get; set; }
        [JsonPropertyName("n")] public string? Name { get; set; }
        [JsonPropertyName("c")] public string? Color { get; set; }
        [JsonPropertyName("v")] public int Version { get; set; }
        [JsonPropertyName("p")] public int Index { get; set; }
        [JsonPropertyName("q")] public int Count { get; set; }
        [JsonPropertyName("m")] public List<MemberDto>? Members { get; set; }
    }

    sealed class MemberDto
    {
        [JsonPropertyName("k")] public string? Key { get; set; }
        [JsonPropertyName("n")] public string? Name { get; set; }
        [JsonPropertyName("t")] public string? Topic { get; set; }
        [JsonPropertyName("s")] public string? Server { get; set; }
    }

    /// <summary>The group's member list in parts of at most <see cref="MaxPartBytes"/>, each one note's text.</summary>
    public static List<string> Parts(ChatGroup group)
    {
        var shares = new List<List<MemberDto>>();
        var share = new List<MemberDto>();
        foreach (var member in group.Members)
        {
            var dto = new MemberDto { Key = member.Key, Name = Fit(member.Name, 120), Topic = member.Topic, Server = member.Server };
            share.Add(dto);
            if (share.Count > 1 && Size(group, share) > MaxPartBytes)
            {
                share.RemoveAt(share.Count - 1);
                shares.Add(share);
                share = new List<MemberDto> { dto };
            }
        }
        if (share.Count > 0) shares.Add(share);
        return shares.Select((members, i) => JsonSerializer.Serialize(DtoOf(group, members, i, shares.Count), Json)).ToList();
    }

    static Dto DtoOf(ChatGroup group, List<MemberDto> members, int index, int count) => new()
    {
        Id = group.Id, Name = Fit(group.Name, 160), Color = group.Color, Version = group.Version, Index = index, Count = count, Members = members,
    };

    /// <summary>The text cut between whole characters to at most this many bytes of UTF-8 (40 emoji families are 720).</summary>
    internal static string Fit(string text, int maxBytes)
    {
        if (Encoding.UTF8.GetByteCount(text) <= maxBytes) return text;
        var fitted = new StringBuilder();
        int bytes = 0;
        var elements = System.Globalization.StringInfo.GetTextElementEnumerator(text);
        while (elements.MoveNext())
        {
            string element = elements.GetTextElement();
            int size = Encoding.UTF8.GetByteCount(element);
            if (bytes + size > maxBytes) break;
            bytes += size;
            fitted.Append(element);
        }
        return fitted.ToString();
    }

    static int Size(ChatGroup group, List<MemberDto> members)
        => Encoding.UTF8.GetByteCount(JsonSerializer.Serialize(DtoOf(group, members, ChatGroup.MaxMembers, ChatGroup.MaxMembers), Json));

    /// <summary>One part as a note brought it, checked; null if anything in it is wrong.</summary>
    public static GroupInvitePart? ParsePart(string? json)
    {
        if (string.IsNullOrWhiteSpace(json) || Encoding.UTF8.GetByteCount(json) > MaxPartBytes) return null;
        try
        {
            var dto = JsonSerializer.Deserialize<Dto>(json, Json);
            if (dto == null || !ChatGroup.IsId(dto.Id) || ChatGroup.CleanName(dto.Name) is not { } name) return null;
            if (dto.Count is < 1 or > ChatGroup.MaxMembers || dto.Index < 0 || dto.Index >= dto.Count || dto.Version is < 1 or > GroupRules.MaxVersion) return null;
            if (dto.Members is not { Count: > 0 and <= ChatGroup.MaxMembers }) return null;
            var members = new List<GroupMember>();
            foreach (var m in dto.Members)
            {
                if (CleanMember(m) is not { } member) return null;
                if (members.All(x => x.Key != member.Key)) members.Add(member);
            }
            return new GroupInvitePart(dto.Id!, name, FriendProfile.CleanColor(dto.Color), dto.Version, dto.Index, dto.Count, members);
        }
        catch (JsonException) { return null; }
    }

    static GroupMember? CleanMember(MemberDto? m)
    {
        if (m?.Key == null || m.Topic == null || !SharingGuards.IsValidTopic(m.Topic)) return null;
        if (!SharingGuards.TryCanonicalizeP256Key(m.Key, out string canonicalKey)) return null;
        string? server = m.Server == null ? null : FriendIdentity.NormalizeServer(m.Server);
        if (server != null && (server.Length > 200 || !SharingGuards.IsSafeInboxServerUri(server, allowLoopbackWhenTesting: true))) return null;
        return new GroupMember { Key = canonicalKey, Name = FriendProfile.CleanText(m.Name, FriendProfile.MaxName) ?? "Friend", Topic = m.Topic, Server = server };
    }
}

/// <summary>
/// Puts the parts of member lists together, by sender, group and version; a list whose parts don't all come within a
/// few minutes is dropped. Bounded globally and per-sender so one peer cannot evict others. UI thread only.
/// </summary>
public sealed class GroupInviteAssembler
{
    static readonly TimeSpan Patience = TimeSpan.FromMinutes(10);
    const int MaxPending = 32;
    internal const int MaxPendingPerSender = 4;
    readonly Dictionary<string, (string SenderKey, GroupInvitePart?[] Parts, DateTime Since)> _pending = new(StringComparer.Ordinal);

    /// <summary>The whole group once its last part came (at once for a list of one part); null until then.</summary>
    public ChatGroup? Add(string senderKey, GroupInvitePart part, DateTime now)
    {
        if (SharingGuards.TryCanonicalizeP256Key(senderKey, out string canonicalSender)) senderKey = canonicalSender;
        foreach (string old in _pending.Where(p => now - p.Value.Since > Patience).Select(p => p.Key).ToList()) _pending.Remove(old);
        string key = $"{senderKey}|{part.Id}|{part.Version}";
        if (!_pending.TryGetValue(key, out var entry) || entry.Parts.Length != part.Count)
        {
            if (!_pending.ContainsKey(key))
            {
                var senderEntries = _pending.Where(p => p.Value.SenderKey == senderKey).OrderBy(p => p.Value.Since).ToList();
                if (senderEntries.Count >= MaxPendingPerSender)
                    _pending.Remove(senderEntries[0].Key);
                if (_pending.Count >= MaxPending)
                    _pending.Remove(_pending.OrderBy(p => p.Value.Since).First().Key);
            }
            entry = (senderKey, new GroupInvitePart?[part.Count], now);
        }
        entry.Parts[part.Index] = part;
        if (entry.Parts.Any(p => p == null))
        {
            _pending[key] = entry;
            return null;
        }
        _pending.Remove(key);
        var members = new List<GroupMember>();
        foreach (var member in entry.Parts.SelectMany(p => p!.Members))
            if (members.All(m => m.Key != member.Key) && members.Count < ChatGroup.MaxMembers) members.Add(member);
        if (members.Count < 2) return null;
        var first = entry.Parts[0]!;
        return new ChatGroup { Id = first.Id, Name = first.Name, Color = first.Color, Version = first.Version, Members = members };
    }
}

/// <summary>Who may change a group, and how a member list that came in goes together with the one we have.</summary>
public static class GroupRules
{
    public const int MaxVersion = 1_000_000;
    public const int MaxVersionJump = 100;

    /// <summary>
    /// The group as it should be kept after a member list came from <paramref name="senderKey"/>; null to ignore it.
    /// A new group needs a friend (or another PC of ours) who is in it with us; an update needs a member. An update only
    /// adds members, never removes one, and a new name or colour needs a newer version within bounded jumps.
    /// </summary>
    public static ChatGroup? Merge(ChatGroup? existing, ChatGroup incoming, string senderKey, string myKey, bool senderIsFriend, bool left, long now,
                                   Func<string, Friend?>? resolveKnownFriend = null)
    {
        if (SharingGuards.TryCanonicalizeP256Key(senderKey, out string canonSender)) senderKey = canonSender;
        if (SharingGuards.TryCanonicalizeP256Key(myKey, out string canonMe)) myKey = canonMe;
        if (incoming.Version is < 1 or > MaxVersion) return null;
        if (!incoming.Has(myKey) || !incoming.Has(senderKey) || left) return null;

        GroupMember ResolveMember(GroupMember m)
        {
            string key = SharingGuards.TryCanonicalizeP256Key(m.Key, out string ck) ? ck : m.Key;
            if (resolveKnownFriend?.Invoke(key) is { } known)
                return GroupMember.FromFriend(known);
            return new GroupMember { Key = key, Name = m.Name, Topic = m.Topic, Server = m.Server };
        }

        if (existing == null)
        {
            if (senderKey != myKey && !senderIsFriend) return null;
            return new ChatGroup
            {
                Id = incoming.Id,
                Name = incoming.Name,
                Color = incoming.Color,
                Version = incoming.Version,
                Members = incoming.Members.Take(ChatGroup.MaxMembers).Select(ResolveMember).ToList(),
                Gone = new List<string>(),
                Created = now,
            };
        }
        if (senderKey != myKey && !existing.Has(senderKey)) return null;
        // Prevent any member from freezing metadata permanently with Version = int.MaxValue.
        if (incoming.Version > existing.Version + MaxVersionJump) return null;
        var added = incoming.Members
            .Select(ResolveMember)
            .Where(m => !existing.Has(m.Key) && !existing.Gone.Contains(m.Key))
            .ToList();
        bool newer = incoming.Version > existing.Version;
        int room = ChatGroup.MaxMembers - existing.Members.Count;
        if (!newer && (added.Count == 0 || room <= 0)) return null;
        return new ChatGroup
        {
            Id = existing.Id,
            Name = newer ? incoming.Name : existing.Name,
            Color = newer ? incoming.Color : existing.Color,
            Version = Math.Max(existing.Version, incoming.Version),
            Members = existing.Members.Select(ResolveMember).Concat(added.Take(Math.Max(0, room))).ToList(),
            Gone = existing.Gone.ToList(),
            Created = existing.Created,
        };
    }

    /// <summary>A member left: they go from the list, and an older list doesn't bring them back. False if they weren't in it.</summary>
    public static bool Leave(ChatGroup group, string memberKey)
    {
        if (SharingGuards.TryCanonicalizeP256Key(memberKey, out string canon)) memberKey = canon;
        if (group.Members.RemoveAll(m => m.Key == memberKey || (SharingGuards.TryCanonicalizeP256Key(m.Key, out string mk) && mk == memberKey)) == 0) return false;
        if (!group.Gone.Contains(memberKey)) group.Gone.Add(memberKey);
        return true;
    }
}
