using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using WinNotch.Sharing;

namespace WinNotch;

/// <summary>Files waiting for a friend whose Holm wasn't running. Saved with the settings, so they survive a restart.</summary>
internal sealed class QueuedSend
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
    public string FriendKey { get; set; } = "";
    public string FriendName { get; set; } = "";
    /// <summary>What to send. Files Holm made (a folder's ZIP, a beamed text) were moved to <see cref="SendLater.Folder"/>.</summary>
    public List<string> Paths { get; set; } = new();
    public bool Text { get; set; }
    public DateTime QueuedUtc { get; set; }
    public DateTime? AskedUtc { get; set; }
    public DateTime? NotedUtc { get; set; }
}

/// <summary>
/// When to look for a friend who is offline, and for how long. Their Holm only says it's running when asked, and
/// every question is a note on the inbox server (a few hundred a day are allowed): so ask every 15 minutes for the
/// first two hours, then hourly; and every six hours leave a note that something waits (which a Holm 1.7 answers
/// as soon as it starts, even hours later). After a week it's given up.
/// </summary>
internal static class SendLater
{
    public static readonly TimeSpan GiveUpAfter = TimeSpan.FromDays(7);
    public static readonly TimeSpan NoteEvery = TimeSpan.FromHours(6);
    /// <summary>
    /// Where queued files wait: in Holm's private data folder, so they survive a restart (the runtime folder on Linux,
    /// <c>$XDG_RUNTIME_DIR</c>, is emptied at log-out).
    /// </summary>
    public static string Folder
    {
        get
        {
            string folder = Path.Combine(Diag.Folder, "Later");
            SecurityGuards.EnsurePrivateDirectory(Diag.Folder);
            SecurityGuards.EnsurePrivateDirectory(folder);
            return folder;
        }
    }

    /// <summary>Where versions before this one kept them (a temp folder).</summary>
    static string LegacyFolder => SecurityGuards.GetPrivateTempDirectory("Later");

    /// <summary>A queue id is a GUID in "N" form; anything else never names a folder to delete or move into.</summary>
    public static bool IsSafeId(string? id) => id != null && Guid.TryParseExact(id, "N", out _);

    /// <summary>
    /// Moves queued files that older versions left in the temp folder into <see cref="Folder"/> and points the queue at
    /// them (a link is not followed, a queue entry without a safe id is left alone). True when the queue changed and
    /// should be saved.
    /// </summary>
    public static bool MigrateLegacyPaths(List<QueuedSend> queue, string? legacyFolder = null)
    {
        if (queue.Count == 0) return false;
        bool changed = false;
        string legacy = legacyFolder ?? LegacyFolder;
        string target = Folder;
        if (Path.GetFullPath(legacy).TrimEnd(Path.DirectorySeparatorChar).Equals(Path.GetFullPath(target).TrimEnd(Path.DirectorySeparatorChar), StringComparison.Ordinal))
            return false;
        foreach (QueuedSend send in queue)
        {
            if (!IsSafeId(send.Id)) continue;
            for (int i = 0; i < send.Paths.Count; i++)
            {
                string path = send.Paths[i];
                try
                {
                    if (!IsHolmsOwn(path, legacy) || !File.Exists(path) || SecurityGuards.IsLink(path)) continue;
                    string own = Path.Combine(target, send.Id);
                    SecurityGuards.EnsurePrivateDirectory(own);
                    string moved = FileTransfer.UniquePath(own, Path.GetFileName(path));
                    File.Move(path, moved, overwrite: false);
                    SecurityGuards.SetPrivatePermissions(moved);
                    send.Paths[i] = moved;
                    changed = true;
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException) { }
            }
        }
        return changed;
    }

    public static TimeSpan AskEvery(TimeSpan waited) => waited < TimeSpan.FromHours(2) ? TimeSpan.FromMinutes(15) : TimeSpan.FromHours(1);

    public static bool Expired(QueuedSend send, DateTime now) => now - send.QueuedUtc >= GiveUpAfter;

    public static bool AskDue(QueuedSend send, DateTime now)
        => send.AskedUtc is not { } asked || now - asked >= AskEvery(now - send.QueuedUtc) || now < asked;

    public static bool NoteDue(QueuedSend send, DateTime now)
        => send.NotedUtc is not { } noted || now - noted >= NoteEvery || now < noted;

    /// <summary>How long until something is due for any of them; null when nothing waits.</summary>
    public static TimeSpan? NextLook(IEnumerable<QueuedSend> queue, DateTime now)
    {
        TimeSpan? next = null;
        foreach (var send in queue)
        {
            var times = new List<TimeSpan>
            {
                send.QueuedUtc + GiveUpAfter - now,
                (send.AskedUtc ?? DateTime.MinValue) + AskEvery(now - send.QueuedUtc) - now,
                (send.NotedUtc ?? DateTime.MinValue) + NoteEvery - now,
            };
            var soonest = times.Min();
            if (soonest < TimeSpan.Zero) soonest = TimeSpan.Zero;
            if (next == null || soonest < next) next = soonest;
        }
        return next;
    }

    /// <summary>"Holiday photos.zip", "3 files", "a text".</summary>
    public static string Describe(QueuedSend send)
        => send.Text ? "a text" : send.Paths.Count == 1 ? Path.GetFileName(send.Paths[0]) : $"{send.Paths.Count} files";

    /// <summary>Whether a path is one Holm made for sending (and so may move and delete).</summary>
    public static bool IsHolmsOwn(string path, string tempFolder)
    {
        string root = Path.GetFullPath(tempFolder).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
        return Path.GetFullPath(path).StartsWith(root, OperatingSystem.IsWindows() ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal);
    }
}
