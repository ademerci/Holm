using System.Reflection;
using System.Security.Cryptography;
using Holm.Platform;
using WinNotch.Sharing;

namespace WinNotch.Tests;

/// <summary>Private files and folders, the queue of sends for later, the diagnostic log and the Linux identity key.</summary>
public sealed class SecurityStorageTests : IDisposable
{
    readonly TempFolder _folder = new();

    const UnixFileMode PrivateFile = UnixFileMode.UserRead | UnixFileMode.UserWrite;
    const UnixFileMode PrivateDirectory = UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute;

    [Fact]
    public void Writing_a_private_file_leaves_an_existing_folder_as_its_owner_set_it()
    {
        if (!OperatingSystem.IsLinux()) return;
        const UnixFileMode shared = PrivateDirectory | UnixFileMode.GroupRead | UnixFileMode.GroupExecute | UnixFileMode.OtherRead | UnixFileMode.OtherExecute;
        string folder = Path.Combine(_folder.Path, "shared");
        Directory.CreateDirectory(folder);
        File.SetUnixFileMode(folder, shared);
        string file = Path.Combine(folder, "chat.json");

        SecurityGuards.WritePrivateFile(file, "{}");

        Assert.Equal(shared, File.GetUnixFileMode(folder)); // Downloads or /tmp keep their permissions
        Assert.Equal(PrivateFile, File.GetUnixFileMode(file)); // the file itself is private
        Assert.Equal("{}", File.ReadAllText(file));
    }

    [Fact]
    public void Private_permissions_never_follow_a_link_to_another_file()
    {
        if (!OperatingSystem.IsLinux()) return;
        string outside = _folder.File("outside.txt", new byte[] { 1 });
        File.SetUnixFileMode(outside, UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.GroupRead | UnixFileMode.OtherRead);
        string link = Path.Combine(_folder.Path, "link.txt");
        File.CreateSymbolicLink(link, outside);

        SecurityGuards.SetPrivatePermissions(link);

        Assert.Equal(UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.GroupRead | UnixFileMode.OtherRead, File.GetUnixFileMode(outside));
        Assert.True(SecurityGuards.IsLink(link));
        Assert.False(SecurityGuards.IsLink(outside));
        Assert.False(SecurityGuards.IsLink(Path.Combine(_folder.Path, "does-not-exist")));
    }

    [Fact]
    public void A_dangling_link_counts_as_a_link_and_is_refused_as_a_private_folder()
    {
        if (!OperatingSystem.IsLinux()) return;
        string link = Path.Combine(_folder.Path, "dangling");
        Directory.CreateSymbolicLink(link, Path.Combine(_folder.Path, "nowhere"));

        Assert.True(SecurityGuards.IsLink(link));
        Assert.Throws<IOException>(() => SecurityGuards.EnsurePrivateDirectory(link));
        Assert.False(Directory.Exists(Path.Combine(_folder.Path, "nowhere")));
    }

    [Fact]
    public void Old_files_in_the_data_folder_are_tightened_without_following_links()
    {
        if (!OperatingSystem.IsLinux()) return;
        string data = Path.Combine(_folder.Path, "data");
        Directory.CreateDirectory(data);
        string chats = Path.Combine(data, "chats.json");
        File.WriteAllText(chats, "{}");
        File.SetUnixFileMode(chats, UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.GroupRead | UnixFileMode.OtherRead);
        string sub = Path.Combine(data, "gifs");
        Directory.CreateDirectory(sub);
        File.SetUnixFileMode(sub, PrivateDirectory | UnixFileMode.GroupRead | UnixFileMode.GroupExecute);
        string outside = _folder.File("outside.txt", new byte[] { 1 });
        File.SetUnixFileMode(outside, UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.OtherRead);
        File.CreateSymbolicLink(Path.Combine(data, "link"), outside);

        SecurityGuards.SecureDataFolder(data);

        Assert.Equal(PrivateDirectory, File.GetUnixFileMode(data));
        Assert.Equal(PrivateFile, File.GetUnixFileMode(chats));
        Assert.Equal(PrivateDirectory, File.GetUnixFileMode(sub));
        Assert.Equal(UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.OtherRead, File.GetUnixFileMode(outside));
    }

    [Fact]
    public void Queued_files_from_the_legacy_temp_folder_migrate_to_the_private_data_folder()
    {
        string legacy = Path.Combine(_folder.Path, "legacy", "Later");
        var send = new QueuedSend { Id = Guid.NewGuid().ToString("N") };
        string old = Path.Combine(legacy, send.Id, "waiting.zip");
        Directory.CreateDirectory(Path.GetDirectoryName(old)!);
        File.WriteAllBytes(old, new byte[] { 1, 2, 3 });
        send.Paths.Add(old);
        string elsewhere = _folder.File("mine.txt", new byte[] { 9 }); // the user's own file stays where it is
        send.Paths.Add(elsewhere);
        var queue = new List<QueuedSend> { send };

        Assert.True(SendLater.MigrateLegacyPaths(queue, legacy));

        Assert.False(File.Exists(old));
        string moved = send.Paths[0];
        Assert.True(SendLater.IsHolmsOwn(moved, SendLater.Folder));
        Assert.Equal(new byte[] { 1, 2, 3 }, File.ReadAllBytes(moved));
        Assert.Equal(elsewhere, send.Paths[1]);
        if (OperatingSystem.IsLinux()) Assert.Equal(PrivateFile, File.GetUnixFileMode(moved));
        Assert.False(SendLater.MigrateLegacyPaths(queue, legacy)); // nothing left to do
        Directory.Delete(Path.Combine(SendLater.Folder, send.Id), recursive: true);
    }

    [Fact]
    public void Migration_ignores_ids_that_are_not_ours_and_does_not_follow_links()
    {
        string legacy = Path.Combine(_folder.Path, "legacy", "Later");
        Directory.CreateDirectory(legacy);
        string file = Path.Combine(legacy, "a.txt");
        File.WriteAllText(file, "x");
        var foreign = new QueuedSend { Id = "../../evil", Paths = { file } };
        Assert.False(SendLater.MigrateLegacyPaths(new List<QueuedSend> { foreign }, legacy));
        Assert.Equal(file, Assert.Single(foreign.Paths));
        Assert.True(File.Exists(file));

        if (!OperatingSystem.IsLinux()) return;
        string outside = _folder.File("outside.txt", new byte[] { 1 });
        string link = Path.Combine(legacy, "link.txt");
        File.CreateSymbolicLink(link, outside);
        var send = new QueuedSend { Id = Guid.NewGuid().ToString("N"), Paths = { link } };
        Assert.False(SendLater.MigrateLegacyPaths(new List<QueuedSend> { send }, legacy));
        Assert.Equal(link, Assert.Single(send.Paths));
        Assert.True(File.Exists(outside));
    }

    [Theory]
    [InlineData("0123456789abcdef0123456789abcdef", true)]
    [InlineData("0123456789ABCDEF0123456789abcdef", true)]
    [InlineData("", false)]
    [InlineData("..", false)]
    [InlineData("../0123456789abcdef0123456789abcdef", false)]
    [InlineData("0123456789abcdef0123456789abcde", false)]
    [InlineData(null, false)]
    public void Only_guids_name_a_queue_folder(string? id, bool safe) => Assert.Equal(safe, SendLater.IsSafeId(id));

    [Fact]
    public void Queued_files_live_in_the_private_data_folder_not_in_a_temp_folder()
    {
        Assert.Equal(Path.Combine(Diag.Folder, "Later"), SendLater.Folder);
        Assert.True(SendLater.IsHolmsOwn(SendLater.Folder, Diag.Folder));
        if (OperatingSystem.IsLinux()) Assert.Equal(PrivateDirectory, File.GetUnixFileMode(SendLater.Folder));
    }

    [Fact]
    public async Task The_diagnostic_log_takes_lines_from_many_threads_without_mixing_them()
    {
        string marker = "gate-" + Guid.NewGuid().ToString("N");
        await Task.WhenAll(Enumerable.Range(0, 8).Select(t => Task.Run(() =>
        {
            for (int i = 0; i < 40; i++) Diag.Error(new InvalidOperationException($"{marker} thread {t} line {i} {new string('x', 200)}"));
        })));

        string log = Path.Combine(Diag.Folder, "error.log");
        string[] mine = File.ReadAllLines(log).Where(l => l.Contains(marker)).ToArray();
        Assert.Equal(8 * 40, mine.Length);
        Assert.All(mine, line => Assert.EndsWith(new string('x', 200), line)); // each line whole
        if (OperatingSystem.IsLinux()) Assert.Equal(PrivateFile, File.GetUnixFileMode(log));
    }

    // ---------- Linux identity key ----------

    [Fact]
    public void The_identity_key_is_created_private_and_opens_again()
    {
        if (!OperatingSystem.IsLinux()) return;
        string folder = Path.Combine(_folder.Path, "identity-new");
        byte[] entropy = [1, 2, 3], secret = [9, 8, 7];
        var platform = new UnixIdentityPlatform(folder);

        byte[] sealedValue = platform.Protect(secret, entropy);

        Assert.Equal(secret, new UnixIdentityPlatform(folder).Unprotect(sealedValue, entropy));
        Assert.Equal(PrivateDirectory, File.GetUnixFileMode(folder));
        Assert.Equal(PrivateFile, File.GetUnixFileMode(Path.Combine(folder, "secret.key")));
        Assert.Single(Directory.GetFiles(folder)); // no temporary name left behind
    }

    [Fact]
    public void A_wider_identity_folder_is_made_private_through_its_handle()
    {
        if (!OperatingSystem.IsLinux()) return;
        string folder = Path.Combine(_folder.Path, "identity-wide");
        Directory.CreateDirectory(folder);
        File.SetUnixFileMode(folder, PrivateDirectory | UnixFileMode.GroupRead | UnixFileMode.GroupExecute | UnixFileMode.OtherRead | UnixFileMode.OtherExecute);

        new UnixIdentityPlatform(folder).Protect([1], []);

        Assert.Equal(PrivateDirectory, File.GetUnixFileMode(folder));
    }

    [Fact]
    public async Task Unix_identity_publication_is_atomic_without_the_in_process_lock()
    {
        if (!OperatingSystem.IsLinux()) return;
        string folder = Path.Combine(_folder.Path, "identity-race");
        Directory.CreateDirectory(folder);
        string key = Path.Combine(folder, "secret.key");
        var publish = typeof(UnixIdentityPlatform).GetMethod("PublishKeyAtomically", BindingFlags.Static | BindingFlags.NonPublic)!;
        byte[][] candidates = Enumerable.Range(0, 16).Select(i => Enumerable.Repeat((byte)i, 32).ToArray()).ToArray();
        string[] temp = candidates.Select((_, i) => Path.Combine(folder, $".key-{i}.tmp")).ToArray();
        for (int i = 0; i < temp.Length; i++)
        {
            File.WriteAllBytes(temp[i], candidates[i]);
            File.SetUnixFileMode(temp[i], PrivateFile);
        }

        using var start = new ManualResetEventSlim(false);
        Task<bool>[] tasks = temp.Select(path => Task.Run(() =>
        {
            start.Wait();
            return (bool)publish.Invoke(null, new object[] { path, key })!;
        })).ToArray();
        start.Set();
        bool[] wins = await Task.WhenAll(tasks);
        foreach (string path in temp) File.Delete(path);

        Assert.Equal(1, wins.Count(won => won));
        Assert.Equal(candidates[Array.IndexOf(wins, true)], File.ReadAllBytes(key));
        Assert.Single(Directory.GetFiles(folder));
    }

    [Fact]
    public void Unix_identity_refuses_symlinked_wrong_mode_and_wrong_length_keys()
    {
        if (!OperatingSystem.IsLinux()) return;
        byte[] request = new byte[29];
        request[0] = 1;
        string folder = Path.Combine(_folder.Path, "identity");
        Directory.CreateDirectory(folder);
        string key = Path.Combine(folder, "secret.key");
        string outside = _folder.File("outside-key", new byte[32]);
        File.SetUnixFileMode(outside, PrivateFile);
        File.CreateSymbolicLink(key, outside);
        Assert.Throws<CryptographicException>(() => new UnixIdentityPlatform(folder).Unprotect(request, Array.Empty<byte>()));
        File.Delete(key);

        // A link that leads nowhere is no reason to write a key through it either.
        File.CreateSymbolicLink(key, Path.Combine(_folder.Path, "nowhere"));
        Assert.Throws<CryptographicException>(() => new UnixIdentityPlatform(folder).Protect([1], []));
        Assert.False(File.Exists(Path.Combine(_folder.Path, "nowhere")));
        File.Delete(key);

        File.WriteAllBytes(key, new byte[32]);
        File.SetUnixFileMode(key, UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.GroupRead | UnixFileMode.OtherRead);
        Assert.Throws<CryptographicException>(() => new UnixIdentityPlatform(folder).Unprotect(request, Array.Empty<byte>()));
        File.WriteAllBytes(key, new byte[31]);
        File.SetUnixFileMode(key, PrivateFile);
        Assert.Throws<CryptographicException>(() => new UnixIdentityPlatform(folder).Unprotect(request, Array.Empty<byte>()));
    }

    [Fact]
    public void Unix_identity_refuses_a_key_that_is_not_a_regular_file()
    {
        if (!OperatingSystem.IsLinux()) return;
        string folder = Path.Combine(_folder.Path, "identity-dir");
        Directory.CreateDirectory(folder);
        Directory.CreateDirectory(Path.Combine(folder, "secret.key"));
        byte[] request = new byte[29];
        request[0] = 1;
        Assert.ThrowsAny<Exception>(() => new UnixIdentityPlatform(folder).Unprotect(request, Array.Empty<byte>()));
    }

    [Fact]
    public void Unprotect_without_any_key_does_not_create_one()
    {
        if (!OperatingSystem.IsLinux()) return;
        string folder = Path.Combine(_folder.Path, "identity-none");
        byte[] request = new byte[29];
        request[0] = 1;
        Assert.Throws<CryptographicException>(() => new UnixIdentityPlatform(folder).Unprotect(request, Array.Empty<byte>()));
        Assert.False(Directory.Exists(folder));
    }

    [Fact]
    public void A_runtime_directory_counts_only_when_it_is_a_real_directory_of_ours()
    {
        if (!OperatingSystem.IsLinux()) return;
        string real = Path.Combine(_folder.Path, "runtime");
        Directory.CreateDirectory(real);
        string link = Path.Combine(_folder.Path, "runtime-link");
        Directory.CreateSymbolicLink(link, real);
        string file = _folder.File("not-a-folder", new byte[1]);

        Assert.True(UnixIdentityPlatform.IsOwnedByCurrentUser(real));
        Assert.False(UnixIdentityPlatform.IsOwnedByCurrentUser(link));
        Assert.False(UnixIdentityPlatform.IsOwnedByCurrentUser(file));
        Assert.False(UnixIdentityPlatform.IsOwnedByCurrentUser(Path.Combine(_folder.Path, "missing")));
        Assert.False(UnixIdentityPlatform.IsOwnedByCurrentUser(""));
    }

    public void Dispose() => _folder.Dispose();
}
