using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch;

/// <summary>
/// Shared security primitives for Holm: SSRF IP/URI guards, dangerous file-open extension blocking,
/// private Unix directory/file permissions (0700/0600), and strict NIST P-256 SPKI validation.
/// </summary>
public static class SecurityGuards
{
    public const string NistP256Oid = "1.2.840.10045.3.1.7";

    /// <summary>
    /// Internal test-only switch allowing loopback HTTP/IP targets when unit tests spin up local fake servers.
    /// Production code never sets this.
    /// </summary>
    internal static bool AllowLoopbackForTests { get; set; }

    internal static bool IsTestLoopbackAllowed() => AllowLoopbackForTests || FriendsService.AllowLoopbackServers;

    static readonly HashSet<string> DangerousOpenExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        // Windows executables, libraries, scripts, shortcuts, installers, control-panel & shell items
        ".exe", ".dll", ".bat", ".cmd", ".com", ".pif", ".scr", ".msi", ".msp", ".msix", ".appx",
        ".ps1", ".psm1", ".psd1", ".ps2", ".ps1xml", ".vbs", ".vbe", ".vb", ".js", ".jse", ".wsf", ".wsh", ".ws", ".wsc",
        ".hta", ".lnk", ".url", ".reg", ".inf", ".cpl", ".msc", ".chm", ".gadget", ".scf",
        ".settingcontent-ms", ".library-ms", ".application", ".jnlp", ".sct", ".shb", ".shs",
        ".appref-ms", ".psc1", ".job", ".ins", ".isp", ".ocx", ".sys", ".drv", ".ahk", ".au3", ".website",
        // Cross-platform / Unix / macOS / mobile executables, launchers, scripts & packages
        ".desktop", ".sh", ".bash", ".zsh", ".csh", ".ksh", ".fish", ".appimage", ".jar",
        ".py", ".pyw", ".pyc", ".rb", ".pl", ".pm", ".lua", ".tcl", ".php", ".phtml",
        ".command", ".app", ".apk", ".dmg", ".pkg", ".deb", ".rpm", ".run", ".bin", ".snap", ".flatpak", ".webloc",
        // systemd units: executable service entries a file manager may hand to systemctl
        ".service", ".socket", ".timer", ".target", ".mount", ".automount", ".swap", ".path",
        // Disk images that auto-mount and bypass MotW or host payloads
        ".iso", ".img", ".vhd", ".vhdx",
        // Macro-enabled Office documents, templates & add-ins
        ".docm", ".xlsm", ".pptm", ".dotm", ".xltm", ".potm", ".xlam", ".ppam", ".xll", ".wll",
        // Windows remote-desktop, search, diagnostic, theme, web-query, installer, package, DB, cert & scriptable web files
        ".rdp", ".search-ms", ".searchconnector-ms", ".diagcab", ".theme", ".themepack", ".iqy", ".slk",
        ".appinstaller", ".msixbundle", ".appxbundle", ".msu", ".cab", ".wim", ".vsto", ".xbap", ".cdxml", ".xaml",
        ".ade", ".adp", ".mdb", ".mde", ".accdb", ".hlp", ".cer", ".crt", ".pfx", ".p12",
        ".pyz", ".pyzw", ".mht", ".mhtml", ".svg",
    };

    static readonly Regex LinuxAppIdRegex = new(@"\A[A-Za-z0-9][A-Za-z0-9._@-]{0,127}\z", RegexOptions.Compiled);
    static readonly Regex WindowsAppIdRegex = new(@"\A[A-Za-z0-9][A-Za-z0-9._!-]{0,199}\z", RegexOptions.Compiled);
    static readonly Regex MsSettingsUriRegex = new(@"\Ams-settings:[a-z0-9-]{1,64}\z", RegexOptions.Compiled | RegexOptions.IgnoreCase);
    static readonly Regex MessengerSchemeUriRegex = new(@"\A(whatsapp|discord|tg|slack):[A-Za-z0-9/_?&=%.-]{0,200}\z", RegexOptions.Compiled | RegexOptions.IgnoreCase);

    /// <summary>
    /// True if opening <paramref name="pathOrName"/> with the OS default handler (<c>ShellExecute</c>/<c>xdg-open</c>)
    /// could execute code, run a script, follow a shortcut/launcher, or mount a disk image.
    /// </summary>
    public static bool IsDangerousOpenExtension(string? pathOrName)
    {
        if (string.IsNullOrWhiteSpace(pathOrName)) return true;
        string trimmed = pathOrName.Trim().TrimEnd('.', ' ');
        if (trimmed.Length == 0) return true;
        string ext = Path.GetExtension(trimmed);
        return ext.Length > 0 && DangerousOpenExtensions.Contains(ext);
    }

    /// <summary>
    /// True when <paramref name="header"/> begins with executable, script, or desktop-launcher magic bytes:
    /// PE/MZ (<c>MZ</c>), ELF (<c>\x7FELF</c>), shebang (<c>#!</c>), or Freedesktop launcher (<c>[Desktop Entry]</c>).
    /// </summary>
    public static bool HasDangerousMagicBytes(ReadOnlySpan<byte> header)
    {
        if (header.Length >= 2 && header[0] == (byte)'M' && header[1] == (byte)'Z') return true;
        if (header.Length >= 4 && header[0] == 0x7F && header[1] == (byte)'E' && header[2] == (byte)'L' && header[3] == (byte)'F') return true;

        // Skip optional UTF-8 BOM before text-based launcher / shebang checks.
        if (header.Length >= 3 && header[0] == 0xEF && header[1] == 0xBB && header[2] == 0xBF)
            header = header[3..];

        if (header.Length >= 2 && header[0] == (byte)'#' && header[1] == (byte)'!') return true;

        // Skip leading ASCII whitespace and '#' comment lines before checking for [Desktop Entry].
        int i = 0;
        while (i < header.Length)
        {
            while (i < header.Length && header[i] is (byte)' ' or (byte)'\t' or (byte)'\r' or (byte)'\n') i++;
            if (i < header.Length && header[i] == (byte)'#')
            {
                while (i < header.Length && header[i] != (byte)'\n') i++;
                continue;
            }
            break;
        }
        ReadOnlySpan<byte> rest = header[i..];
        ReadOnlySpan<byte> desktopEntry = "[Desktop Entry]"u8;
        if (rest.Length >= desktopEntry.Length)
        {
            bool match = true;
            for (int j = 0; j < desktopEntry.Length; j++)
            {
                byte a = rest[j];
                byte b = desktopEntry[j];
                if (a >= (byte)'A' && a <= (byte)'Z') a = (byte)(a + 32);
                if (b >= (byte)'A' && b <= (byte)'Z') b = (byte)(b + 32);
                if (a != b) { match = false; break; }
            }
            if (match) return true;
        }
        return false;
    }

    /// <summary>
    /// Reads the leading bytes of <paramref name="path"/> (without following symlinks) and returns true if it
    /// looks like an executable, script, desktop launcher, or link.
    /// </summary>
    public static bool HasDangerousFileHeader(string? path)
    {
        if (string.IsNullOrWhiteSpace(path)) return true;
        if (Directory.Exists(path)) return IsLink(path);
        if (IsLink(path)) return true;
        if (!File.Exists(path)) return false;
        try
        {
            Span<byte> header = stackalloc byte[256];
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            int read = stream.ReadAtLeast(header, header.Length, throwOnEndOfStream: false);
            return read > 0 && HasDangerousMagicBytes(header[..read]);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            return true; // fail closed if an untrusted file cannot be inspected
        }
    }

    /// <summary>
    /// Stricter check for untrusted received/downloaded files: blocks all <see cref="IsDangerousOpenExtension"/>
    /// extensions, extensionless files, symlinks, and files whose leading magic bytes identify an executable,
    /// script, or desktop launcher.
    /// </summary>
    public static bool IsDangerousReceivedFile(string? path)
    {
        if (string.IsNullOrWhiteSpace(path)) return true;
        string trimmed = path.Trim().TrimEnd('.', ' ');
        if (trimmed.Length == 0) return true;
        if (IsDangerousOpenExtension(trimmed)) return true;
        if (Path.GetExtension(trimmed).Length == 0) return true;
        if (IsLink(path)) return true;
        return File.Exists(path) && HasDangerousFileHeader(path);
    }

    /// <summary>Strict Linux desktop-entry / <c>gtk-launch</c> identifier validation (no leading '-', no '=', no traversal).</summary>
    public static bool IsSafeLinuxAppId(string? appId)
        => !string.IsNullOrWhiteSpace(appId)
           && LinuxAppIdRegex.IsMatch(appId)
           && !appId.Contains("..", StringComparison.Ordinal);

    /// <summary>Strict Windows AUMID validation for <c>shell:AppsFolder\&lt;appId&gt;</c> (no whitespace, quotes, slashes, or traversal).</summary>
    public static bool IsSafeWindowsAppId(string? appId)
        => !string.IsNullOrWhiteSpace(appId)
           && WindowsAppIdRegex.IsMatch(appId)
           && !appId.Contains("..", StringComparison.Ordinal);

    /// <summary>True if <paramref name="appId"/> is safe to hand to <c>OpenApp</c> on the current OS.</summary>
    public static bool IsSafeAppId(string? appId)
        => OperatingSystem.IsWindows() ? IsSafeWindowsAppId(appId) : IsSafeLinuxAppId(appId);

    /// <summary>
    /// Validates a local filesystem path for revealing in the file manager: rejects quotes, control characters,
    /// UNC/device paths, and leading '-'; canonicalizes via <see cref="Path.GetFullPath(string)"/> and trims any
    /// non-root trailing separator so Windows Explorer's <c>/select,"path"</c> quoting cannot be broken.
    /// </summary>
    public static bool TryNormalizeRevealPath(string? path, out string normalized)
    {
        normalized = "";
        if (string.IsNullOrWhiteSpace(path) || path.Length > 4096) return false;
        foreach (char c in path)
            if (char.IsControl(c) || c == '"') return false;
        string trimmed = path.Trim();
        if (trimmed.Length == 0 || trimmed[0] == '-') return false;
        if (trimmed.StartsWith(@"\\", StringComparison.Ordinal) || trimmed.StartsWith("//", StringComparison.Ordinal)) return false;
        if (!Path.IsPathRooted(trimmed)) return false;

        string full;
        try { full = Path.GetFullPath(trimmed); }
        catch (Exception ex) when (ex is ArgumentException or NotSupportedException or PathTooLongException) { return false; }

        if (full.Length == 0 || full[0] == '-'
            || full.StartsWith(@"\\", StringComparison.Ordinal) || full.StartsWith("//", StringComparison.Ordinal)
            || full.Contains('"') || full.Any(char.IsControl))
            return false;

        string? root = Path.GetPathRoot(full);
        if (!string.IsNullOrEmpty(root) && full.Length > root.Length)
            full = full.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar);

        normalized = full;
        return normalized.Length > 0;
    }

    /// <summary>
    /// Centralized guard for <c>IShellPlatform.Open</c>: allows only <c>https://</c> URLs, explicit allowlisted
    /// OS/messenger schemes (<c>ms-settings:</c>, <c>whatsapp:</c>, <c>discord:</c>, <c>tg:</c>, <c>slack:</c>),
    /// or existing canonical local non-symlink paths. Rejects UNC paths, leading <c>-</c>, <c>file://</c>,
    /// <c>javascript:</c>, <c>smb://</c>, <c>ms-msdt:</c>, <c>search-ms:</c>, <c>http://</c>, and control chars.
    /// </summary>
    public static bool IsSafeOpenTarget(string? target) => TryNormalizeOpenTarget(target, out _);

    public static bool TryNormalizeOpenTarget(string? target, out string normalized)
    {
        normalized = "";
        if (string.IsNullOrWhiteSpace(target) || target.Length > 4096) return false;
        foreach (char c in target)
            if (char.IsControl(c)) return false;
        string trimmed = target.Trim();
        if (trimmed.Length == 0 || trimmed[0] == '-') return false;

        // Allowlisted https:// URLs
        if (trimmed.StartsWith("https://", StringComparison.OrdinalIgnoreCase))
        {
            if (trimmed.Length > 2048 || trimmed.Any(char.IsWhiteSpace)) return false;
            if (!Uri.TryCreate(trimmed, UriKind.Absolute, out var uri)) return false;
            if (!string.Equals(uri.Scheme, Uri.UriSchemeHttps, StringComparison.OrdinalIgnoreCase)) return false;
            if (string.IsNullOrWhiteSpace(uri.Host)) return false;
            normalized = uri.AbsoluteUri;
            return true;
        }

        // Allowlisted OS settings & messenger schemes
        if (MsSettingsUriRegex.IsMatch(trimmed) || MessengerSchemeUriRegex.IsMatch(trimmed))
        {
            normalized = trimmed;
            return true;
        }

        // Reject UNC paths and protocol-relative URIs
        if (trimmed.StartsWith(@"\\", StringComparison.Ordinal) || trimmed.StartsWith("//", StringComparison.Ordinal))
            return false;

        // Reject any other URI scheme (file://, javascript:, smb://, ms-msdt:, search-ms:, http://, ftp://, etc.)
        // Note: a Windows drive path like C:\foo has a single ASCII letter before ':' followed by '\' or '/'.
        int colon = trimmed.IndexOf(':');
        if (colon >= 0)
        {
            bool windowsDrive = colon == 1 && char.IsAsciiLetter(trimmed[0])
                                && trimmed.Length >= 3 && (trimmed[2] == '\\' || trimmed[2] == '/');
            if (!windowsDrive) return false;
        }

        if (!Path.IsPathRooted(trimmed)) return false;

        string full;
        try { full = Path.GetFullPath(trimmed); }
        catch (Exception ex) when (ex is ArgumentException or NotSupportedException or PathTooLongException) { return false; }

        if (full.Length == 0 || full[0] == '-'
            || full.StartsWith(@"\\", StringComparison.Ordinal) || full.StartsWith("//", StringComparison.Ordinal)
            || full.Any(char.IsControl))
            return false;

        if (!File.Exists(full) && !Directory.Exists(full)) return false;
        if (IsLink(full)) return false;

        normalized = full;
        return true;
    }

    /// <summary>
    /// True only for globally routable public IPv4/IPv6 addresses. Rejects loopback, RFC1918 private,
    /// link-local, multicast, unspecified, CGNAT (100.64.0.0/10), IPv6 ULA (fc00::/7), IPv4-mapped
    /// private/non-public addresses, documentation, benchmarking, 6to4, Teredo, and reserved ranges.
    /// </summary>
    public static bool IsPublicIp(IPAddress? address)
    {
        if (address == null) return false;
        if (address.IsIPv4MappedToIPv6) address = address.MapToIPv4();

        if (address.AddressFamily == AddressFamily.InterNetwork)
        {
            Span<byte> b = stackalloc byte[4];
            if (!address.TryWriteBytes(b, out int written) || written != 4) return false;

            if (b[0] == 0) return false;                                 // 0.0.0.0/8 unspecified / "this network"
            if (b[0] == 10) return false;                                // 10.0.0.0/8 RFC1918
            if (b[0] == 100 && (b[1] & 0xC0) == 64) return false;        // 100.64.0.0/10 CGNAT (RFC6598)
            if (b[0] == 127) return false;                               // 127.0.0.0/8 loopback
            if (b[0] == 169 && b[1] == 254) return false;                // 169.254.0.0/16 link-local / cloud IMDS
            if (b[0] == 172 && b[1] >= 16 && b[1] <= 31) return false;   // 172.16.0.0/12 RFC1918
            if (b[0] == 192 && b[1] == 0 && b[2] == 0) return false;     // 192.0.0.0/24 IETF protocol assignments
            if (b[0] == 192 && b[1] == 0 && b[2] == 2) return false;     // 192.0.2.0/24 TEST-NET-1
            if (b[0] == 192 && b[1] == 168) return false;                // 192.168.0.0/16 RFC1918
            if (b[0] == 198 && (b[1] == 18 || b[1] == 19)) return false; // 198.18.0.0/15 benchmarking
            if (b[0] == 198 && b[1] == 51 && b[2] == 100) return false;  // 198.51.100.0/24 TEST-NET-2
            if (b[0] == 203 && b[1] == 0 && b[2] == 113) return false;   // 203.0.113.0/24 TEST-NET-3
            if (b[0] >= 224) return false;                               // 224.0.0.0/4 multicast + 240.0.0.0/4 reserved/broadcast
            return true;
        }

        if (address.AddressFamily == AddressFamily.InterNetworkV6)
        {
            if (IPAddress.IsLoopback(address) || address.Equals(IPAddress.IPv6None)
                || address.IsIPv6LinkLocal || address.IsIPv6SiteLocal || address.IsIPv6Multicast
                || address.IsIPv6Teredo)
                return false;

            Span<byte> b = stackalloc byte[16];
            if (!address.TryWriteBytes(b, out int written) || written != 16) return false;

            if ((b[0] & 0xFE) == 0xFC) return false;                     // fc00::/7 ULA
            if (b[0] == 0xFE && (b[1] & 0xC0) == 0x80) return false;     // fe80::/10 link-local
            if (b[0] == 0xFF) return false;                              // ff00::/8 multicast
            // Only global unicast (2000::/3) is globally routable; excludes ::/128, ::1, 64:ff9b::/96, 100::/64, etc.
            if ((b[0] & 0xE0) != 0x20) return false;
            if (b[0] == 0x20 && b[1] == 0x01 && b[2] == 0x0D && b[3] == 0xB8) return false; // 2001:db8::/32 documentation
            if (b[0] == 0x20 && b[1] == 0x01 && b[2] == 0x00 && b[3] == 0x00) return false; // 2001::/32 Teredo
            if (b[0] == 0x20 && b[1] == 0x02) return false;              // 2002::/16 6to4 (may embed private IPv4)
            return true;
        }

        return false;
    }

    static bool IsAllowedConnectIp(IPAddress ip, bool allowLoopbackWhenTesting)
        => IsPublicIp(ip) || (allowLoopbackWhenTesting && IsTestLoopbackAllowed() && IPAddress.IsLoopback(ip));

    /// <summary>
    /// Validates that <paramref name="url"/> is an absolute HTTPS URL without userinfo, query, or fragment,
    /// targeting a public host/IP (or loopback HTTP when <paramref name="allowLoopbackWhenTesting"/> and the
    /// internal test hook are enabled).
    /// </summary>
    public static bool IsSafePublicHttpsUri(string? url, bool allowLoopbackWhenTesting = false)
    {
        if (string.IsNullOrWhiteSpace(url)) return false;
        if (url.Length is < 8 or > 2048 || url.Any(c => char.IsWhiteSpace(c) || char.IsControl(c))) return false;
        if (!Uri.TryCreate(url, UriKind.Absolute, out var uri)) return false;
        // Also reject empty '@', '?' and '#' markers that Uri.UserInfo/Query/Fragment report as empty strings.
        if (url.Contains('@') || url.Contains('?') || url.Contains('#')
            || !string.IsNullOrEmpty(uri.UserInfo) || !string.IsNullOrEmpty(uri.Query) || !string.IsNullOrEmpty(uri.Fragment))
            return false;

        bool loopbackAllowed = allowLoopbackWhenTesting && IsTestLoopbackAllowed();
        if (uri.Scheme == Uri.UriSchemeHttp)
        {
            if (!loopbackAllowed) return false;
            return uri.IsLoopback || uri.Host.Equals("localhost", StringComparison.OrdinalIgnoreCase);
        }
        if (uri.Scheme != Uri.UriSchemeHttps) return false;

        if (uri.HostNameType is UriHostNameType.IPv4 or UriHostNameType.IPv6)
            return IPAddress.TryParse(uri.Host, out var ip) && IsAllowedConnectIp(ip, allowLoopbackWhenTesting);

        if (uri.HostNameType != UriHostNameType.Dns) return false;
        string host = uri.Host.TrimEnd('.');
        if (host.Equals("localhost", StringComparison.OrdinalIgnoreCase))
            return loopbackAllowed;
        if (!host.Contains('.') || host.EndsWith(".local", StringComparison.OrdinalIgnoreCase)
            || host.EndsWith(".localhost", StringComparison.OrdinalIgnoreCase)
            || host.EndsWith(".lan", StringComparison.OrdinalIgnoreCase)
            || host.EndsWith(".internal", StringComparison.OrdinalIgnoreCase)
            || host.EndsWith(".home", StringComparison.OrdinalIgnoreCase)
            || host.EndsWith(".test", StringComparison.OrdinalIgnoreCase)
            || host.EndsWith(".invalid", StringComparison.OrdinalIgnoreCase))
            return false;

        return true;
    }

    /// <summary>
    /// A <see cref="SocketsHttpHandler"/> that resolves DNS in <c>ConnectCallback</c>, verifies every resolved
    /// IP with <see cref="IsPublicIp"/>, and connects directly to the validated IP (preventing SSRF and DNS rebinding).
    /// </summary>
    public static SocketsHttpHandler CreateSafeHttpHandler(bool allowRedirects = false, bool allowLoopbackWhenTesting = false)
    {
        return new SocketsHttpHandler
        {
            AllowAutoRedirect = allowRedirects,
            ConnectTimeout = TimeSpan.FromSeconds(15),
            PooledConnectionIdleTimeout = TimeSpan.FromMinutes(2),
            ConnectCallback = async (context, ct) =>
            {
                string host = context.DnsEndPoint.Host;
                IPAddress[] addresses;
                if (IPAddress.TryParse(host, out var literal))
                    addresses = new[] { literal };
                else
                    addresses = await Dns.GetHostAddressesAsync(host, ct).ConfigureAwait(false);

                if (addresses.Length == 0)
                    throw new HttpRequestException($"No addresses found for {host}.");

                foreach (var ip in addresses)
                {
                    if (!IsAllowedConnectIp(ip, allowLoopbackWhenTesting))
                        throw new HttpRequestException($"Blocked connection to non-public address for {host}.");
                }

                Exception? lastError = null;
                foreach (var ip in addresses)
                {
                    var socket = new Socket(ip.AddressFamily, SocketType.Stream, ProtocolType.Tcp) { NoDelay = true };
                    try
                    {
                        await socket.ConnectAsync(new IPEndPoint(ip, context.DnsEndPoint.Port), ct).ConfigureAwait(false);
                        return new NetworkStream(socket, ownsSocket: true);
                    }
                    catch (Exception ex) when (ex is not OperationCanceledException)
                    {
                        socket.Dispose();
                        lastError = ex;
                    }
                }
                throw new HttpRequestException($"Couldn't connect to {host}.", lastError);
            },
        };
    }

    const int MaxGitHubRedirects = 5;

    /// <summary>
    /// True only for HTTPS URIs on default port 443 without userinfo targeting <c>api.github.com</c>,
    /// <c>github.com</c>, or <c>*.githubusercontent.com</c>.
    /// </summary>
    public static bool IsAllowedGitHubUri(Uri? uri)
    {
        if (uri == null || !uri.IsAbsoluteUri) return false;
        if (!string.Equals(uri.Scheme, Uri.UriSchemeHttps, StringComparison.OrdinalIgnoreCase)) return false;
        if (!uri.IsDefaultPort || !string.IsNullOrEmpty(uri.UserInfo)) return false;
        if (uri.HostNameType != UriHostNameType.Dns) return false;
        string host = uri.Host.TrimEnd('.');
        return host.Equals("api.github.com", StringComparison.OrdinalIgnoreCase)
            || host.Equals("github.com", StringComparison.OrdinalIgnoreCase)
            || host.Equals("githubusercontent.com", StringComparison.OrdinalIgnoreCase)
            || host.EndsWith(".githubusercontent.com", StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>
    /// Sends an HTTP GET request and manually follows up to 5 redirects, enforcing HTTPS and the GitHub host
    /// allowlist on every redirect hop. Works cleanly with both safe handlers and injected test handlers.
    /// </summary>
    public static async Task<HttpResponseMessage> SendWithGitHubRedirectsAsync(
        HttpClient http, Func<Uri, HttpRequestMessage> buildRequest, Uri initialUri, CancellationToken ct)
    {
        if (!IsAllowedGitHubUri(initialUri))
            throw new InvalidDataException("Refused request to non-GitHub URL.");

        Uri current = initialUri;
        for (int hop = 0; hop <= MaxGitHubRedirects; hop++)
        {
            using var request = buildRequest(current);
            var response = await http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, ct).ConfigureAwait(false);
            if (!IsRedirectStatus(response.StatusCode))
                return response;

            Uri? location = response.Headers.Location;
            response.Dispose();
            if (hop == MaxGitHubRedirects)
                throw new InvalidDataException("Too many redirects while contacting GitHub.");
            if (location == null)
                throw new InvalidDataException("GitHub redirect did not include a Location header.");

            Uri next = location.IsAbsoluteUri ? location : new Uri(current, location);
            if (!IsAllowedGitHubUri(next))
                throw new InvalidDataException("Blocked redirect to untrusted host or non-HTTPS URL.");
            current = next;
        }
        throw new InvalidDataException("Too many redirects while contacting GitHub.");
    }

    static bool IsRedirectStatus(HttpStatusCode code)
        => code is HttpStatusCode.MovedPermanently
            or HttpStatusCode.Found
            or HttpStatusCode.SeeOther
            or HttpStatusCode.TemporaryRedirect
            or HttpStatusCode.PermanentRedirect;

    // ───────────── Private Unix directories & files (0700 / 0600) ─────────────

    static readonly UnixFileMode PrivateDirMode = UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute;
    static readonly UnixFileMode PrivateFileMode = UnixFileMode.UserRead | UnixFileMode.UserWrite;
    static readonly UnixFileMode GroupOrOtherBits =
        UnixFileMode.GroupRead | UnixFileMode.GroupWrite | UnixFileMode.GroupExecute |
        UnixFileMode.OtherRead | UnixFileMode.OtherWrite | UnixFileMode.OtherExecute;

    /// <summary>True when <paramref name="path"/> is a symbolic link or reparse point, also a dangling one; a path that does not exist is not.</summary>
    public static bool IsLink(string path)
    {
        try
        {
            var info = new FileInfo(path);
            return info.LinkTarget != null || (info.Exists && (info.Attributes & FileAttributes.ReparsePoint) != 0)
                || (Directory.Exists(path) && (new DirectoryInfo(path).Attributes & FileAttributes.ReparsePoint) != 0);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            return true; // can't tell: don't trust it
        }
    }

    /// <summary>Creates <paramref name="path"/> and enforces mode <c>0700</c> on Unix.</summary>
    public static void EnsurePrivateDirectory(string path)
    {
        if (OperatingSystem.IsWindows())
        {
            if (IsLink(path)) throw new IOException("Refusing to use symlinked private directory.");
            Directory.CreateDirectory(path);
            return;
        }
        if (Directory.Exists(path))
        {
            if (IsLink(path)) throw new IOException("Refusing to use symlinked private directory.");
        }
        else
        {
            if (IsLink(path)) throw new IOException("Refusing to use symlinked private directory."); // dangling link
            Directory.CreateDirectory(path, PrivateDirMode);
        }
        try { File.SetUnixFileMode(path, PrivateDirMode); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or PlatformNotSupportedException) { }
    }

    /// <summary>
    /// Enforces mode <c>0600</c> on <paramref name="path"/> on Unix (no-op on Windows). A link is left alone: chmod would
    /// follow it and change the permissions of whatever it points at.
    /// </summary>
    public static void SetPrivatePermissions(string path)
    {
        if (OperatingSystem.IsWindows() || IsLink(path)) return;
        try { File.SetUnixFileMode(path, PrivateFileMode); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or PlatformNotSupportedException) { }
    }

    /// <summary>Mode <c>0600</c> through the open handle (fchmod): the file that was opened, never one a path was swapped for.</summary>
    public static void SetPrivatePermissions(FileStream stream)
    {
        if (OperatingSystem.IsWindows()) return;
        try { File.SetUnixFileMode(stream.SafeFileHandle, PrivateFileMode); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or PlatformNotSupportedException) { }
    }

    /// <summary>
    /// Tightens what older versions left in Holm's data folder (logs, queues, settings: files to 0600, folders to 0700)
    /// without following links, on Unix. Only the folder's own entries; a no-op on Windows.
    /// </summary>
    public static void SecureDataFolder(string folder)
    {
        if (OperatingSystem.IsWindows()) return;
        try
        {
            EnsurePrivateDirectory(folder);
            foreach (FileSystemInfo entry in new DirectoryInfo(folder).EnumerateFileSystemInfos())
            {
                if (entry.LinkTarget != null || (entry.Attributes & FileAttributes.ReparsePoint) != 0) continue;
                try { File.SetUnixFileMode(entry.FullName, entry is DirectoryInfo ? PrivateDirMode : PrivateFileMode); }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or PlatformNotSupportedException) { }
            }
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
    }

    /// <summary>Atomically writes UTF-8 text to <paramref name="path"/> with <c>0600</c> permissions on Unix.</summary>
    public static void WritePrivateFile(string path, string content)
        => WritePrivateFile(path, Encoding.UTF8.GetBytes(content));

    /// <summary>Atomically writes bytes to <paramref name="path"/> with <c>0600</c> permissions on Unix.</summary>
    public static void WritePrivateFile(string path, byte[] content)
    {
        string? dir = Path.GetDirectoryName(path);
        if (!string.IsNullOrEmpty(dir))
        {
            if (!Directory.Exists(dir)) EnsurePrivateDirectory(dir);
            else if (IsLink(dir)) throw new IOException("Refusing to write private file inside a symlinked directory.");
        }
        if (IsLink(path)) throw new IOException("Refusing to overwrite symlinked private file.");
        string temp = path + "." + Convert.ToHexString(RandomNumberGenerator.GetBytes(6)).ToLowerInvariant() + ".tmp";
        try
        {
            using (var stream = OpenNewPrivateFile(temp))
            {
                SetPrivatePermissions(stream); // before any byte is written
                stream.Write(content, 0, content.Length);
            }
            File.Move(temp, path, overwrite: true);
            SetPrivatePermissions(path);
        }
        catch
        {
            try { File.Delete(temp); } catch { }
            throw;
        }
    }

    /// <summary>
    /// Creates a brand-new file with <see cref="FileMode.CreateNew"/> and <c>0600</c> permissions on Unix.
    /// </summary>
    public static FileStream OpenNewPrivateFile(string path, bool useAsync = false)
    {
        var options = new FileStreamOptions
        {
            Mode = FileMode.CreateNew,
            Access = FileAccess.Write,
            Share = FileShare.None,
            Options = useAsync ? FileOptions.Asynchronous : FileOptions.None,
        };
        if (!OperatingSystem.IsWindows())
            options.UnixCreateMode = PrivateFileMode;
        return new FileStream(path, options);
    }

    /// <summary>
    /// Creates a uniquely named file inside <paramref name="directory"/> using randomized naming,
    /// <see cref="FileMode.CreateNew"/>, and <c>0600</c> permissions on Unix.
    /// </summary>
    public static FileStream CreatePrivateTempFile(string directory, string extension, out string path, string? prefix = null, bool useAsync = false)
    {
        EnsurePrivateDirectory(directory);
        string ext = string.IsNullOrEmpty(extension) ? "" : extension.StartsWith('.') ? extension : "." + extension;
        string namePrefix = string.IsNullOrEmpty(prefix) ? "" : prefix;
        for (int attempt = 0; attempt < 16; attempt++)
        {
            string random = Path.GetRandomFileName().Replace(".", "");
            string candidate = Path.Combine(directory, namePrefix + random + ext);
            try
            {
                var stream = OpenNewPrivateFile(candidate, useAsync);
                path = candidate;
                return stream;
            }
            catch (IOException) when (attempt < 15) { }
        }
        throw new IOException("Couldn't create a private temporary file.");
    }

    /// <summary>
    /// Returns a user-private temporary directory for <paramref name="subFolder"/>.
    /// On Unix, prefers <c>$XDG_RUNTIME_DIR/holm/&lt;subFolder&gt;</c> when verified non-symlink,
    /// mode <c>0700</c>, and owned by the current user; otherwise uses <c>Diag.Folder/tmp/&lt;subFolder&gt;</c> (<c>0700</c>).
    /// </summary>
    public static string GetPrivateTempDirectory(string subFolder)
    {
        if (string.IsNullOrWhiteSpace(subFolder) || subFolder.Contains("..", StringComparison.Ordinal)
            || subFolder.Contains('/') || subFolder.Contains('\\'))
            throw new ArgumentException("Invalid temp subfolder name.", nameof(subFolder));

        if (OperatingSystem.IsWindows())
        {
            string winRoot = Path.Combine(Path.GetTempPath(), "Holm");
            if (IsLink(winRoot)) throw new IOException("Refusing to use symlinked private temp directory.");
            Directory.CreateDirectory(winRoot);
            string winDir = Path.Combine(winRoot, subFolder);
            if (IsLink(winDir)) throw new IOException("Refusing to use symlinked private temp directory.");
            Directory.CreateDirectory(winDir);
            return winDir;
        }

        string? xdg = Environment.GetEnvironmentVariable("XDG_RUNTIME_DIR");
        if (!string.IsNullOrWhiteSpace(xdg) && Path.IsPathRooted(xdg) && IsOwnedPrivateDir(xdg))
        {
            try
            {
                string root = Path.Combine(xdg, "holm");
                EnsurePrivateDirectory(root);
                string dir = Path.Combine(root, subFolder);
                EnsurePrivateDirectory(dir);
                return dir;
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        }

        EnsurePrivateDirectory(Diag.Folder);
        string tmpRoot = Path.Combine(Diag.Folder, "tmp");
        EnsurePrivateDirectory(tmpRoot);
        string fallback = Path.Combine(tmpRoot, subFolder);
        EnsurePrivateDirectory(fallback);
        return fallback;
    }

    /// <summary>Whether a directory is a real directory of this user (the app sets it to <c>UnixIdentityPlatform.IsOwnedByCurrentUser</c> on Linux).</summary>
    internal static Func<string, bool>? RuntimeDirectoryOwner { get; set; }

    static bool IsOwnedPrivateDir(string path)
    {
        if (OperatingSystem.IsWindows()) return false;
        try
        {
            if (!Directory.Exists(path)) return false;
            if (IsLink(path)) return false;
            var mode = File.GetUnixFileMode(path);
            if ((mode & GroupOrOtherBits) != 0) return false;
            // Preferred: the owner read from the opened directory (set by the app from the platform layer).
            if (RuntimeDirectoryOwner is { } owner) return owner(path);
            // POSIX chmod(2) succeeds only when the calling process owns the directory (or is root).
            File.SetUnixFileMode(path, mode);
            return true;
        }
        catch
        {
            return false;
        }
    }

    // ───────────── Strict NIST P-256 SPKI validation ─────────────

    /// <summary>
    /// Imports a SubjectPublicKeyInfo key and verifies it uses the exact NIST P-256 curve OID
    /// (<c>1.2.840.10045.3.1.7</c>) with no trailing bytes. Throws <see cref="CryptographicException"/> otherwise.
    /// </summary>
    public static ECDiffieHellman ImportP256PublicKey(ReadOnlySpan<byte> spki)
    {
        var ecdh = ECDiffieHellman.Create();
        try
        {
            ecdh.ImportSubjectPublicKeyInfo(spki, out int read);
            if (read != spki.Length || ecdh.KeySize != 256)
                throw new CryptographicException("Key is not NIST P-256.");
            var p = ecdh.ExportParameters(includePrivateParameters: false);
            if (!p.Curve.IsNamed || !string.Equals(p.Curve.Oid?.Value, NistP256Oid, StringComparison.Ordinal))
                throw new CryptographicException("Key curve is not NIST P-256.");
            return ecdh;
        }
        catch
        {
            ecdh.Dispose();
            throw;
        }
    }

    /// <summary>True if <paramref name="spki"/> is a valid NIST P-256 SubjectPublicKeyInfo public key.</summary>
    public static bool IsP256Spki(ReadOnlySpan<byte> spki)
    {
        try
        {
            using var key = ImportP256PublicKey(spki);
            return true;
        }
        catch (Exception ex) when (ex is CryptographicException or ArgumentException or PlatformNotSupportedException)
        {
            return false;
        }
    }

    // ───────────── GIF structure & reference-frame safety guards ─────────────

    public const int GifMaxSide = 1024;
    public const int GifMaxFrames = 1000;
    public const long GifMaxWork = 40_000_000;
    public const int GifMaxKeptCanvases = 2;
    public const long GifMaxKeptBytes = 16L * 1024 * 1024;

    public sealed record GifInspectionResult(int Width, int Height, int Frames, byte[] Data);

    /// <summary>True when <paramref name="data"/> starts with a GIF87a or GIF89a header.</summary>
    public static bool IsGifHeader(ReadOnlySpan<byte> data)
        => data.Length >= 6 && data[0] == 'G' && data[1] == 'I' && data[2] == 'F' && data[3] == '8'
           && (data[4] == '7' || data[4] == '9') && data[5] == 'a';

    /// <summary>
    /// Walks every GIF block in safe managed code before native decoding, updating bounds on every frame,
    /// accumulating actual sub-frame pixel work (<c>w * h</c>), and enforcing <see cref="GifMaxSide"/>,
    /// <see cref="GifMaxFrames"/>, and <see cref="GifMaxWork"/>.
    /// </summary>
    public static GifInspectionResult? InspectGif(byte[]? data)
    {
        if (data == null) return null;
        try { return WalkGif(data); }
        catch (Exception ex) when (ex is IndexOutOfRangeException or ArgumentException or OverflowException) { return null; }
    }

    static GifInspectionResult? WalkGif(byte[] data)
    {
        if (!IsGifHeader(data) || data.Length < 13) return null;
        int headerW = GifU16(data, 6), headerH = GifU16(data, 8);
        if (headerW > GifMaxSide || headerH > GifMaxSide) return null;
        int at = 13;
        byte packed = data[10];
        if ((packed & 0x80) != 0) at += 3 << ((packed & 7) + 1);
        if (at > data.Length) return null;

        int frames = 0, goodEnd = -1, maxRight = 0, maxBottom = 0;
        long totalWork = 0;
        bool clean = false;
        while (at < data.Length && frames < GifMaxFrames)
        {
            byte block = data[at];
            if (block == 0x3B) { clean = true; break; }
            if (block == 0x21)
            {
                if (at + 2 > data.Length || SkipGifSubBlocks(data, at + 2) is not int next) break;
                at = next;
                continue;
            }
            if (block != 0x2C || at + 10 > data.Length) break;
            int left = GifU16(data, at + 1), top = GifU16(data, at + 3), w = GifU16(data, at + 5), h = GifU16(data, at + 7);
            byte local = data[at + 9];
            if (w == 0 || h == 0 || w > GifMaxSide || h > GifMaxSide) break;
            int right = left + w;
            int bottom = top + h;
            if (right > GifMaxSide || bottom > GifMaxSide) break;

            at += 10;
            if ((local & 0x80) != 0) at += 3 << ((local & 7) + 1);
            if (at >= data.Length) break;
            int codeSize = data[at];
            if (codeSize is < 1 or > 11) break;
            if (SkipGifSubBlocks(data, at + 1) is not int end) break;

            int nextMaxRight = Math.Max(maxRight, right);
            int nextMaxBottom = Math.Max(maxBottom, bottom);
            int effectiveW = headerW > 0 ? headerW : nextMaxRight;
            int effectiveH = headerH > 0 ? headerH : nextMaxBottom;
            if (effectiveW <= 0 || effectiveH <= 0 || effectiveW > GifMaxSide || effectiveH > GifMaxSide) break;

            long nextWork = totalWork + (long)w * h;
            if (nextWork > GifMaxWork || (long)(frames + 1) * effectiveW * effectiveH > GifMaxWork) break;

            at = end;
            frames++;
            goodEnd = at;
            maxRight = nextMaxRight;
            maxBottom = nextMaxBottom;
            totalWork = nextWork;
        }

        if (frames == 0) return null;
        int width = headerW > 0 ? headerW : maxRight;
        int height = headerH > 0 ? headerH : maxBottom;
        if (width <= 0 || height <= 0 || width > GifMaxSide || height > GifMaxSide) return null;
        if (clean && at == goodEnd && frames < GifMaxFrames) return new GifInspectionResult(width, height, frames, data);
        var trimmed = new byte[goodEnd + 1];
        Buffer.BlockCopy(data, 0, trimmed, 0, goodEnd);
        trimmed[goodEnd] = 0x3B;
        return new GifInspectionResult(width, height, frames, trimmed);
    }

    static int? SkipGifSubBlocks(byte[] data, int at)
    {
        while (true)
        {
            if (at >= data.Length) return null;
            int size = data[at];
            at += 1 + size;
            if (size == 0) return at;
        }
    }

    static int GifU16(byte[] data, int at) => data[at] | data[at + 1] << 8;

    /// <summary>
    /// Computes, for each non-adjacent reference frame <c>r</c> required by a later GIF frame, the highest frame index
    /// that still needs <c>r</c> so decoded reference canvases can be evicted immediately once no longer needed.
    /// </summary>
    public static Dictionary<int, int> ComputeLastRequiredFrames(ReadOnlySpan<int> requiredFrames)
    {
        var lastRequiredBy = new Dictionary<int, int>();
        for (int i = 1; i < requiredFrames.Length; i++)
        {
            int req = requiredFrames[i];
            if (req >= 0 && req < i && req != i - 1)
                lastRequiredBy[req] = i;
        }
        return lastRequiredBy;
    }

    /// <summary>
    /// Progressive local lockout delay after 5 or more consecutive failed password unlocks:
    /// 0s for attempts 1–4, then 5s, 10s, 20s, 40s, 80s, 160s, capped at 300s.
    /// </summary>
    public static TimeSpan ProgressiveLockoutDelay(int consecutiveFailures)
    {
        if (consecutiveFailures < 5) return TimeSpan.Zero;
        int shift = Math.Min(consecutiveFailures - 5, 6);
        int seconds = Math.Min(300, 5 * (1 << shift));
        return TimeSpan.FromSeconds(seconds);
    }
}
