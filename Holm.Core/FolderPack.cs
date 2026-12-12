using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Threading;
using WinNotch.Sharing;

namespace WinNotch;

/// <summary>
/// Folders dropped on a person go as a ZIP: packed into Holm's temp folder first, deleted once sent (or not).
/// Links inside (or at) the folder aren't followed, and depth, file count, and byte totals are strictly bounded.
/// </summary>
internal static class FolderPack
{
    public const int MaxDepth = 32;
    public const int MaxFiles = 10_000;
    public const long MaxTotalBytes = 10L * 1024 * 1024 * 1024;

    public static string TempFolder => SecurityGuards.GetPrivateTempDirectory("Beam");

    /// <summary>"Holiday photos.zip" for C:\…\Holiday photos, "E.zip" for a drive; "(2)" and on if taken.</summary>
    public static string ZipPathFor(string folder, string tempFolder)
    {
        string trimmed = folder.TrimEnd('\\', '/');
        string name = Path.GetFileName(trimmed);
        if (name.Length == 0) name = trimmed.TrimEnd(':');
        foreach (char bad in Path.GetInvalidFileNameChars()) name = name.Replace(bad, '_');
        name = SharingGuards.StripUnsafeText(name, keepNewlines: false, allowZwj: false);
        name = name.Trim().TrimEnd('.', ' ');
        if (name.Length == 0 || name.All(c => c == '.')) name = "Folder";
        string path = Path.Combine(tempFolder, name + ".zip");
        for (int n = 2; File.Exists(path) || Directory.Exists(path) || SecurityGuards.IsLink(path); n++)
        {
            if (n > 10_000) throw new IOException("Couldn't pick a unique archive path.");
            path = Path.Combine(tempFolder, $"{name} ({n}).zip");
        }
        return path;
    }

    static string CleanSegment(string segment)
    {
        string cleaned = SharingGuards.StripUnsafeText(segment.Replace('\\', '_').Replace('/', '_'), keepNewlines: false, allowZwj: false);
        if (cleaned.Length == 0 || cleaned is "." or "..") return "_";
        return cleaned;
    }

    /// <summary>The files a folder holds, without following links, with the folder's own name in front.</summary>
    public static List<(string Path, string Entry)> FilesOf(string folder)
        => FilesOf(folder, MaxDepth, MaxFiles);

    internal static List<(string Path, string Entry)> FilesOf(string folder, int maxDepth, int maxFiles)
    {
        if (SecurityGuards.IsLink(folder))
            throw new IOException("Refusing to pack a symlinked folder.");
        var root = new DirectoryInfo(folder);
        if (!root.Exists || (root.Attributes & FileAttributes.ReparsePoint) != 0)
            throw new IOException("Folder does not exist or is a link.");
        string top = CleanSegment(root.Name.TrimEnd(':', '\\', '/'));
        var files = new List<(string, string)>();
        var visited = new HashSet<string>(OperatingSystem.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal)
        {
            Path.GetFullPath(root.FullName),
        };
        var pending = new Stack<(DirectoryInfo Dir, string Prefix, int Depth)>();
        pending.Push((root, top, 0));
        while (pending.Count > 0)
        {
            var (dir, prefix, depth) = pending.Pop();
            IEnumerable<FileSystemInfo> children;
            try { children = dir.EnumerateFileSystemInfos().ToList(); }
            catch (Exception ex) when (ex is UnauthorizedAccessException or IOException) { continue; }
            foreach (var child in children.OrderBy(c => c.Name, StringComparer.OrdinalIgnoreCase))
            {
                if (child.LinkTarget != null || (child.Attributes & FileAttributes.ReparsePoint) != 0 || SecurityGuards.IsLink(child.FullName))
                    continue; // a link or junction
                string entry = prefix + "/" + CleanSegment(child.Name);
                if (child is DirectoryInfo sub)
                {
                    if (depth + 1 > maxDepth)
                        throw new IOException($"Folder nesting exceeds maximum depth ({maxDepth}).");
                    string canonical = Path.GetFullPath(sub.FullName);
                    if (!visited.Add(canonical)) continue; // loop protection
                    pending.Push((sub, entry, depth + 1));
                }
                else
                {
                    if (files.Count >= maxFiles)
                        throw new IOException($"Folder contains more than {maxFiles} files.");
                    files.Add((child.FullName, entry));
                }
            }
        }
        return files;
    }

    /// <summary>
    /// Packs a folder; returns the ZIP's path and how many files couldn't be read (they're left out). Cancelling
    /// removes the half-written ZIP.
    /// </summary>
    public static (string Zip, int Skipped) Pack(string folder, string tempFolder, IProgress<double>? progress, CancellationToken ct)
        => Pack(folder, tempFolder, progress, ct, MaxDepth, MaxFiles, MaxTotalBytes);

    internal static (string Zip, int Skipped) Pack(string folder, string tempFolder, IProgress<double>? progress, CancellationToken ct,
                                                   int maxDepth, int maxFiles, long maxTotalBytes)
    {
        SecurityGuards.EnsurePrivateDirectory(tempFolder);
        if (SecurityGuards.IsLink(folder))
            throw new IOException("Refusing to pack a symlinked folder.");
        string zipPath = ZipPathFor(folder, tempFolder);
        var files = FilesOf(folder, maxDepth, maxFiles);
        long total = Math.Max(1, files.Sum(f => SafeLength(f.Path))), done = 0;
        if (total > maxTotalBytes)
            throw new IOException("Folder exceeds maximum packing size.");
        int skipped = 0;
        var buffer = new byte[64 * 1024];
        try
        {
            using var zipStream = SecurityGuards.OpenNewPrivateFile(zipPath);
            using var zip = new ZipArchive(zipStream, ZipArchiveMode.Create);
            if (files.Count == 0) zip.CreateEntry(CleanSegment(new DirectoryInfo(folder).Name.TrimEnd(':', '\\', '/')) + "/"); // an empty folder stays a folder
            foreach (var (path, entry) in files)
            {
                ct.ThrowIfCancellationRequested();
                if (SecurityGuards.IsLink(path)) { skipped++; continue; }
                bool limitExceeded = false;
                try
                {
                    using var input = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                    var item = zip.CreateEntry(entry, CompressionLevel.Fastest); // photos and videos are packed already
                    // A ZIP holds 1980 to 2107 only and throws outside it (files dated 1970 or 1601): those keep "now".
                    var written = File.GetLastWriteTime(path);
                    if (written.Year is >= 1980 and <= 2107) item.LastWriteTime = written;
                    using var output = item.Open();
                    int read;
                    while ((read = input.Read(buffer, 0, buffer.Length)) > 0)
                    {
                        ct.ThrowIfCancellationRequested();
                        done += read;
                        if (done > maxTotalBytes)
                        {
                            limitExceeded = true;
                            throw new IOException("Folder exceeds maximum packing size.");
                        }
                        output.Write(buffer, 0, read);
                    }
                }
                catch (Exception ex) when (!limitExceeded && ex is IOException or UnauthorizedAccessException) { skipped++; }
                progress?.Report(Math.Min(1.0, (double)done / total));
            }
        }
        catch
        {
            try { File.Delete(zipPath); } catch (IOException) { } catch (UnauthorizedAccessException) { }
            throw;
        }
        return (zipPath, skipped);
    }

    static long SafeLength(string path)
    {
        try { return new FileInfo(path).Length; }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { return 0; }
    }

    /// <summary>Deletes packed ZIPs; only ever files inside <paramref name="tempFolder"/>.</summary>
    public static void Forget(IEnumerable<string> zips, string tempFolder)
    {
        string root = Path.GetFullPath(tempFolder).TrimEnd(Path.DirectorySeparatorChar) + Path.DirectorySeparatorChar;
        foreach (var zip in zips)
        {
            if (!Path.GetFullPath(zip).StartsWith(root, StringComparison.OrdinalIgnoreCase)) continue;
            try { File.Delete(zip); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        }
    }
}
