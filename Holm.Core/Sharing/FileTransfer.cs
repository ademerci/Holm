using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch.Sharing;

public sealed record ShareFile(string Name, long Size);

/// <summary>What the sender proposes. The receiver sees this before anything is written to disk.</summary>
/// <param name="IsText">A beamed text: one small UTF-8 file meant for the clipboard rather than Downloads.</param>
public sealed record ShareOffer(string Sender, IReadOnlyList<ShareFile> Files, bool IsText = false)
{
    public long TotalBytes => Files.Sum(f => f.Size);
}

/// <summary>
/// The conversation over a <see cref="SecureChannel"/>: the sender offers file names and sizes, the
/// receiver answers yes or no, and only after a yes do the bytes follow. The same protocol runs over
/// the local network and over the internet relay.
/// </summary>
public static class FileTransfer
{
    const byte Offer = 1, Answer = 2, Data = 3, Done = 4, Received = 5, Cancelled = 6;
    const int ChunkSize = 64 * 1024;
    public const int MaxFiles = 1000;
    public const long MaxTotalBytes = 100L * 1024 * 1024 * 1024;

    /// <summary>A beamed text is at most this big; anything larger is an ordinary file.</summary>
    public const long MaxTextBytes = 1024 * 1024;
    /// <summary>Maximum wait for the initial Offer frame after handshake.</summary>
    public static readonly TimeSpan OfferTimeout = TimeSpan.FromSeconds(10);
    /// <summary>Maximum idle wait for each Data/Done frame during an accepted transfer.</summary>
    public static readonly TimeSpan FrameIdleTimeout = TimeSpan.FromSeconds(30);

    // "Text" came with 1.7. Older Holm skips the field it doesn't know and saves the text as a file in Downloads.
    sealed record OfferDto(string Sender, List<FileDto> Files, bool? Text = null);
    sealed record FileDto(string Name, long Size);

    public sealed class SenderCancelledException : OperationCanceledException
    {
        public SenderCancelledException() : base("The sender cancelled the transfer before it was accepted.") { }
    }

    /// <summary>Offers the files, and sends them if the receiver accepts.</summary>
    /// <returns>True when the receiver accepted and confirmed everything arrived; false when they declined.</returns>
    /// <param name="text">The one file is a beamed text (see <see cref="ShareOffer.IsText"/>).</param>
    public static async Task<bool> SendAsync(SecureChannel channel, string sender, IReadOnlyList<string> paths,
                                             IProgress<double>? progress, CancellationToken ct, bool text = false)
    {
        if (paths.Count == 0 || paths.Count > MaxFiles) throw new ArgumentException("Send between 1 and 1000 files.", nameof(paths));
        var files = paths.Select(p => new FileDto(Path.GetFileName(p), new FileInfo(p).Length)).ToList();
        long total = 0;
        foreach (var file in files)
        {
            total = checked(total + file.Size);
            if (total > MaxTotalBytes) throw new IOException("That's more than 100 GB.");
        }

        if (text && (files.Count != 1 || total > MaxTextBytes)) throw new ArgumentException("A text is one small file.", nameof(paths));
        var offer = JsonSerializer.SerializeToUtf8Bytes(new OfferDto(CleanDisplayName(sender, 64), files, text ? true : null),
                                                        new JsonSerializerOptions { DefaultIgnoreCondition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingNull });
        await channel.SendAsync(Prefix(Offer, offer), ct).ConfigureAwait(false);

        byte[] answer;
        try { answer = await channel.ReceiveAsync(ct).ConfigureAwait(false); }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            // The receiver may still be looking at the offer. Tell them why the connection is closing.
            try
            {
                using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(2));
                await channel.SendAsync(new[] { Cancelled }, timeout.Token).ConfigureAwait(false);
            }
            catch { }
            throw;
        }
        if (answer.Length != 2 || answer[0] != Answer) throw new InvalidDataException("Unexpected answer.");
        if (answer[1] != 1) return false;

        long sent = 0;
        var frame = new byte[1 + ChunkSize];
        frame[0] = Data;
        progress?.Report(0);
        for (int i = 0; i < paths.Count; i++)
        {
            long remaining = files[i].Size; // exactly what was offered, even if the file changed meanwhile
            await using var input = new FileStream(paths[i], FileMode.Open, FileAccess.Read, FileShare.ReadWrite, ChunkSize, useAsync: true);
            while (remaining > 0)
            {
                int read = await input.ReadAsync(frame.AsMemory(1, (int)Math.Min(ChunkSize, remaining)), ct).ConfigureAwait(false);
                if (read == 0) throw new IOException($"{files[i].Name} got shorter while sending.");
                await channel.SendAsync(frame.AsMemory(0, 1 + read), ct).ConfigureAwait(false);
                remaining -= read;
                sent += read;
                progress?.Report(total == 0 ? 1 : (double)sent / total);
            }
        }
        await channel.SendAsync(new[] { Done }, ct).ConfigureAwait(false);

        var confirmation = await channel.ReceiveAsync(ct).ConfigureAwait(false);
        if (confirmation.Length != 1 || confirmation[0] != Received) throw new InvalidDataException("The receiver didn't confirm.");
        progress?.Report(1);
        return true;
    }

    /// <summary>
    /// Reads the offer, asks <paramref name="decide"/>, and on a yes saves the files into <paramref name="folder"/>.
    /// </summary>
    /// <returns>The saved paths, or null when declined.</returns>
    public static async Task<IReadOnlyList<string>?> ReceiveAsync(SecureChannel channel, Func<ShareOffer, Task<bool>> decide,
                                                                  string folder, IProgress<double>? progress, CancellationToken ct)
        => await ReceiveAsync(channel, (offer, _) => decide(offer), folder, progress, ct).ConfigureAwait(false);

    public static Task<IReadOnlyList<string>?> ReceiveAsync(SecureChannel channel,
                                                            Func<ShareOffer, CancellationToken, Task<bool>> decide,
                                                            string folder, IProgress<double>? progress, CancellationToken ct,
                                                            TimeSpan? initialOfferTimeout = null, TimeSpan? frameIdleTimeout = null)
        => ReceiveAsync(channel, decide, _ => folder, progress, ct, initialOfferTimeout, frameIdleTimeout);

    /// <summary>As above, with the folder chosen once the offer is known (a beamed text needn't land in Downloads).</summary>
    public static async Task<IReadOnlyList<string>?> ReceiveAsync(SecureChannel channel,
                                                                  Func<ShareOffer, CancellationToken, Task<bool>> decide,
                                                                  Func<ShareOffer, string> folderFor, IProgress<double>? progress, CancellationToken ct,
                                                                  TimeSpan? initialOfferTimeout = null, TimeSpan? frameIdleTimeout = null)
    {
        TimeSpan offerWait = initialOfferTimeout ?? OfferTimeout;
        TimeSpan frameWait = frameIdleTimeout ?? FrameIdleTimeout;
        if (offerWait <= TimeSpan.Zero || frameWait <= TimeSpan.Zero)
            throw new ArgumentOutOfRangeException(nameof(initialOfferTimeout), "Transfer timeouts must be positive.");

        byte[] first = await AwaitFrame(channel.ReceiveAsync(ct), offerWait, ct, "Timed out waiting for the transfer offer.").ConfigureAwait(false);
        var offer = ParseOfferFrame(first);
        string folder = folderFor(offer);

        // While the person decides, the sender may cancel: one read stays open for that. It is never cancelled
        // (cancelling a pending socket read isn't dependable on every system, and waiting for it left both sides
        // waiting for each other: the receiver for the read to stop, the sender for the answer). After a yes it
        // simply becomes the first read of the transfer.
        using var decisionLifetime = CancellationTokenSource.CreateLinkedTokenSource(ct);
        Task<bool> decision = decide(offer, decisionLifetime.Token);
        Task<byte[]>? pending = channel.ReceiveAsync(ct);
        if (await Task.WhenAny(decision, pending).ConfigureAwait(false) == pending)
        {
            decisionLifetime.Cancel();
            try { await decision.ConfigureAwait(false); } catch { }
            var frame = await pending.ConfigureAwait(false); // a dropped connection throws here
            if (IsCancellation(frame)) throw new SenderCancelledException();
            throw new InvalidDataException("Unexpected message while waiting for a file decision.");
        }

        bool accept;
        try { accept = await decision.ConfigureAwait(false); }
        catch { Forget(pending); throw; }

        if (accept && !HasRoom(folder, offer.TotalBytes))
        {
            Forget(pending);
            await channel.SendAsync(new[] { Answer, (byte)0 }, ct).ConfigureAwait(false);
            throw new IOException("Not enough free disk space.");
        }
        try { await channel.SendAsync(new[] { Answer, (byte)(accept ? 1 : 0) }, ct).ConfigureAwait(false); }
        catch { Forget(pending); throw; }
        if (!accept) { Forget(pending); return null; }

        // The open read gets the first frame after the answer; the rest are read one by one with an idle timeout.
        Task<byte[]> NextAsync()
        {
            if (pending != null)
            {
                var firstRead = pending;
                pending = null;
                return AwaitFrame(firstRead, frameWait, ct, "Timed out waiting for transfer data.");
            }
            return AwaitFrame(channel.ReceiveAsync(ct), frameWait, ct, "Timed out waiting for transfer data.");
        }

        if (SecurityGuards.IsLink(folder))
            throw new IOException("Refusing to write received files into a symlinked folder.");
        Directory.CreateDirectory(folder);
        var saved = new List<string>();
        long total = offer.TotalBytes, received = 0;
        string? current = null;
        progress?.Report(0);
        try
        {
            foreach (var file in offer.Files)
            {
                current = UniquePath(folder, file.Name);
                long remaining = file.Size;
                await using (var output = new FileStream(current, FileMode.CreateNew, FileAccess.Write, FileShare.None, ChunkSize, useAsync: true))
                {
                    while (remaining > 0)
                    {
                        var frame = await NextAsync().ConfigureAwait(false);
                        if (IsCancellation(frame)) throw new SenderCancelledException();
                        if (frame.Length < 2 || frame[0] != Data) throw new InvalidDataException("Expected file data.");
                        int length = frame.Length - 1;
                        if (length > remaining) throw new InvalidDataException("More data than offered.");
                        await output.WriteAsync(frame.AsMemory(1, length), ct).ConfigureAwait(false);
                        remaining -= length;
                        received += length;
                        progress?.Report(total == 0 ? 1 : (double)received / total);
                    }
                }
                MarkFromInternet(current);
                saved.Add(current);
                current = null;
            }

            var done = await NextAsync().ConfigureAwait(false);
            if (IsCancellation(done)) throw new SenderCancelledException();
            if (done.Length != 1 || done[0] != Done) throw new InvalidDataException("Expected the end of the transfer.");
            await channel.SendAsync(new[] { Received }, ct).ConfigureAwait(false);
            progress?.Report(1);
            return saved;
        }
        catch
        {
            Forget(pending); // not read yet if the first file couldn't be created
            // Never leave half-written or partial multi-file batch files behind.
            if (current != null) { try { File.Delete(current); } catch { } }
            foreach (string path in saved) { try { File.Delete(path); } catch { } }
            throw;
        }
    }

    static bool IsCancellation(byte[] frame) => frame.Length == 1 && frame[0] == Cancelled;

    /// <summary>A read nobody waits for any more: it ends when the connection closes, and its error is no news.</summary>
    static void Forget(Task<byte[]>? read) => read?.ContinueWith(t => _ = t.Exception, TaskScheduler.Default);

    /// <summary>Bounds one frame wait without relying on a started socket read honouring cancellation.</summary>
    static async Task<byte[]> AwaitFrame(Task<byte[]> read, TimeSpan timeout, CancellationToken ct, string timeoutMessage)
    {
        try { return await read.WaitAsync(timeout, ct).ConfigureAwait(false); }
        catch (TimeoutException ex)
        {
            Forget(read);
            throw new TimeoutException(timeoutMessage, ex);
        }
        catch
        {
            Forget(read);
            throw;
        }
    }

    /// <summary>The first frame of a transfer, checked: an Offer with a sane file list, or an exception.</summary>
    internal static ShareOffer ParseOfferFrame(byte[] frame)
    {
        if (frame.Length < 2 || frame[0] != Offer) throw new InvalidDataException("Expected an offer.");
        return ParseOffer(frame.AsSpan(1));
    }

    internal static ShareOffer ParseOffer(ReadOnlySpan<byte> json)
    {
        OfferDto? dto;
        try { dto = JsonSerializer.Deserialize<OfferDto>(json); }
        catch (JsonException) { throw new InvalidDataException("Unreadable offer."); }
        if (dto?.Files == null || dto.Files.Count == 0 || dto.Files.Count > MaxFiles) throw new InvalidDataException("Bad file list.");
        if (dto.Files.Any(f => f == null || f.Size < 0)) throw new InvalidDataException("Bad file size.");
        long total = 0;
        foreach (var f in dto.Files)
        {
            if (f.Size < 0 || f.Size > MaxTotalBytes || f.Size > MaxTotalBytes - total)
                throw new InvalidDataException("Offer too large.");
            total += f.Size;
        }
        var files = dto.Files.Select(f => new ShareFile(SafeFileName(f.Name), f.Size)).ToList();
        string sender = CleanDisplayName(dto.Sender, 64);
        // Only one small file can be a text; anything else is saved as the files it is. A text always lands as .txt,
        // also when Beamed text is off or the clipboard is busy: a peer must not turn "copied text" into a program.
        bool text = dto.Text == true && files.Count == 1 && total <= MaxTextBytes;
        if (text) files[0] = files[0] with { Name = TextFileName(files[0].Name) };
        return new ShareOffer(sender.Length > 0 ? sender : "Someone", files, text);
    }

    static readonly HashSet<string> ReservedNames = new(StringComparer.OrdinalIgnoreCase)
    {
        "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$",
        "COM0", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    };

    static bool IsReservedDeviceName(string fileName)
    {
        int dot = fileName.IndexOf('.');
        string firstSegment = (dot >= 0 ? fileName[..dot] : fileName).TrimEnd(' ', '.');
        return ReservedNames.Contains(firstSegment);
    }

    /// <summary>
    /// A plain file name that can only land in the target folder: no folders, no "..", no leading dotfiles,
    /// no characters Windows forbids, no device names (including first-dot stems like CON.txt.bak), no whitespace-padding
    /// spoofing, not too long, and no text-direction/invisible format marks.
    /// </summary>
    public static string SafeFileName(string? name)
    {
        name ??= "";
        name = name.Replace('\\', '/');
        name = name[(name.LastIndexOf('/') + 1)..];
        var sb = new System.Text.StringBuilder(name.Length);
        bool prevSpace = false;
        for (int i = 0; i < name.Length; i++)
        {
            char c = name[i];
            if (char.IsHighSurrogate(c) && i + 1 < name.Length && char.IsLowSurrogate(name[i + 1]))
            {
                int cp = char.ConvertToUtf32(c, name[i + 1]);
                i++;
                if (cp is >= 0xE0000 and <= 0xE007F)
                {
                    sb.Append('_');
                    prevSpace = false;
                }
                else
                {
                    sb.Append(c).Append(name[i]);
                    prevSpace = false;
                }
                continue;
            }
            if (char.IsSurrogate(c) || char.IsControl(c) || IsDirectionMark(c)
                || SharingGuards.IsUnsafeFormatChar(c, allowZwj: false) || InvalidOnWindows.Contains(c))
            {
                sb.Append('_');
                prevSpace = false;
                continue;
            }
            if (char.IsWhiteSpace(c))
            {
                if (!prevSpace) sb.Append(' ');
                prevSpace = true;
                continue;
            }
            sb.Append(c);
            prevSpace = false;
        }
        name = NormalizeFileName(sb.ToString());
        if (name.Length > 150)
        {
            string ext = Path.GetExtension(name);
            if (ext.Length > 20) ext = "";
            name = name[..(150 - ext.Length)] + ext;
            name = NormalizeFileName(name);
            if (name.Length > 150)
            {
                string postExt = Path.GetExtension(name);
                if (postExt.Length > 20) postExt = "";
                name = name[..(150 - postExt.Length)] + postExt;
            }
        }
        return name;
    }

    static string NormalizeFileName(string name)
    {
        name = name.Trim().TrimEnd('.', ' ');
        if (name.Length == 0 || name.All(c => c == '.')) return "file";
        if (name[0] == '.')
        {
            string stripped = name.TrimStart('.').Trim();
            if (stripped.Length == 0) return "file";
            name = "_" + stripped;
        }
        if (IsReservedDeviceName(name)) name = "_" + name;
        return name;
    }

    /// <summary>The name a beamed text is saved under: its own stem, always ending in .txt.</summary>
    internal static string TextFileName(string name)
    {
        string stem = Path.GetFileNameWithoutExtension(name);
        if (string.IsNullOrWhiteSpace(stem)) stem = "Beamed text";
        return SafeFileName(stem + ".txt");
    }

    /// <summary>
    /// What Windows forbids in a file name, written out instead of asked from the system this runs on: Linux and
    /// macOS allow nearly everything, and a file received there may well travel on to a Windows PC.
    /// </summary>
    const string InvalidOnWindows = "\"<>|:*?\\/";

    internal static bool IsDirectionMark(char c) => c is '\u200E' or '\u200F' or '\u061C' or (>= '\u202A' and <= '\u202E') or (>= '\u2066' and <= '\u2069');

    /// <summary>"photo.png", or "photo (1).png" if that is taken. Skips symlinks and bounds collision loops.</summary>
    public static string UniquePath(string folder, string name)
    {
        static bool IsFree(string candidate) => !File.Exists(candidate) && !Directory.Exists(candidate) && !SecurityGuards.IsLink(candidate);
        string path = Path.Combine(folder, name);
        if (IsFree(path)) return path;
        string stem = Path.GetFileNameWithoutExtension(name), ext = Path.GetExtension(name);
        for (int i = 1; i <= 10_000; i++)
        {
            path = Path.Combine(folder, $"{stem} ({i}){ext}");
            if (IsFree(path)) return path;
        }
        for (int attempt = 0; attempt < 64; attempt++)
        {
            string hex = Convert.ToHexString(System.Security.Cryptography.RandomNumberGenerator.GetBytes(4)).ToLowerInvariant();
            path = Path.Combine(folder, $"{stem} ({hex}){ext}");
            if (IsFree(path)) return path;
        }
        throw new IOException("Couldn't find an unused destination filename.");
    }

    /// <summary>
    /// The "downloaded from the internet" mark, so Windows warns before opening programs or macros. Linux has none
    /// (there the stream would be a second file).
    /// </summary>
    internal static void MarkFromInternet(string path)
    {
        if (!OperatingSystem.IsWindows()) return;
        try { File.WriteAllText(path + ":Zone.Identifier", "[ZoneTransfer]\r\nZoneId=3\r\n"); }
        catch { } // not NTFS, or not allowed: the file is still fine
    }

    internal static bool HasRoom(string folder, long bytes)
    {
        try
        {
            var root = Path.GetPathRoot(Path.GetFullPath(folder));
            return root == null || new DriveInfo(root).AvailableFreeSpace > bytes + 50L * 1024 * 1024;
        }
        catch { return true; }
    }

    /// <summary>A name to show: no control, bidi, or invisible format characters, at most <paramref name="max"/> long.</summary>
    internal static string CleanDisplayName(string? text, int max)
    {
        text = SharingGuards.StripUnsafeText(text, keepNewlines: false, allowZwj: true).Trim();
        return text.Length > max ? text[..max] : text;
    }

    static byte[] Prefix(byte tag, byte[] payload)
    {
        var message = new byte[1 + payload.Length];
        message[0] = tag;
        payload.CopyTo(message, 1);
        return message;
    }
}
