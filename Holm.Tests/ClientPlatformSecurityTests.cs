using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using Holm.Platform;
using Holm.Platform.Linux;
using WinNotch;
using WinNotch.Account;
using WinNotch.Notify;
using WinNotch.Sharing;
using WinNotch.Updates;
using Xunit;
#if HOLM_WINDOWS_TESTS
using Holm.Platform.Windows;
#endif

namespace WinNotch.Tests;

/// <summary>
/// Cross-platform client, platform (Windows &amp; Linux), updater, GIF, Focumon, Design,
/// Account Sync, and shell/URI security hardening tests for Holm 2.9.2.
/// </summary>
public sealed class ClientPlatformSecurityTests
{
    // ───────────── OpenApp / Reveal / IsSafeOpenTarget ─────────────

    [Theory]
    [InlineData("discord", true)]
    [InlineData("org.telegram.desktop", true)]
    [InlineData("com.slack.Slack", true)]
    [InlineData("signal-desktop", true)]
    [InlineData("app@1", true)]
    [InlineData("--gtk-module=/tmp/evil.so", false)]
    [InlineData("-flag", false)]
    [InlineData("foo=bar", false)]
    [InlineData(".hidden", false)]
    [InlineData("../etc/passwd", false)]
    [InlineData("a/b", false)]
    [InlineData("a\\b", false)]
    [InlineData("bad name", false)]
    [InlineData("discord\nexec", false)]
    [InlineData("", false)]
    [InlineData(null, false)]
    public void Linux_app_id_validation_blocks_options_and_traversal(string? appId, bool expected)
    {
        Assert.Equal(expected, SecurityGuards.IsSafeLinuxAppId(appId));
        Assert.Equal(expected, LinuxNotificationsPlatform.IsSafeDesktopEntry(appId));
    }

    [Theory]
    [InlineData("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", true)]
    [InlineData("com.squirrel.Discord.Discord", true)]
    [InlineData("Microsoft.Office.OUTLOOK.EXE.15", true)]
    [InlineData("org.whispersystems.signal-desktop", true)]
    [InlineData("evil /select,C:\\Windows\\System32\\calc.exe", false)]
    [InlineData("app\" /c calc", false)]
    [InlineData("..\\cmd.exe", false)]
    [InlineData("a/b", false)]
    [InlineData("-leading-dash", false)]
    [InlineData("foo=bar", false)]
    [InlineData("app\r\nnext", false)]
    [InlineData("", false)]
    [InlineData(null, false)]
    public void Windows_app_id_validation_blocks_argument_injection(string? appId, bool expected)
    {
        Assert.Equal(expected, SecurityGuards.IsSafeWindowsAppId(appId));
    }

    [Fact]
    public void Linux_shell_OpenApp_and_Open_refuse_malicious_inputs_before_launching()
    {
        var shell = new LinuxShellPlatform();
        Assert.False(shell.OpenApp("--gtk-module=/tmp/evil.so"));
        Assert.False(shell.OpenApp("../evil"));
        Assert.False(shell.OpenApp("foo=bar"));
        Assert.Throws<InvalidOperationException>(() => shell.Open("file:///etc/passwd"));
        Assert.Throws<InvalidOperationException>(() => shell.Open("javascript:alert(1)"));
        Assert.Throws<InvalidOperationException>(() => shell.Open("smb://attacker/share/payload"));
        Assert.Throws<InvalidOperationException>(() => shell.Open("ms-msdt:/id PCWDiagnostic"));
        Assert.Throws<InvalidOperationException>(() => shell.Open("search-ms:query=evil"));
        Assert.Throws<InvalidOperationException>(() => shell.Open("--help"));
        Assert.Throws<InvalidOperationException>(() => shell.Reveal("\"injected\""));
    }

    [Theory]
    [InlineData("application://org.telegram.desktop.desktop", "org.telegram.desktop")]
    [InlineData("application://discord.desktop", "discord")]
    [InlineData("application://--gtk-module=evil.desktop", null)]
    [InlineData("application://../escape.desktop", null)]
    [InlineData("application://a=b.desktop", null)]
    [InlineData("application://bad name.desktop", null)]
    [InlineData("", null)]
    public void Linux_notification_badge_parser_validates_desktop_entry(string uri, string? expected)
    {
        Assert.Equal(expected, LinuxNotificationsPlatform.ParseBadgeAppId(uri));
    }

    [Theory]
    [InlineData("--gtk-module=discord")]
    [InlineData("-whatsapp")]
    [InlineData("discord=evil")]
    [InlineData("discord /select,calc")]
    [InlineData("..\\discord")]
    public void Messengers_ForApp_rejects_injection_payloads(string badAppId)
    {
        Assert.Null(Messengers.ForApp(badAppId));
    }

    [Theory]
    [InlineData("https://example.com/path?q=1#top", true)]
    [InlineData("https://claude.ai/new", true)]
    [InlineData("ms-settings:storagesense", true)]
    [InlineData("ms-settings:bluetooth", true)]
    [InlineData("ms-settings:privacy-notifications", true)]
    [InlineData("whatsapp:", true)]
    [InlineData("discord:", true)]
    [InlineData("tg:", true)]
    [InlineData("slack:", true)]
    [InlineData("http://example.com", false)]
    [InlineData("file:///etc/passwd", false)]
    [InlineData("file:///C:/Windows/win.ini", false)]
    [InlineData("javascript:alert(1)", false)]
    [InlineData("smb://evil.example/share/a.exe", false)]
    [InlineData("ms-msdt:/id PCWDiagnostic", false)]
    [InlineData("search-ms:displayname=evil&crumb=location:\\\\evil\\share", false)]
    [InlineData("\\\\evil.example\\share\\payload.exe", false)]
    [InlineData("//evil.example/share/payload", false)]
    [InlineData("-o/tmp/evil", false)]
    [InlineData("ms-settings:bluetooth;calc", false)]
    [InlineData("https://example.com/bad\nheader", false)]
    [InlineData("", false)]
    [InlineData(null, false)]
    public void IsSafeOpenTarget_allows_only_safe_schemes_and_rejects_dangerous_uris(string? target, bool expected)
    {
        Assert.Equal(expected, SecurityGuards.IsSafeOpenTarget(target));
    }

    [Fact]
    public void IsSafeOpenTarget_accepts_existing_local_file_and_rejects_missing_or_symlink()
    {
        using var folder = new TempFolder();
        string regular = folder.File("notes.txt", Encoding.UTF8.GetBytes("hello"));
        Assert.True(SecurityGuards.IsSafeOpenTarget(regular));
        Assert.True(SecurityGuards.IsSafeOpenTarget(folder.Path));
        Assert.False(SecurityGuards.IsSafeOpenTarget(Path.Combine(folder.Path, "missing.txt")));

        if (OperatingSystem.IsLinux())
        {
            string link = Path.Combine(folder.Path, "link.txt");
            File.CreateSymbolicLink(link, regular);
            Assert.False(SecurityGuards.IsSafeOpenTarget(link));
        }
    }

    [Fact]
    public void TryNormalizeRevealPath_rejects_quotes_controls_unc_and_trims_trailing_separator()
    {
        using var folder = new TempFolder();
        string withTrailing = folder.Path + Path.DirectorySeparatorChar;
        Assert.True(SecurityGuards.TryNormalizeRevealPath(withTrailing, out string normalized));
        Assert.Equal(Path.GetFullPath(folder.Path).TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar), normalized);

        Assert.False(SecurityGuards.TryNormalizeRevealPath(folder.Path + "\" /c calc", out _));
        Assert.False(SecurityGuards.TryNormalizeRevealPath(folder.Path + "\r\n", out _));
        Assert.False(SecurityGuards.TryNormalizeRevealPath(@"\\evil.example\share\file.txt", out _));
        Assert.False(SecurityGuards.TryNormalizeRevealPath("-flag", out _));
        Assert.False(SecurityGuards.TryNormalizeRevealPath("relative/path.txt", out _));
    }

    // ───────────── Expanded DangerousOpenExtensions & Magic-Byte Sniffing ─────────────

    [Theory]
    [InlineData("invoice.docm")]
    [InlineData("budget.xlsm")]
    [InlineData("deck.pptm")]
    [InlineData("template.dotm")]
    [InlineData("sheet.xltm")]
    [InlineData("slide.potm")]
    [InlineData("addin.xlam")]
    [InlineData("addin.ppam")]
    [InlineData("server.rdp")]
    [InlineData("query.search-ms")]
    [InlineData("conn.searchconnector-ms")]
    [InlineData("fix.diagcab")]
    [InlineData("look.theme")]
    [InlineData("pack.themepack")]
    [InlineData("web.iqy")]
    [InlineData("calc.slk")]
    [InlineData("excel.xll")]
    [InlineData("word.wll")]
    [InlineData("pkg.appinstaller")]
    [InlineData("app.msixbundle")]
    [InlineData("app.appxbundle")]
    [InlineData("patch.msu")]
    [InlineData("archive.cab")]
    [InlineData("disk.wim")]
    [InlineData("office.vsto")]
    [InlineData("browser.xbap")]
    [InlineData("cmd.cdxml")]
    [InlineData("ui.xaml")]
    [InlineData("db.ade")]
    [InlineData("db.adp")]
    [InlineData("db.mdb")]
    [InlineData("db.mde")]
    [InlineData("db.accdb")]
    [InlineData("manual.hlp")]
    [InlineData("root.cer")]
    [InlineData("root.crt")]
    [InlineData("key.pfx")]
    [InlineData("key.p12")]
    [InlineData("tool.pyz")]
    [InlineData("tool.pyzw")]
    [InlineData("page.mht")]
    [InlineData("page.mhtml")]
    [InlineData("vector.svg")]
    public void DangerousOpenExtensions_covers_expanded_high_risk_types(string fileName)
    {
        Assert.True(SecurityGuards.IsDangerousOpenExtension(fileName), fileName);
        Assert.True(SecurityGuards.IsDangerousReceivedFile(fileName), fileName);
    }

    [Fact]
    public void IsDangerousReceivedFile_blocks_extensionless_and_magic_byte_executables()
    {
        using var folder = new TempFolder();

        // Extensionless received files are dangerous even with benign text
        string extensionless = folder.File("README", Encoding.UTF8.GetBytes("hello world"));
        Assert.True(SecurityGuards.IsDangerousReceivedFile(extensionless));

        // Safe extension with benign content is allowed
        string safeTxt = folder.File("notes.txt", Encoding.UTF8.GetBytes("plain text note"));
        Assert.False(SecurityGuards.IsDangerousReceivedFile(safeTxt));

        // Disguised PE/MZ binary with .txt extension
        string fakePe = folder.File("disguised-pe.txt", new byte[] { (byte)'M', (byte)'Z', 0x90, 0x00, 0x03, 0x00 });
        Assert.True(SecurityGuards.IsDangerousReceivedFile(fakePe));

        // Disguised ELF binary with .png extension
        string fakeElf = folder.File("disguised-elf.png", new byte[] { 0x7F, (byte)'E', (byte)'L', (byte)'F', 2, 1, 1, 0 });
        Assert.True(SecurityGuards.IsDangerousReceivedFile(fakeElf));

        // Disguised shebang script with .txt extension (including UTF-8 BOM)
        string fakeShebang = folder.File("disguised-sh.txt", new byte[] { 0xEF, 0xBB, 0xBF, (byte)'#', (byte)'!', (byte)'/', (byte)'b', (byte)'i', (byte)'n', (byte)'/', (byte)'s', (byte)'h' });
        Assert.True(SecurityGuards.IsDangerousReceivedFile(fakeShebang));

        // Disguised Freedesktop [Desktop Entry] launcher with .txt extension (with leading comment)
        string fakeDesktop = folder.File("disguised-desktop.txt", Encoding.UTF8.GetBytes("# comment\n[Desktop Entry]\nType=Application\nExec=id\n"));
        Assert.True(SecurityGuards.IsDangerousReceivedFile(fakeDesktop));
    }

    // ───────────── GIF Inspector & Reference-Frame Memory Caps ─────────────

    static byte[] BuildSyntheticGif(ushort screenW, ushort screenH, params (ushort Left, ushort Top, ushort W, ushort H)[] frames)
    {
        using var ms = new MemoryStream();
        ms.Write("GIF89a"u8);
        ms.WriteByte((byte)(screenW & 0xFF));
        ms.WriteByte((byte)(screenW >> 8));
        ms.WriteByte((byte)(screenH & 0xFF));
        ms.WriteByte((byte)(screenH >> 8));
        ms.WriteByte(0x00); // no global color table
        ms.WriteByte(0x00);
        ms.WriteByte(0x00);
        foreach (var (left, top, w, h) in frames)
        {
            ms.WriteByte(0x2C); // image descriptor
            ms.WriteByte((byte)(left & 0xFF)); ms.WriteByte((byte)(left >> 8));
            ms.WriteByte((byte)(top & 0xFF)); ms.WriteByte((byte)(top >> 8));
            ms.WriteByte((byte)(w & 0xFF)); ms.WriteByte((byte)(w >> 8));
            ms.WriteByte((byte)(h & 0xFF)); ms.WriteByte((byte)(h >> 8));
            ms.WriteByte(0x00); // no local color table
            ms.WriteByte(0x02); // LZW minimum code size
            ms.WriteByte(0x02); ms.WriteByte(0x4C); ms.WriteByte(0x01); // tiny LZW sub-block
            ms.WriteByte(0x00); // block terminator
        }
        ms.WriteByte(0x3B); // trailer
        return ms.ToArray();
    }

    [Fact]
    public void GifInspector_blocks_oversized_canvas_and_zero_header_subframe_work_bypass()
    {
        // Tightened MaxSide = 1024 rejects 1025x1025
        byte[] tooWide = BuildSyntheticGif(1025, 100, (0, 0, 1025, 100));
        Assert.Null(SecurityGuards.InspectGif(tooWide));

        // Header 0x0 with tiny 1x1 frame 0 followed by 60 frames of 1024x1024 (~62.9M pixels > 40M MaxWork):
        // previously bypassed MaxWork because width/height froze at 1x1 after frame 0.
        var bombFrames = new List<(ushort, ushort, ushort, ushort)> { (0, 0, 1, 1) };
        for (int i = 0; i < 60; i++) bombFrames.Add((0, 0, 1024, 1024));
        byte[] bomb = BuildSyntheticGif(0, 0, bombFrames.ToArray());

        var inspected = SecurityGuards.InspectGif(bomb);
        Assert.NotNull(inspected);
        Assert.Equal(1024, inspected!.Width);
        Assert.Equal(1024, inspected.Height);
        // 40_000_000 / (1024*1024) = 38 max frames (never all 61)
        Assert.True(inspected.Frames <= 38, $"Expected <= 38 frames under 40M MaxWork, got {inspected.Frames}");
        Assert.Equal(0x3B, inspected.Data[^1]);
    }

    [Fact]
    public void GifDecoder_ComputeLastRequiredFrames_tracks_last_consumer_for_eviction()
    {
        // Frame 0 needed by frames 2 and 5; frame 3 needed by frame 6; adjacent refs (i-1) are ignored
        var last = SecurityGuards.ComputeLastRequiredFrames(new[] { -1, 0, 0, 2, 3, 0, 3, 6 });
        Assert.Equal(2, last.Count);
        Assert.Equal(5, last[0]);
        Assert.Equal(6, last[3]);
        Assert.False(last.ContainsKey(2));
        Assert.False(last.ContainsKey(6));
    }

    // ───────────── Focumon.SafeImage ─────────────

    [Theory]
    [InlineData("https://www.focumon.com/assets/focumon/mini/124-abc.png", true)]
    [InlineData("https://cdn.focumon.com/assets/focumon/battle/99.webp", true)]
    [InlineData("https://www.focumon.com/assets/focumon/mini/7.gif", true)]
    [InlineData("https://www.focumon.com/assets/focumon/mini/124.png?redirect=evil", false)]
    [InlineData("https://www.focumon.com/assets/focumon/mini/124.png#frag", false)]
    [InlineData("https://www.focumon.com/assets/focumon/mini/../logo/a.png", false)]
    [InlineData("https://www.focumon.com/assets/focumon/mini/%2e%2e/logo/a.png", false)]
    [InlineData("https://www.focumon.com/assets/focumon/mini/124.svg", false)]
    [InlineData("https://www.focumon.com/assets/focumon/mini/124.html", false)]
    [InlineData("https://www.focumon.com/assets/focumon/mini/124", false)]
    public void Focumon_SafeImage_rejects_query_fragment_traversal_and_non_image_extensions(string url, bool allowed)
    {
        Assert.Equal(allowed, Focumon.SafeImage(url) != null);
    }

    // ───────────── Design Import Hardening ─────────────

    [Theory]
    [InlineData("""{ "name": "Ghost Ink", "ink": "#00FFFFFF", "panel": "#FF000000" }""")]
    [InlineData("""{ "name": "Faint Ink", "ink": "#80FFFFFF", "panel": "#FF000000" }""")]
    [InlineData("""{ "name": "Invisible Panel", "ink": "#FFFFFFFF", "panel": "#00000000" }""")]
    [InlineData("""{ "name": "Invisible Glass Panel", "glass": true, "ink": "#FFFFFFFF", "panel": "#10000000" }""")]
    [InlineData("""{ "name": "Invisible Fill", "fill": ["#FF000000", "#00000000"] }""")]
    public void Design_Parse_rejects_transparent_ink_panel_and_fill_stops(string json)
    {
        Assert.False(Designs.Parse(json, out var design, out string? error));
        Assert.Null(design);
        Assert.Contains("transparent", error!, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void Design_Parse_strips_control_and_bidi_override_characters()
    {
        string json = "{\"name\":\"Safe\\u202EName\\u0007\",\"description\":\"Clean\\u2066Desc\\r\\nLine\"}";
        Assert.True(Designs.Parse(json, out var design, out string? error), error);
        Assert.Equal("SafeName", design!.Name);
        Assert.Equal("CleanDescLine", design.Description);
    }

    [Fact]
    public void Design_LoadImported_caps_at_64_files_and_skips_symlinks()
    {
        using var folder = new TempFolder();
        for (int i = 0; i < 75; i++)
            folder.File($"d{i:D3}.json", Encoding.UTF8.GetBytes($$"""{"name":"Theme {{i}}"}"""));

        var loaded = Designs.LoadImported(folder.Path);
        Assert.Equal(Designs.MaxImportedFiles, loaded.Count);

        if (OperatingSystem.IsLinux())
        {
            using var linkDir = new TempFolder();
            string outside = folder.File("outside.json", Encoding.UTF8.GetBytes("""{"name":"Outside"}"""));
            File.CreateSymbolicLink(Path.Combine(linkDir.Path, "linked.json"), outside);
            Assert.Empty(Designs.LoadImported(linkDir.Path));
        }
    }

    // ───────────── UpdateService Redirect Blocking & Detached Signature Helper ─────────────

    [Fact]
    public async Task UpdateService_blocks_redirects_to_untrusted_hosts_http_downgrade_and_loops()
    {
        // Redirect to attacker host -> blocked
        using (var svc = new UpdateService(new HttpClient(new StubRedirectHandler(HttpStatusCode.Found, "https://evil.example/Holm.zip"))))
            await Assert.ThrowsAsync<InvalidDataException>(() => svc.CheckAsync(new Version(1, 0, 0)));

        // HTTP downgrade redirect -> blocked
        using (var svc = new UpdateService(new HttpClient(new StubRedirectHandler(HttpStatusCode.Found, "http://github.com/ademerci/Holm/releases/latest"))))
            await Assert.ThrowsAsync<InvalidDataException>(() => svc.CheckAsync(new Version(1, 0, 0)));

        // Non-443 port redirect -> blocked
        using (var svc = new UpdateService(new HttpClient(new StubRedirectHandler(HttpStatusCode.Found, "https://objects.githubusercontent.com:8443/a.zip"))))
            await Assert.ThrowsAsync<InvalidDataException>(() => svc.CheckAsync(new Version(1, 0, 0)));

        // Infinite redirect loop on trusted host (> 5 hops) -> blocked
        using (var svc = new UpdateService(new HttpClient(new StubRedirectHandler(HttpStatusCode.Found, "https://api.github.com/repos/ademerci/Holm/releases/latest"))))
            await Assert.ThrowsAsync<InvalidDataException>(() => svc.CheckAsync(new Version(1, 0, 0)));

        // Valid single redirect onto allowlisted GitHub CDN host succeeds
        var okHandler = new SequenceHandler(
            Redirect(HttpStatusCode.Found, "https://objects.githubusercontent.com/github-production-release-asset/holm"),
            new HttpResponseMessage(HttpStatusCode.NotFound));
        using (var svc = new UpdateService(new HttpClient(okHandler)))
            Assert.Null(await svc.CheckAsync(new Version(1, 0, 0)));
        Assert.Equal(2, okHandler.Calls);
    }

    [Fact]
    public void UpdateService_VerifyDetachedSignature_accepts_valid_p256_and_rejects_tampering_or_other_curves()
    {
        byte[] payload = Encoding.UTF8.GetBytes("Holm-2.9.2-win-x64.zip");
        using var ecdsa = ECDsa.Create(ECCurve.NamedCurves.nistP256);
        byte[] pub = ecdsa.ExportSubjectPublicKeyInfo();

        byte[] p1363Sig = ecdsa.SignData(payload, HashAlgorithmName.SHA256, DSASignatureFormat.IeeeP1363FixedFieldConcatenation);
        byte[] derSig = ecdsa.SignData(payload, HashAlgorithmName.SHA256, DSASignatureFormat.Rfc3279DerSequence);

        Assert.True(UpdateService.VerifyDetachedSignature(payload, p1363Sig, pub));
        Assert.True(UpdateService.VerifyDetachedSignature(payload, derSig, pub));

        byte[] tampered = (byte[])payload.Clone();
        tampered[0] ^= 0xFF;
        Assert.False(UpdateService.VerifyDetachedSignature(tampered, p1363Sig, pub));
        Assert.False(UpdateService.VerifyDetachedSignature(tampered, derSig, pub));

        // P-384 key must be rejected even with a matching P-384 signature
        using var p384 = ECDsa.Create(ECCurve.NamedCurves.nistP384);
        byte[] p384Sig = p384.SignData(payload, HashAlgorithmName.SHA256, DSASignatureFormat.Rfc3279DerSequence);
        Assert.False(UpdateService.VerifyDetachedSignature(payload, p384Sig, p384.ExportSubjectPublicKeyInfo()));

        // File overload
        using var folder = new TempFolder();
        string file = folder.File("Holm.zip", payload);
        Assert.True(UpdateService.VerifyDetachedFileSignature(file, p1363Sig, pub));
        Assert.False(UpdateService.VerifyDetachedFileSignature(file, p1363Sig, new byte[] { 1, 2, 3 }));
    }

    [Fact]
    public void UpdateInstaller_HelperScript_enforces_reparse_point_checks_before_replace()
    {
        Assert.Contains("Assert-NotLink $plan.TargetPath", UpdateInstaller.HelperScript);
        Assert.Contains("Assert-NotLink $plan.BackupPath", UpdateInstaller.HelperScript);
        Assert.Contains("Assert-NotLink $plan.PendingPath", UpdateInstaller.HelperScript);
    }

    // ───────────── Linux Platform Pure-Logic Guards ─────────────

    [Fact]
    public void LinuxScreenPlatform_validates_portal_uris_ocr_paths_and_fully_qualified_PATH()
    {
        using var folder = new TempFolder();
        string shot = folder.File("shot.png", new byte[] { 0x89, (byte)'P', (byte)'N', (byte)'G', 0x0D, 0x0A, 0x1A, 0x0A });

        Assert.Equal(Path.GetFullPath(shot), LinuxScreenPlatform.ValidatePortalFileUri(new Uri(shot).AbsoluteUri));
        Assert.Null(LinuxScreenPlatform.ValidatePortalFileUri("file://evil.host/tmp/shot.png"));
        Assert.Null(LinuxScreenPlatform.ValidatePortalFileUri("https://example.com/shot.png"));
        Assert.Null(LinuxScreenPlatform.ValidatePortalFileUri(new Uri(shot).AbsoluteUri + "?q=1"));
        Assert.Null(LinuxScreenPlatform.ValidatePortalFileUri(new Uri(shot).AbsoluteUri + "#frag"));

        Assert.Equal(Path.GetFullPath(shot), LinuxScreenPlatform.ValidateOcrPath(shot));
        Assert.Null(LinuxScreenPlatform.ValidateOcrPath("-l"));
        Assert.Null(LinuxScreenPlatform.ValidateOcrPath("--psm=6"));
        Assert.Null(LinuxScreenPlatform.ValidateOcrPath("relative/shot.png"));
        Assert.Null(LinuxScreenPlatform.ValidateOcrPath(folder.Path)); // directory, not regular file

        // Relative PATH entries ('.' or 'relative/dir') must be ignored by FindExecutableInPath and LinuxSoundPlatform.FindInPath
        string exe = folder.File("fake-tool", Encoding.ASCII.GetBytes("#!/bin/sh\n"));
        char sep = Path.PathSeparator;
        Assert.Null(LinuxScreenPlatform.FindExecutableInPath("fake-tool", $".{sep}relative/dir"));
        Assert.Equal(exe, LinuxScreenPlatform.FindExecutableInPath("fake-tool", $".{sep}{folder.Path}"));
        Assert.Null(LinuxSoundPlatform.FindInPath("fake-tool", $".{sep}relative/dir"));
        Assert.Equal(exe, LinuxSoundPlatform.FindInPath("fake-tool", $".{sep}{folder.Path}"));

        // Oversized screenshot buffer rejected before native decode
        Assert.Null(LinuxScreenPlatform.DecodeImage(new byte[LinuxScreenPlatform.MaxScreenshotBytes + 1], 0, 0, 10, 10, allowScaledWhole: true));
    }

    [Fact]
    public void LinuxAutostartPlatform_escapes_percent_codes_and_rejects_newlines()
    {
        Assert.Equal("\"/opt/100%% safe/Holm\" \"--tag=%%u\"", LinuxAutostartPlatform.Exec(new[] { "/opt/100% safe/Holm", "--tag=%u" }));
        Assert.Throws<ArgumentException>(() => LinuxAutostartPlatform.Exec(new[] { "/opt/Holm\nExec=evil" }));
        Assert.Throws<ArgumentException>(() => LinuxAutostartPlatform.Exec(new[] { "/opt/Holm\rExec=evil" }));
    }

    [Fact]
    public void LinuxRemovableDrivesPlatform_requires_dev_prefix_for_block_devices()
    {
        using var folder = new TempFolder();
        string mounts = folder.File("mounts", Encoding.UTF8.GetBytes(
            "/dev/sdb1 /run/media/me/USB vfat rw 0 0\n" +
            "--help /run/media/me/EVIL fuse rw 0 0\n" +
            "tmpfs /run/media/me/TMP tmpfs rw 0 0\n" +
            "/dev/../etc/passwd /run/media/me/TRAV ext4 rw 0 0\n"));

        Assert.Equal("/dev/sdb1", LinuxRemovableDrivesPlatform.DeviceOf("/run/media/me/USB", mounts));
        Assert.Null(LinuxRemovableDrivesPlatform.DeviceOf("/run/media/me/EVIL", mounts));
        Assert.Null(LinuxRemovableDrivesPlatform.DeviceOf("/run/media/me/TMP", mounts));
        Assert.Null(LinuxRemovableDrivesPlatform.DeviceOf("/run/media/me/TRAV", mounts));
    }

    // ───────────── UnixIdentityPlatform, AccountSync, AccountKeys & Lockout ─────────────

    [Fact]
    public void UnixIdentityPlatform_roundtrips_secret_and_rejects_tampered_ciphertext()
    {
        using var folder = new TempFolder();
        string dir = Path.Combine(folder.Path, "id");
        var platform = new UnixIdentityPlatform(dir);
        byte[] secret = Encoding.UTF8.GetBytes("private-key-material");
        byte[] entropy = Encoding.UTF8.GetBytes("Holm test");

        byte[] sealedBytes = platform.Protect(secret, entropy);
        Assert.Equal(secret, platform.Unprotect(sealedBytes, entropy));

        byte[] tampered = (byte[])sealedBytes.Clone();
        tampered[^1] ^= 0x01;
        Assert.ThrowsAny<CryptographicException>(() => platform.Unprotect(tampered, entropy));
        Assert.ThrowsAny<CryptographicException>(() => platform.Unprotect(sealedBytes, Encoding.UTF8.GetBytes("wrong")));
    }

    [Fact]
    public void AccountKeys_Dispose_zeroes_VaultKey_and_FirebaseClient_validates_paths()
    {
        var keys = AccountKeys.Derive("user@example.com", "correct horse battery");
        Assert.Contains(keys.VaultKey, b => b != 0);
        keys.Dispose();
        Assert.All(keys.VaultKey, b => Assert.Equal(0, b));

        Assert.Equal("users/uid123/sync/profile", FirebaseClient.SafeDocumentPath("users/uid123/sync/profile"));
        Assert.Equal("users/a%2Bb/sync/profile", FirebaseClient.SafeDocumentPath("users/a%2Bb/sync/profile"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/../other/sync/profile"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/uid?key=evil"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/uid#frag"));
        // Percent-encoded traversal, delimiter injection, whitespace/CRLF, double-encoding, and malformed %XX must be rejected
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/%2e%2e/other/doc"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/%2E%2E/other/doc"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/a%2fb"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/a%5cb"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/a%3fb"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/a%23b"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/a%20b"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/a%0d%0ab"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/a\r\nb"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/%252e%252e/doc"));
        Assert.Throws<AccountException>(() => FirebaseClient.SafeDocumentPath("users/%ZZ/doc"));
    }

    [Fact]
    public void AccountSync_validates_profile_picture_friend_key_and_server_url()
    {
        // Valid tiny 1x1 PNG accepted
        const string validPng = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
        Assert.Equal(validPng, ProfileSync.CleanPicture(validPng));

        // Non-image, malformed base64, and oversized PNG (> 512px header) rejected
        Assert.Null(ProfileSync.CleanPicture("not-valid-base64!!!"));
        Assert.Null(ProfileSync.CleanPicture(Convert.ToBase64String(Encoding.UTF8.GetBytes("<script>alert(1)</script>"))));
        byte[] giantPngHeader = new byte[32];
        new byte[] { 0x89, (byte)'P', (byte)'N', (byte)'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, (byte)'I', (byte)'H', (byte)'D', (byte)'R', 0, 0, 0x04, 0x00, 0, 0, 0x04, 0x00 }
            .CopyTo(giantPngHeader, 0); // 1024x1024 > 512
        Assert.Null(ProfileSync.CleanPicture(Convert.ToBase64String(giantPngHeader)));

        // JPEG: valid 64x64 SOF0 accepted; malformed/truncated/oversized (1024x1024) JPEG rejected
        byte[] validJpeg =
        {
            0xFF, 0xD8, // SOI
            0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, // APP0 dummy
            0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x40, 0x00, 0x40, 0x01, 0x01, 0x11, 0x00, // SOF0 64x64
            0xFF, 0xD9, // EOI
        };
        Assert.NotNull(ProfileSync.CleanPicture(Convert.ToBase64String(validJpeg)));
        Assert.Null(ProfileSync.CleanPicture(Convert.ToBase64String(new byte[] { 0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x02, 0xFF, 0xD9 }))); // no SOF
        byte[] giantJpeg = (byte[])validJpeg.Clone();
        giantJpeg[13] = 0x04; giantJpeg[14] = 0x00; giantJpeg[15] = 0x04; giantJpeg[16] = 0x00; // 1024x1024 > 512
        Assert.Null(ProfileSync.CleanPicture(Convert.ToBase64String(giantJpeg)));

        // WebP: valid VP8/VP8L/VP8X (64x64) accepted; truncated/oversized (1024x1024) WebP rejected
        byte[] validVp8 = new byte[30];
        Encoding.ASCII.GetBytes("RIFF").CopyTo(validVp8, 0);
        Encoding.ASCII.GetBytes("WEBPVP8 ").CopyTo(validVp8, 8);
        validVp8[23] = 0x9D; validVp8[24] = 0x01; validVp8[25] = 0x2A;
        validVp8[26] = 64; validVp8[28] = 64; // 64x64
        Assert.NotNull(ProfileSync.CleanPicture(Convert.ToBase64String(validVp8)));
        byte[] giantVp8 = (byte[])validVp8.Clone();
        giantVp8[26] = 0x00; giantVp8[27] = 0x04; giantVp8[28] = 0x00; giantVp8[29] = 0x04; // 1024x1024 > 512
        Assert.Null(ProfileSync.CleanPicture(Convert.ToBase64String(giantVp8)));
        Assert.Null(ProfileSync.CleanPicture(Convert.ToBase64String(Encoding.ASCII.GetBytes("RIFF\x10\x00\x00\x00WEBPJUNK"))));

        byte[] validVp8L = new byte[25];
        Encoding.ASCII.GetBytes("RIFF").CopyTo(validVp8L, 0);
        Encoding.ASCII.GetBytes("WEBPVP8L").CopyTo(validVp8L, 8);
        validVp8L[20] = 0x2F;
        uint vp8lBits = 63u | (63u << 14); // 64x64
        BitConverter.GetBytes(vp8lBits).CopyTo(validVp8L, 21);
        Assert.NotNull(ProfileSync.CleanPicture(Convert.ToBase64String(validVp8L)));
        byte[] giantVp8L = (byte[])validVp8L.Clone();
        BitConverter.GetBytes(1023u | (1023u << 14)).CopyTo(giantVp8L, 21); // 1024x1024 > 512
        Assert.Null(ProfileSync.CleanPicture(Convert.ToBase64String(giantVp8L)));

        byte[] validVp8X = new byte[30];
        Encoding.ASCII.GetBytes("RIFF").CopyTo(validVp8X, 0);
        Encoding.ASCII.GetBytes("WEBPVP8X").CopyTo(validVp8X, 8);
        BitConverter.GetBytes(10u).CopyTo(validVp8X, 16);
        validVp8X[24] = 63; validVp8X[27] = 63; // 64x64
        Assert.NotNull(ProfileSync.CleanPicture(Convert.ToBase64String(validVp8X)));
        byte[] giantVp8X = (byte[])validVp8X.Clone();
        giantVp8X[24] = 0xFF; giantVp8X[25] = 0x03; // 1024 > 512
        Assert.Null(ProfileSync.CleanPicture(Convert.ToBase64String(giantVp8X)));

        // ProfileSync.Merge drops invalid remote picture while keeping safe profile fields
        var settings = new AppSettings { ProfileName = "Local" };
        var pState = new SyncState();
        ProfileSync.Merge(settings, pState, new ProfilePayload
        {
            Name = "Remote",
            Picture = Convert.ToBase64String(Encoding.UTF8.GetBytes("not-an-image")),
            Stamp = 100,
        }, 200);
        Assert.Equal("Remote", settings.ProfileName);
        Assert.Null(settings.ProfilePicture);

        // FriendsSync: rejects non-P256 keys and unsafe/non-443/path servers
        using var p256 = ECDiffieHellman.Create(ECCurve.NamedCurves.nistP256);
        using var p384 = ECDiffieHellman.Create(ECCurve.NamedCurves.nistP384);
        string goodKey = FriendIdentity.Base64Url(p256.ExportSubjectPublicKeyInfo());
        string p384Key = FriendIdentity.Base64Url(p384.ExportSubjectPublicKeyInfo());

        Assert.True(FriendsSync.IsValidFriendKey(goodKey));
        Assert.False(FriendsSync.IsValidFriendKey(p384Key));
        Assert.False(FriendsSync.IsValidFriendKey("not-a-key"));

        Assert.Equal("https://relay.holmnotch.ch", FriendsSync.CleanServer("https://relay.holmnotch.ch/"));
        Assert.Null(FriendsSync.CleanServer("https://relay.holmnotch.ch:8443"));
        Assert.Null(FriendsSync.CleanServer("https://relay.holmnotch.ch/subpath"));
        Assert.Null(FriendsSync.CleanServer("https://192.168.1.5"));
        Assert.Null(FriendsSync.CleanServer("http://relay.holmnotch.ch"));

        var fState = new SyncState();
        string paddedGoodKey = goodKey + "==";
        var remoteFriends = new FriendsPayload
        {
            Friends =
            {
                new SyncedFriend { Key = p384Key, Topic = "wnf-bad", Name = "Mallory", Added = 10 },
                new SyncedFriend { Key = "garbage", Topic = "wnf-bad2", Name = "Evil", Added = 10 },
                new SyncedFriend { Key = goodKey, Topic = "../evil/topic", Name = "BadTopic1", Added = 10 },
                new SyncedFriend { Key = goodKey, Topic = "wnf-bad?x=1", Name = "BadTopic2", Added = 10 },
                new SyncedFriend { Key = goodKey, Topic = new string('a', 65), Name = "TooLongTopic", Added = 10 },
                new SyncedFriend { Key = paddedGoodKey, Topic = "wnf-good", Name = "Alice", Server = "https://relay.holmnotch.ch:8443/evil", Picture = "abc", Added = 10 },
            },
        };
        var (merged, _, _) = FriendsSync.Merge(Array.Empty<Friend>(), fState, remoteFriends, 20);
        var alice = Assert.Single(merged);
        Assert.Equal(goodKey, alice.Key); // padded key canonicalized on ingress
        Assert.Equal("wnf-good", alice.Topic);
        Assert.Null(alice.Server);   // unsafe non-443/subpath stripped
        Assert.Null(alice.Picture);  // invalid non-image stripped
    }

    [Fact]
    public void ProgressiveLockoutDelay_escalates_after_5_failures_and_caps_at_300s()
    {
        Assert.Equal(TimeSpan.Zero, SecurityGuards.ProgressiveLockoutDelay(0));
        Assert.Equal(TimeSpan.Zero, SecurityGuards.ProgressiveLockoutDelay(4));
        Assert.Equal(TimeSpan.FromSeconds(5), SecurityGuards.ProgressiveLockoutDelay(5));
        Assert.Equal(TimeSpan.FromSeconds(10), SecurityGuards.ProgressiveLockoutDelay(6));
        Assert.Equal(TimeSpan.FromSeconds(20), SecurityGuards.ProgressiveLockoutDelay(7));
        Assert.Equal(TimeSpan.FromSeconds(40), SecurityGuards.ProgressiveLockoutDelay(8));
        Assert.Equal(TimeSpan.FromSeconds(300), SecurityGuards.ProgressiveLockoutDelay(20));
    }

#if HOLM_WINDOWS_TESTS
    [Fact]
    public void Windows_shell_and_dictation_enforce_uri_appid_and_install_path_guards()
    {
        var shell = new WindowsShellPlatform();
        Assert.False(shell.OpenApp("evil /select,C:\\Windows\\System32\\calc.exe"));
        Assert.False(shell.OpenApp("..\\cmd.exe"));
        Assert.Throws<InvalidOperationException>(() => shell.Open("ms-msdt:/id PCWDiagnostic"));
        Assert.Throws<InvalidOperationException>(() => shell.Open("file:///C:/Windows/win.ini"));
        Assert.Throws<InvalidOperationException>(() => shell.Open(@"\\evil.example\share\payload.exe"));
        Assert.Throws<InvalidOperationException>(() => shell.Reveal("C:\\Windows\\\" /c calc"));

        using var folder = new TempFolder();
        string handy = folder.File("handy.exe", new byte[] { (byte)'M', (byte)'Z' });
        string other = folder.File("other.exe", new byte[] { (byte)'M', (byte)'Z' });
        Assert.True(WindowsDictationPlatform.IsVerifiedInstallPath(handy, handy));
        Assert.False(WindowsDictationPlatform.IsVerifiedInstallPath(other, handy));
        Assert.False(WindowsDictationPlatform.IsVerifiedInstallPath(handy, null));
    }

    [Fact]
    public async Task HandyBridge_blocks_untrusted_redirects_on_release_and_download()
    {
        using var http = new HttpClient(new StubRedirectHandler(HttpStatusCode.Found, "https://evil.example/Handy_x64-setup.exe"));
        await Assert.ThrowsAsync<InvalidDataException>(() => HandyBridge.FindInstallerUrlAsync(http, CancellationToken.None));
        await Assert.ThrowsAsync<InvalidDataException>(() => HandyBridge.DownloadInstallerAsync(
            http,
            "https://github.com/cjpais/Handy/releases/download/v1.0.0/Handy_1.0.0_x64-setup.exe",
            new string('a', 64),
            CancellationToken.None));
    }
#endif

    // ───────────── Test HTTP helpers ─────────────

    static HttpResponseMessage Redirect(HttpStatusCode status, string location)
    {
        var resp = new HttpResponseMessage(status);
        resp.Headers.Location = new Uri(location);
        return resp;
    }

    sealed class StubRedirectHandler : HttpMessageHandler
    {
        readonly HttpStatusCode _status;
        readonly string _location;
        public StubRedirectHandler(HttpStatusCode status, string location) { _status = status; _location = location; }
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
            => Task.FromResult(Redirect(_status, _location));
    }

    sealed class SequenceHandler : HttpMessageHandler
    {
        readonly Queue<HttpResponseMessage> _responses;
        public int Calls { get; private set; }
        public SequenceHandler(params HttpResponseMessage[] responses) => _responses = new Queue<HttpResponseMessage>(responses);
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            Calls++;
            return Task.FromResult(_responses.Count > 0 ? _responses.Dequeue() : new HttpResponseMessage(HttpStatusCode.InternalServerError));
        }
    }
}
