using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch.Sharing;

/// <summary>A file offered to the phone.</summary>
public sealed record PhoneFile(string Path, string Name, long Length);

/// <summary>
/// What a phone asks to send: the first file's name, how many files and how many bytes in all, and what kind of
/// device asks ("iPhone", "Android phone (SM-S911B)"), as far as its browser tells.
/// </summary>
public sealed record PhoneRequest(string FirstName, int Count, long Bytes, string Device = "A phone");

/// <summary>
/// Files to a phone without an app: a small web server on this network, for the files you dropped and nothing else.
/// Its address carries 128 random bits, so only someone who scans the code (or gets the link) finds it; it serves
/// one page and the files, read-only, and stops when you're done. A phone on the same Wi-Fi opens it in its browser.
/// The other way round (<see cref="StartReceiving"/>) the page lets the phone pick photos and files, and each arrives
/// whole in the folder given, or not at all.
/// </summary>
public sealed class PhoneShare : IDisposable
{
    const int MaxHeader = 16 * 1024, MaxClients = 16;
    internal const int MaxClientsPerIp = 4;
    internal const int MaxClientsPerIpPostToken = 6;
    const int MaxSessionsPerIp = 10;
    static readonly TimeSpan HeaderTimeout = TimeSpan.FromSeconds(5), BodyTimeout = TimeSpan.FromSeconds(60),
                             WriteTimeout = TimeSpan.FromSeconds(10), ReceiveSessionLifetime = TimeSpan.FromMinutes(10),
                             RetiredSessionEvictAge = TimeSpan.FromSeconds(30),
                             MaxServerLifetime = TimeSpan.FromMinutes(30);

    static readonly HashSet<string> SingleValueHeaders = new(StringComparer.OrdinalIgnoreCase)
    {
        "Host", "Content-Length", "Transfer-Encoding", "Origin", "Sec-Fetch-Site",
        "X-Session", "X-Name", "X-Names", "X-Count", "X-Size", "Range",
    };

    static readonly Dictionary<string, string> Viewable = new(StringComparer.OrdinalIgnoreCase)
    {
        [".jpg"] = "image/jpeg", [".jpeg"] = "image/jpeg", [".png"] = "image/png", [".gif"] = "image/gif",
        [".webp"] = "image/webp", [".heic"] = "image/heic", [".mp4"] = "video/mp4", [".m4v"] = "video/x-m4v",
        [".mov"] = "video/quicktime", [".mp3"] = "audio/mpeg", [".m4a"] = "audio/mp4", [".pdf"] = "application/pdf",
        [".txt"] = "text/plain; charset=utf-8",
    };

    readonly TcpListener _listener;
    readonly string _token;
    readonly string _authority;
    readonly int _port;
    readonly bool _isLoopback;
    readonly CancellationTokenSource _cts = new();
    readonly SemaphoreSlim _slots = new(MaxClients);
    readonly Dictionary<IPAddress, int> _preTokenByIp = new();
    readonly Dictionary<IPAddress, int> _totalByIp = new();
    readonly HashSet<IPAddress> _pendingAskByIp = new();
    readonly bool[] _delivered;
    readonly string? _inbox;
    readonly List<string> _received = new();

    /// <summary>What the QR code says: http://192.168.1.23:52345/&lt;token&gt;/</summary>
    public string Url { get; }
    public IReadOnlyList<PhoneFile> Files { get; }
    public bool AllDelivered { get { lock (_delivered) return _delivered.All(d => d); } }

    /// <summary>The phone sends here (<see cref="StartReceiving"/>) rather than takes files.</summary>
    public bool IsReceiving => _inbox != null;

    /// <summary>The files that arrived whole, in order.</summary>
    public IReadOnlyList<string> ReceivedFiles { get { lock (_received) return _received.ToArray(); } }

    /// <summary>A file's name, bytes so far and size while it arrives, every 256 KB. Raised on a worker thread.</summary>
    public event Action<string, long, long>? Receiving;
    /// <summary>A file arrived whole and is saved at this path. Raised on a worker thread.</summary>
    public event Action<string>? Received;

    /// <summary>
    /// A phone wants to send: true lets it. Asked once per phone before anything is saved; without an answer to give,
    /// nothing is accepted. Called on a worker thread.
    /// </summary>
    public Func<PhoneRequest, Task<bool>>? Ask { get; set; }

    const int MaxSessions = 32; // phones asked about in one link: more is someone pressing on
    sealed class SessionState
    {
        public required string Id { get; init; }
        public required IPAddress ClientIp { get; init; }
        public required Task<bool> Answer { get; init; }
        public required string ApprovedFirstName { get; init; }
        public HashSet<string>? ApprovedNames { get; init; }
        public required int ApprovedFiles { get; init; }
        public required DateTime ExpiresUtc { get; init; }
        public DateTime? RetiredAtUtc;
        public int RemainingFiles;
        public long RemainingBytes;
        public bool Retired;
    }
    readonly Dictionary<string, SessionState> _sessions = new(StringComparer.Ordinal);
    readonly SemaphoreSlim _asking = new(1);

    /// <summary>The phone opened the page. Raised on a worker thread.</summary>
    public event Action? Visited;
    /// <summary>File index and bytes sent so far, every 256 KB. Raised on a worker thread.</summary>
    public event Action<int, long>? Sending;
    /// <summary>A file reached the phone whole. Raised on a worker thread.</summary>
    public event Action<int>? Delivered;

    PhoneShare(TcpListener listener, IPAddress address, IReadOnlyList<PhoneFile> files, string? inbox)
    {
        _listener = listener;
        _token = Base64Url(RandomNumberGenerator.GetBytes(16));
        Files = files;
        _inbox = inbox;
        _delivered = new bool[files.Count];
        int port = ((IPEndPoint)listener.LocalEndpoint).Port;
        _port = port;
        _isLoopback = IPAddress.IsLoopback(address);
        string host = address.AddressFamily == AddressFamily.InterNetworkV6 ? $"[{address}]" : address.ToString();
        _authority = $"{host}:{port}";
        Url = $"http://{_authority}/{_token}/";
        _cts.CancelAfter(MaxServerLifetime);
    }

    /// <summary>Offers the files on <paramref name="address"/>, on a port Windows picks.</summary>
    /// <exception cref="IOException">A file can't be read.</exception>
    /// <exception cref="SocketException">No port could be opened.</exception>
    public static PhoneShare Start(IReadOnlyList<string> paths, IPAddress address)
    {
        if (paths.Count == 0) throw new ArgumentException("Nothing to offer.", nameof(paths));
        var files = paths.Select(p => new FileInfo(p)).Select(f => new PhoneFile(f.FullName, f.Name, f.Length)).ToList();
        return Open(address, files, null);
    }

    /// <summary>A page where the phone picks photos and files to send into <paramref name="folder"/>.</summary>
    /// <exception cref="SocketException">No port could be opened.</exception>
    public static PhoneShare StartReceiving(IPAddress address, string folder) => Open(address, Array.Empty<PhoneFile>(), folder);

    static PhoneShare Open(IPAddress address, IReadOnlyList<PhoneFile> files, string? inbox)
    {
        var listener = new TcpListener(address, 0); // a free port the system picks; the firewall may ask once
        listener.Start(MaxClients);
        var share = new PhoneShare(listener, address, files, inbox);
        _ = Task.Run(share.AcceptAsync);
        return share;
    }

    async Task AcceptAsync()
    {
        var ct = _cts.Token;
        while (!ct.IsCancellationRequested)
        {
            TcpClient client;
            try { client = await _listener.AcceptTcpClientAsync(ct).ConfigureAwait(false); }
            catch (Exception ex) when (ex is OperationCanceledException or ObjectDisposedException) { return; }
            catch (SocketException) when (!ct.IsCancellationRequested) { continue; }
            catch (SocketException) { return; }
            if (!_slots.Wait(0)) { client.Dispose(); continue; } // more at once than any phone needs
            var remoteIp = (client.Client.RemoteEndPoint as IPEndPoint)?.Address;
            if (remoteIp == null || !TryAcquireIpSlot(remoteIp))
            {
                client.Dispose();
                try { _slots.Release(); } catch (ObjectDisposedException) { }
                continue;
            }
            _ = Task.Run(async () =>
            {
                bool preTokenHeld = true;
                bool totalHeld = true;
                void ReleasePreToken()
                {
                    if (!preTokenHeld) return;
                    preTokenHeld = false;
                    ReleasePreTokenSlot(remoteIp);
                }
                void ReleaseAll()
                {
                    ReleasePreToken();
                    if (!totalHeld) return;
                    totalHeld = false;
                    ReleaseTotalSlot(remoteIp);
                }
                try { await ServeAsync(client, remoteIp, ReleasePreToken, ct).ConfigureAwait(false); }
                catch (Exception ex) when (ex is IOException or SocketException or OperationCanceledException or ObjectDisposedException) { }
                catch (Exception ex) { Diag.Log("Phone link: " + ex.Message); }
                finally
                {
                    ReleaseAll();
                    client.Dispose();
                    try { _slots.Release(); } catch (ObjectDisposedException) { }
                }
            });
        }
    }

    bool TryAcquireIpSlot(IPAddress ip)
    {
        lock (_preTokenByIp)
        {
            _preTokenByIp.TryGetValue(ip, out int pre);
            _totalByIp.TryGetValue(ip, out int total);
            if (pre >= MaxClientsPerIp || total >= MaxClientsPerIpPostToken) return false;
            _preTokenByIp[ip] = pre + 1;
            _totalByIp[ip] = total + 1;
            return true;
        }
    }

    void ReleasePreTokenSlot(IPAddress ip)
    {
        lock (_preTokenByIp)
        {
            if (!_preTokenByIp.TryGetValue(ip, out int current)) return;
            if (current <= 1) _preTokenByIp.Remove(ip);
            else _preTokenByIp[ip] = current - 1;
        }
    }

    void ReleaseTotalSlot(IPAddress ip)
    {
        lock (_preTokenByIp)
        {
            if (!_totalByIp.TryGetValue(ip, out int current)) return;
            if (current <= 1) _totalByIp.Remove(ip);
            else _totalByIp[ip] = current - 1;
        }
    }

    async Task ServeAsync(TcpClient client, IPAddress remoteIp, Action releasePreToken, CancellationToken ct)
    {
        client.NoDelay = true;
        var stream = client.GetStream();
        (string Text, byte[] Body)? head;
        using (var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct))
        {
            timeout.CancelAfter(HeaderTimeout);
            head = await ReadHeadAsync(stream, timeout.Token).ConfigureAwait(false);
        }
        if (head == null) return;

        var lines = head.Value.Text.Split("\r\n");
        var parts = lines[0].Split(' ');
        if (parts.Length != 3 || !parts[2].StartsWith("HTTP/1.", StringComparison.Ordinal)
            || !TryParseHeaders(lines, out var headers))
        {
            await WriteAsync(stream, 400, "Bad Request", "text/plain; charset=utf-8", "Bad request"u8.ToArray(), false, ct).ConfigureAwait(false);
            return;
        }
        if (!headers.TryGetValue("Host", out string? hostHeader) || !IsAllowedHost(hostHeader))
        {
            await WriteAsync(stream, 400, "Bad Request", "text/plain; charset=utf-8", "Bad host"u8.ToArray(), false, ct).ConfigureAwait(false);
            return;
        }
        string method = parts[0];
        bool headOnly = method == "HEAD";
        if (method == "POST" && !IsAllowedPostOrigin(headers, hostHeader))
        {
            await WriteAsync(stream, 403, "Forbidden", "text/plain; charset=utf-8", "Cross-origin request rejected"u8.ToArray(), false, ct).ConfigureAwait(false);
            return;
        }
        var route = Route(parts[1], _token, Files.Count, IsReceiving);
        // Promote out of the stricter pre-token cap once token matches, while keeping the post-token per-IP cap active.
        if (route.Kind != RouteKind.NotFound) releasePreToken();
        if (method == "POST" && route.Kind == RouteKind.Ask)
        {
            bool yes = await AskAsync(stream, headers, head.Value.Body.Length == 0, remoteIp, ct).ConfigureAwait(false);
            await WriteAsync(stream, yes ? 200 : 403, yes ? "OK" : "Forbidden", "text/plain; charset=utf-8",
                yes ? "Accepted"u8.ToArray() : "Declined on the computer"u8.ToArray(), false, ct).ConfigureAwait(false);
            return;
        }
        if (method == "POST" && route.Kind == RouteKind.Upload)
        {
            await ReceiveFileAsync(stream, headers, head.Value.Body, remoteIp, ct).ConfigureAwait(false);
            return;
        }
        if (method != "GET" && !headOnly)
        {
            await WriteAsync(stream, 405, "Method Not Allowed", "text/plain; charset=utf-8", "Not allowed"u8.ToArray(), false, ct).ConfigureAwait(false);
            return;
        }

        switch (route.Kind)
        {
            case RouteKind.Page:
                Visited?.Invoke();
                string page = IsReceiving ? ReceivePage(_token) : Page(Files, _token);
                await WriteAsync(stream, 200, "OK", "text/html; charset=utf-8", Encoding.UTF8.GetBytes(page), headOnly, ct).ConfigureAwait(false);
                break;
            case RouteKind.Script:
                await WriteAsync(stream, 200, "OK", "text/javascript; charset=utf-8", Encoding.UTF8.GetBytes(SendScript), headOnly, ct).ConfigureAwait(false);
                break;
            case RouteKind.Download:
            case RouteKind.View:
                headers.TryGetValue("Range", out string? range);
                await SendFileAsync(stream, route.File, route.Kind == RouteKind.View, range, headOnly, ct).ConfigureAwait(false);
                break;
            default:
                await WriteAsync(stream, 404, "Not Found", "text/plain; charset=utf-8", "Not found"u8.ToArray(), headOnly, ct).ConfigureAwait(false);
                break;
        }
    }

    static bool TryParseHeaders(string[] lines, out Dictionary<string, string> headers)
    {
        headers = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        for (int i = 1; i < lines.Length; i++)
        {
            string line = lines[i];
            if (line.Length == 0) continue;
            int colon = line.IndexOf(':');
            if (colon <= 0) return false;
            string name = line[..colon].Trim();
            string value = line[(colon + 1)..].Trim();
            if (name.Length == 0 || name.Any(c => char.IsWhiteSpace(c) || char.IsControl(c))) return false;
            if (headers.ContainsKey(name))
            {
                if (SingleValueHeaders.Contains(name) || name.StartsWith("X-", StringComparison.OrdinalIgnoreCase))
                    return false;
                continue;
            }
            headers[name] = value;
        }
        return true;
    }

    bool IsAllowedHost(string? host)
    {
        if (string.IsNullOrWhiteSpace(host)) return false;
        if (string.Equals(host, _authority, StringComparison.OrdinalIgnoreCase)) return true;
        if (_isLoopback && (string.Equals(host, $"localhost:{_port}", StringComparison.OrdinalIgnoreCase)
                         || string.Equals(host, $"127.0.0.1:{_port}", StringComparison.OrdinalIgnoreCase)
                         || string.Equals(host, $"[::1]:{_port}", StringComparison.OrdinalIgnoreCase)))
            return true;
        return false;
    }

    static bool IsAllowedPostOrigin(Dictionary<string, string> headers, string validatedHost)
    {
        if (headers.TryGetValue("Origin", out string? origin) && !string.IsNullOrEmpty(origin))
        {
            if (!string.Equals(origin, "http://" + validatedHost, StringComparison.OrdinalIgnoreCase))
                return false;
        }
        if (headers.TryGetValue("Sec-Fetch-Site", out string? fetchSite) && !string.IsNullOrEmpty(fetchSite))
        {
            if (!string.Equals(fetchSite, "same-origin", StringComparison.OrdinalIgnoreCase)
                && !string.Equals(fetchSite, "none", StringComparison.OrdinalIgnoreCase))
                return false;
        }
        return true;
    }

    /// <summary>
    /// The request line and headers, up to the empty line, and the bytes of the body that came with them. Null if
    /// the client sent too much or went quiet.
    /// </summary>
    static async Task<(string Text, byte[] Body)?> ReadHeadAsync(Stream stream, CancellationToken ct)
    {
        var buffer = new byte[MaxHeader];
        int filled = 0;
        try
        {
            while (filled < buffer.Length)
            {
                int read = await stream.ReadAsync(buffer.AsMemory(filled), ct).ConfigureAwait(false);
                if (read == 0) return null;
                int searchFrom = Math.Max(0, filled - 3);
                filled += read;
                int end = buffer.AsSpan(searchFrom, filled - searchFrom).IndexOf("\r\n\r\n"u8);
                if (end >= 0) return (Encoding.Latin1.GetString(buffer, 0, searchFrom + end), buffer[(searchFrom + end + 4)..filled]);
            }
        }
        catch (OperationCanceledException) { }
        return null;
    }

    static string? Header(Dictionary<string, string> headers, string name)
        => headers.TryGetValue(name, out string? value) ? value : null;

    /// <summary>
    /// What kind of device a browser says it is. Its own name ("Noel's iPhone") no browser gives away, and the model
    /// only some Android browsers do (Chrome says "K" instead): "iPhone", "Android phone (SM-S911B)", "A phone".
    /// </summary>
    internal static string DeviceName(string? userAgent)
    {
        string ua = userAgent ?? "";
        if (ua.Contains("iPhone", StringComparison.Ordinal)) return "iPhone";
        if (ua.Contains("iPad", StringComparison.Ordinal)) return "iPad";
        int android = ua.IndexOf("Android", StringComparison.Ordinal);
        if (android >= 0)
        {
            // "(Linux; Android 14; SM-S911B) …": the part after the version, up to ")" or ";".
            int close = ua.IndexOf(')', android);
            var parts = ua[android..(close > android ? close : ua.Length)].Split(';', StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);
            string model = parts.Length > 1 ? parts[1] : "";
            if (model.StartsWith("Mobile", StringComparison.Ordinal) || model.StartsWith("wv", StringComparison.Ordinal)) model = "";
            model = new string(model.Where(c => char.IsAsciiLetterOrDigit(c) || c is ' ' or '-' or '_' or '.').ToArray()).Trim();
            if (model.Length > 24) model = model[..24];
            bool tablet = !ua.Contains("Mobile", StringComparison.Ordinal);
            string kind = tablet ? "Android tablet" : "Android phone";
            return model.Length > 1 ? $"{kind} ({model})" : kind;
        }
        if (ua.Contains("Macintosh", StringComparison.Ordinal)) return "A Mac";
        if (ua.Contains("Windows", StringComparison.Ordinal)) return "A Windows PC";
        if (ua.Contains("Linux", StringComparison.Ordinal) || ua.Contains("CrOS", StringComparison.Ordinal)) return "A computer";
        return "A phone";
    }

    /// <summary>A phone's page names itself with a random id; 16 to 64 letters, digits, - or _.</summary>
    static bool IsSession(string? id) => id is { Length: >= 16 and <= 64 } && id.All(c => char.IsAsciiLetterOrDigit(c) || c is '-' or '_');

    void PruneExpiredSessions(DateTime now)
    {
        foreach (var id in _sessions.Where(p => p.Value.ExpiresUtc <= now
                     || (p.Value.Retired && p.Value.RetiredAtUtc is { } r && now - r >= RetiredSessionEvictAge)).Select(p => p.Key).ToList())
            _sessions.Remove(id);
        // If still at capacity, evict the oldest retired or declined session so MaxSessions can't stay permanently full.
        if (_sessions.Count >= MaxSessions)
        {
            var evictable = _sessions.Values
                .Where(s => s.Retired || (s.Answer.IsCompleted && (!s.Answer.IsCompletedSuccessfully || !s.Answer.Result)))
                .OrderBy(s => s.RetiredAtUtc ?? s.ExpiresUtc)
                .FirstOrDefault();
            if (evictable != null) _sessions.Remove(evictable.Id);
        }
    }

    static bool IsAllowedFollowUpFile(string name, SessionState state)
    {
        var comparison = OperatingSystem.IsWindows() ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal;
        if (state.ApprovedNames != null && !state.ApprovedNames.Contains(name))
            return false;
        if (!SharingGuards.IsDangerousOrExtensionlessFile(name))
            return true;
        // Never allow sneaking a dangerous or extensionless file behind a safe approved first filename,
        // nor switching to a different dangerous extension (e.g. approving data.bin and uploading payload.exe).
        if (!SharingGuards.IsDangerousOrExtensionlessFile(state.ApprovedFirstName))
            return false;
        string approvedExt = Path.GetExtension(state.ApprovedFirstName.TrimEnd('.', ' '));
        string uploadExt = Path.GetExtension(name.TrimEnd('.', ' '));
        return string.Equals(approvedExt, uploadExt, StringComparison.OrdinalIgnoreCase);
    }

    bool TryReserveUpload(string? session, IPAddress remoteIp, long fileLength, string name, out SessionState? reservation)
    {
        reservation = null;
        if (!IsSession(session) || fileLength < 0 || fileLength > FileTransfer.MaxTotalBytes) return false;
        lock (_sessions)
        {
            PruneExpiredSessions(DateTime.UtcNow);
            if (!_sessions.TryGetValue(session!, out var state)) return false;
            if (state.Retired || !state.ClientIp.Equals(remoteIp)) return false;
            if (!state.Answer.IsCompletedSuccessfully || !state.Answer.Result) return false;
            var comparison = OperatingSystem.IsWindows() ? StringComparison.OrdinalIgnoreCase : StringComparison.Ordinal;
            if (state.RemainingFiles == state.ApprovedFiles && !string.Equals(name, state.ApprovedFirstName, comparison)) return false;
            if (!IsAllowedFollowUpFile(name, state)) return false;
            if (state.RemainingFiles < 1 || state.RemainingBytes < fileLength) return false;
            state.RemainingFiles -= 1;
            state.RemainingBytes -= fileLength;
            reservation = state;
            return true;
        }
    }

    void FinishUpload(SessionState reservation, long fileLength, bool saved)
    {
        lock (_sessions)
        {
            if (!_sessions.TryGetValue(reservation.Id, out var current) || !ReferenceEquals(current, reservation)) return;
            if (saved)
            {
                if (reservation.RemainingFiles == 0)
                {
                    reservation.Retired = true;
                    reservation.RetiredAtUtc = DateTime.UtcNow;
                }
            }
            else
            {
                reservation.RemainingFiles++;
                reservation.RemainingBytes = checked(reservation.RemainingBytes + fileLength);
            }
        }
    }

    /// <summary>
    /// Before anything is sent, the phone asks: how many files, how big, the first one's name. Whoever sits at the
    /// computer says yes or no (<see cref="Ask"/>); the answer holds for that session, client IP, approved first name,
    /// file count and byte quota for a fixed lifetime and is never renewed by another upload. One question at a time; none answered is no.
    /// </summary>
    async Task<bool> AskAsync(NetworkStream stream, Dictionary<string, string> headers, bool emptyBody, IPAddress remoteIp, CancellationToken ct)
    {
        string? session = Header(headers, "X-Session");
        if (!IsSession(session) || Ask is not { } ask) return false;
        string raw = Header(headers, "X-Name") ?? "";
        try { raw = Uri.UnescapeDataString(raw); } catch (UriFormatException) { }
        var culture = System.Globalization.CultureInfo.InvariantCulture;
        int.TryParse(Header(headers, "X-Count"), System.Globalization.NumberStyles.None, culture, out int count);
        long.TryParse(Header(headers, "X-Size"), System.Globalization.NumberStyles.None, culture, out long bytes);
        if (count is < 1 or > FileTransfer.MaxFiles || bytes is < 0 or > FileTransfer.MaxTotalBytes) return false;

        string firstSafeName = FileTransfer.SafeFileName(raw);
        HashSet<string>? approvedNames = null;
        if (Header(headers, "X-Names") is { Length: > 0 } rawNames)
        {
            var comparer = OperatingSystem.IsWindows() ? StringComparer.OrdinalIgnoreCase : StringComparer.Ordinal;
            var parsed = new HashSet<string>(comparer);
            var segments = rawNames.Split(',', StringSplitOptions.RemoveEmptyEntries);
            if (segments.Length == count && count <= 32)
            {
                foreach (string seg in segments)
                {
                    string unescaped = seg;
                    try { unescaped = Uri.UnescapeDataString(seg); } catch (UriFormatException) { }
                    parsed.Add(FileTransfer.SafeFileName(unescaped));
                }
                if (parsed.Contains(firstSafeName)) approvedNames = parsed;
            }
        }

        SessionState state;
        bool ownPending = false;
        lock (_sessions)
        {
            PruneExpiredSessions(DateTime.UtcNow);
            if (_sessions.TryGetValue(session!, out var existing))
            {
                if (!existing.ClientIp.Equals(remoteIp) || existing.Retired) return false;
                state = existing;
            }
            else
            {
                int fromIp = _sessions.Values.Count(s => !s.Retired && s.ClientIp.Equals(remoteIp));
                if (_sessions.Count >= MaxSessions || fromIp >= MaxSessionsPerIp) return false;
                if (!_pendingAskByIp.Add(remoteIp)) return false; // at most 1 pending /ask per IP
                ownPending = true;
                var request = new PhoneRequest(firstSafeName, count, bytes, DeviceName(Header(headers, "User-Agent")));
                var answer = OneAtATimeAsync(() => ask(request));
                state = new SessionState
                {
                    Id = session!,
                    ClientIp = remoteIp,
                    Answer = answer,
                    ApprovedFirstName = request.FirstName,
                    ApprovedNames = approvedNames,
                    ApprovedFiles = count,
                    ExpiresUtc = DateTime.UtcNow + ReceiveSessionLifetime,
                    RemainingFiles = count,
                    RemainingBytes = bytes,
                };
                _sessions[session!] = state;
            }
        }

        using var disconnectCts = CancellationTokenSource.CreateLinkedTokenSource(ct);
        Task? monitor = null;
        if (emptyBody && !state.Answer.IsCompleted)
            monitor = WatchClientDisconnectAsync(stream, disconnectCts);
        try
        {
            bool allowed = await state.Answer.WaitAsync(disconnectCts.Token).ConfigureAwait(false);
            if (!allowed)
            {
                lock (_sessions)
                {
                    if (_sessions.TryGetValue(state.Id, out var cur) && ReferenceEquals(cur, state))
                        cur.RetiredAtUtc ??= DateTime.UtcNow;
                }
            }
            return allowed;
        }
        catch (OperationCanceledException)
        {
            lock (_sessions)
            {
                if (_sessions.TryGetValue(state.Id, out var cur) && ReferenceEquals(cur, state) && !cur.Answer.IsCompletedSuccessfully)
                {
                    cur.Retired = true;
                    cur.RetiredAtUtc = DateTime.UtcNow;
                }
            }
            return false;
        }
        catch (Exception ex) when (ex is not OutOfMemoryException) { return false; }
        finally
        {
            disconnectCts.Cancel();
            if (monitor != null) { try { await monitor.ConfigureAwait(false); } catch { } }
            if (ownPending)
            {
                lock (_sessions) _pendingAskByIp.Remove(remoteIp);
            }
        }
    }

    static async Task WatchClientDisconnectAsync(NetworkStream stream, CancellationTokenSource cts)
    {
        var probe = new byte[1];
        try
        {
            int read = await stream.ReadAsync(probe, cts.Token).ConfigureAwait(false);
            if (read == 0) cts.Cancel();
        }
        catch (OperationCanceledException) { }
        catch { cts.Cancel(); }
    }

    async Task<bool> OneAtATimeAsync(Func<Task<bool>> ask)
    {
        await _asking.WaitAsync(_cts.Token).ConfigureAwait(false);
        try { return await ask().ConfigureAwait(false); }
        finally { _asking.Release(); }
    }

    /// <summary>
    /// One file from the phone: its name in X-Name, its bytes as the body, with their length known up front. It is
    /// written under a name of its own in the inbox and kept only once every byte is there.
    /// </summary>
    async Task ReceiveFileAsync(NetworkStream stream, Dictionary<string, string> headers, byte[] rest, IPAddress remoteIp, CancellationToken ct)
    {
        if (Header(headers, "Transfer-Encoding") != null
            || !long.TryParse(Header(headers, "Content-Length"), System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out long length)
            || length < 0 || length > FileTransfer.MaxTotalBytes || rest.Length > length)
        {
            await WriteAsync(stream, 411, "Length Required", "text/plain; charset=utf-8", "The size of the file is missing"u8.ToArray(), false, ct).ConfigureAwait(false);
            return;
        }
        string raw = Header(headers, "X-Name") ?? "";
        try { raw = Uri.UnescapeDataString(raw); } catch (UriFormatException) { }
        string name = FileTransfer.SafeFileName(raw);
        if (!TryReserveUpload(Header(headers, "X-Session"), remoteIp, length, name, out var reservation) || reservation is null)
        {
            await WriteAsync(stream, 403, "Forbidden", "text/plain; charset=utf-8", "Not accepted on the computer"u8.ToArray(), false, ct).ConfigureAwait(false);
            return;
        }

        bool saved = false;
        using var lifetime = CancellationTokenSource.CreateLinkedTokenSource(ct);
        TimeSpan left = reservation.ExpiresUtc - DateTime.UtcNow;
        if (left <= TimeSpan.Zero) lifetime.Cancel();
        else lifetime.CancelAfter(left); // a fixed session deadline, not a fresh timeout for every upload
        try
        {
            string folder = _inbox!;
            if (SecurityGuards.IsLink(folder))
            {
                await WriteAsync(stream, 403, "Forbidden", "text/plain; charset=utf-8", "Invalid destination folder"u8.ToArray(), false, ct).ConfigureAwait(false);
                return;
            }
            if (!FileTransfer.HasRoom(folder, length))
            {
                await WriteAsync(stream, 507, "Insufficient Storage", "text/plain; charset=utf-8", "Not enough space on the computer"u8.ToArray(), false, ct).ConfigureAwait(false);
                return;
            }
            string path;
            FileStream output;
            lock (_received) // two files of the same name at once mustn't pick the same path
            {
                Directory.CreateDirectory(folder);
                path = FileTransfer.UniquePath(folder, name);
                if (SecurityGuards.IsLink(path)) throw new IOException("Refusing to write through a symlink.");
                output = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None, 1, true);
            }
            bool whole = false;
            try
            {
                await using (output)
                {
                    await output.WriteAsync(rest, lifetime.Token).ConfigureAwait(false);
                    long got = rest.Length, reported = 0;
                    var buffer = new byte[64 * 1024];
                    using var idle = CancellationTokenSource.CreateLinkedTokenSource(lifetime.Token);
                    while (got < length)
                    {
                        idle.CancelAfter(BodyTimeout); // a phone that stops sending (locked, out of range) lets go after a minute
                        int read = await stream.ReadAsync(buffer.AsMemory(0, (int)Math.Min(buffer.Length, length - got)), idle.Token).ConfigureAwait(false);
                        if (read == 0) return;
                        await output.WriteAsync(buffer.AsMemory(0, read), lifetime.Token).ConfigureAwait(false);
                        got += read;
                        if (got - reported >= 256 * 1024)
                        {
                            reported = got;
                            Receiving?.Invoke(name, got, length);
                        }
                    }
                }
                whole = true;
            }
            finally
            {
                if (!whole) try { File.Delete(path); } catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
            }
            FileTransfer.MarkFromInternet(path);
            lock (_received) _received.Add(path);
            saved = true;
            Received?.Invoke(path);
            await WriteAsync(stream, 200, "OK", "text/plain; charset=utf-8", "Saved"u8.ToArray(), false, lifetime.Token).ConfigureAwait(false);
        }
        finally { FinishUpload(reservation, length, saved); }
    }

    async Task SendFileAsync(NetworkStream stream, int index, bool inline, string? range, bool headOnly, CancellationToken ct)
    {
        var file = Files[index];
        FileStream source;
        try { source = new FileStream(file.Path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete, 1, true); }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException)
        {
            await WriteAsync(stream, 410, "Gone", "text/plain; charset=utf-8", "This file is no longer there"u8.ToArray(), headOnly, ct).ConfigureAwait(false);
            return;
        }
        await using (source)
        {
            long length = source.Length;
            long from = 0, to = length - 1;
            bool partial = false;
            if (range != null)
            {
                if (!TryParseRange(range, length, out from, out to))
                {
                    await WriteHeadersAsync(stream, 416, "Range Not Satisfiable", new[] { ("Content-Range", $"bytes */{length}"), ("Content-Length", "0") }, ct).ConfigureAwait(false);
                    return;
                }
                partial = true;
            }

            string type = inline && Viewable.TryGetValue(Path.GetExtension(file.Name), out var known) ? known : "application/octet-stream";
            var headers = new List<(string, string)>
            {
                ("Content-Type", type),
                ("Content-Length", (to - from + 1).ToString(System.Globalization.CultureInfo.InvariantCulture)),
                ("Content-Disposition", Disposition(file.Name, inline)),
                ("Accept-Ranges", "bytes"),
                ("Content-Security-Policy", "default-src 'none'; sandbox"),
                ("Referrer-Policy", "no-referrer"),
                ("Cross-Origin-Resource-Policy", "same-origin"),
                ("X-Frame-Options", "DENY"),
            };
            if (partial) headers.Add(("Content-Range", $"bytes {from}-{to}/{length}"));
            await WriteHeadersAsync(stream, partial ? 206 : 200, partial ? "Partial Content" : "OK", headers, ct).ConfigureAwait(false);
            if (headOnly || length == 0)
            {
                if (!headOnly && length == 0) MarkDelivered(index);
                return;
            }

            source.Position = from;
            var buffer = new byte[64 * 1024];
            long left = to - from + 1, sent = 0, reported = 0;
            using var writeIdle = CancellationTokenSource.CreateLinkedTokenSource(ct);
            while (left > 0)
            {
                int read = await source.ReadAsync(buffer.AsMemory(0, (int)Math.Min(buffer.Length, left)), ct).ConfigureAwait(false);
                if (read == 0) break;
                writeIdle.CancelAfter(WriteTimeout);
                await stream.WriteAsync(buffer.AsMemory(0, read), writeIdle.Token).ConfigureAwait(false);
                left -= read;
                sent += read;
                if (sent - reported >= 256 * 1024)
                {
                    reported = sent;
                    Sending?.Invoke(index, from + sent);
                }
            }
            if (left == 0 && from == 0 && to == length - 1) MarkDelivered(index);
        }
    }

    void MarkDelivered(int index)
    {
        lock (_delivered) _delivered[index] = true;
        Delivered?.Invoke(index);
    }

    static Task WriteAsync(NetworkStream stream, int status, string reason, string type, byte[] body, bool headOnly, CancellationToken ct)
    {
        var headers = new[]
        {
            ("Content-Type", type),
            ("Content-Length", body.Length.ToString(System.Globalization.CultureInfo.InvariantCulture)),
            ("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; script-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'"),
            ("Referrer-Policy", "no-referrer"),
            ("Cross-Origin-Resource-Policy", "same-origin"),
            ("X-Frame-Options", "DENY"),
        };
        return WriteThenBodyAsync(stream, status, reason, headers, headOnly ? Array.Empty<byte>() : body, ct);
    }

    static async Task WriteThenBodyAsync(NetworkStream stream, int status, string reason, IEnumerable<(string, string)> headers, byte[] body, CancellationToken ct)
    {
        await WriteHeadersAsync(stream, status, reason, headers, ct).ConfigureAwait(false);
        if (body.Length > 0)
        {
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
            timeout.CancelAfter(WriteTimeout);
            await stream.WriteAsync(body, timeout.Token).ConfigureAwait(false);
        }
    }

    static async Task WriteHeadersAsync(NetworkStream stream, int status, string reason, IEnumerable<(string Name, string Value)> headers, CancellationToken ct)
    {
        var text = new StringBuilder($"HTTP/1.1 {status} {reason}\r\n");
        foreach (var (name, value) in headers) text.Append(name).Append(": ").Append(value).Append("\r\n");
        text.Append("Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n");
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
        timeout.CancelAfter(WriteTimeout);
        await stream.WriteAsync(Encoding.Latin1.GetBytes(text.ToString()), timeout.Token).ConfigureAwait(false);
    }

    public enum RouteKind { NotFound, Page, Download, View, Script, Upload, Ask }
    public readonly record struct RouteResult(RouteKind Kind, int File = -1);

    /// <summary>"/token/" is the page, "/token/f/2" downloads the third file, "/token/v/2" shows it. Anything else: not found.</summary>
    internal static RouteResult Route(string target, string token, int fileCount, bool receiving = false)
    {
        int query = target.IndexOfAny(new[] { '?', '#' });
        if (query >= 0) target = target[..query];
        var segments = target.Split('/');
        // "/token" → ["", "token"]; "/token/" → ["", "token", ""]; "/token/f/2" → ["", "token", "f", "2"]
        if (segments.Length < 2 || segments[0].Length != 0 || !SameToken(segments[1], token)) return new(RouteKind.NotFound);
        if (segments.Length == 2 || segments.Length == 3 && segments[2].Length == 0) return new(RouteKind.Page);
        if (receiving && segments.Length == 3 && segments[2] is "app.js" or "u" or "ask")
            return new(segments[2] switch { "u" => RouteKind.Upload, "ask" => RouteKind.Ask, _ => RouteKind.Script });
        if (segments.Length == 4 && segments[2] is "f" or "v"
            && int.TryParse(segments[3], System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out int index)
            && index < fileCount)
            return new(segments[2] == "f" ? RouteKind.Download : RouteKind.View, index);
        return new(RouteKind.NotFound);
    }

    static bool SameToken(string given, string token)
        => CryptographicOperations.FixedTimeEquals(Encoding.ASCII.GetBytes(given), Encoding.ASCII.GetBytes(token));

    /// <summary>"bytes=0-99", "bytes=100-", "bytes=-500"; one range only.</summary>
    internal static bool TryParseRange(string header, long length, out long from, out long to)
    {
        from = 0;
        to = length - 1;
        if (!header.StartsWith("bytes=", StringComparison.OrdinalIgnoreCase) || length == 0) return false;
        string spec = header[6..].Trim();
        if (spec.Contains(',')) return false;
        int dash = spec.IndexOf('-');
        if (dash < 0) return false;
        string a = spec[..dash].Trim(), b = spec[(dash + 1)..].Trim();
        var number = System.Globalization.NumberStyles.None;
        var culture = System.Globalization.CultureInfo.InvariantCulture;
        if (a.Length == 0)
        {
            if (!long.TryParse(b, number, culture, out long suffix) || suffix == 0) return false;
            from = Math.Max(0, length - suffix);
            return true;
        }
        if (!long.TryParse(a, number, culture, out from) || from >= length) return false;
        if (b.Length == 0) return true;
        if (!long.TryParse(b, number, culture, out to) || to < from) return false;
        to = Math.Min(to, length - 1);
        return true;
    }

    /// <summary>attachment; filename="Fotos_.zip"; filename*=UTF-8''Fotos%C3%A4.zip</summary>
    internal static string Disposition(string name, bool inline)
    {
        string ascii = new string(name.Select(c => c is >= ' ' and < (char)127 and not '"' and not '\\' ? c : '_').ToArray());
        return $"{(inline ? "inline" : "attachment")}; filename=\"{ascii}\"; filename*=UTF-8''{Uri.EscapeDataString(name)}";
    }

    /// <summary>The page the phone sees: the files, each to download (and to open, when the phone can show it).</summary>
    internal static string Page(IReadOnlyList<PhoneFile> files, string token)
    {
        var html = new StringBuilder();
        html.Append("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">")
            .Append("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"robots\" content=\"noindex\">")
            .Append("<title>Holm</title><style>")
            .Append(":root{color-scheme:dark}body{margin:0;padding:28px 16px;background:#000;color:#fff;")
            .Append("font:16px -apple-system,system-ui,'Segoe UI',Roboto,sans-serif}h1{font-size:24px;margin:0 0 4px}")
            .Append("p{color:#a6a6a6;margin:0 0 22px}ul{list-style:none;margin:0;padding:0}")
            .Append("li{display:flex;align-items:center;gap:10px;background:#1c1c1e;border-radius:16px;padding:14px 14px 14px 16px;margin-bottom:10px}")
            .Append(".n{flex:1;min-width:0;overflow-wrap:anywhere}.s{display:block;color:#a6a6a6;font-size:13px;margin-top:2px}")
            .Append("a{background:#0a84ff;color:#fff;text-decoration:none;border-radius:18px;padding:8px 14px;font-weight:600;font-size:14px;white-space:nowrap}")
            .Append("a.o{background:#3a3a3c}.note{margin:22px 0 0;font-size:13px}")
            .Append("</style></head><body><h1>Files from Holm</h1><p>")
            .Append(files.Count == 1 ? "1 file" : $"{files.Count} files").Append(" · ").Append(Size(files.Sum(f => f.Length)))
            .Append("</p><ul>");
        for (int i = 0; i < files.Count; i++)
        {
            var file = files[i];
            html.Append("<li><span class=\"n\">").Append(WebUtility.HtmlEncode(file.Name))
                .Append("<span class=\"s\">").Append(Size(file.Length)).Append("</span></span>");
            if (Viewable.ContainsKey(Path.GetExtension(file.Name)))
                html.Append("<a class=\"o\" href=\"/").Append(token).Append("/v/").Append(i).Append("\">Open</a>");
            html.Append("<a href=\"/").Append(token).Append("/f/").Append(i).Append("\" download>Download</a></li>");
        }
        html.Append("</ul><p class=\"note\">This page only works on the same Wi-Fi as the PC, and only until you're done there.</p></body></html>");
        return html.ToString();
    }

    /// <summary>The page the phone sees to send: one button that opens its photos and files, and a row per file sent.</summary>
    internal static string ReceivePage(string token) => new StringBuilder()
        .Append("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">")
        .Append("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"robots\" content=\"noindex\">")
        .Append("<title>Holm</title><style>")
        .Append(":root{color-scheme:dark}body{margin:0;padding:28px 16px;background:#000;color:#fff;")
        .Append("font:16px -apple-system,system-ui,'Segoe UI',Roboto,sans-serif}h1{font-size:24px;margin:0 0 4px}")
        .Append("p{color:#a6a6a6;margin:0 0 22px}ul{list-style:none;margin:22px 0 0;padding:0}")
        .Append("li{background:#1c1c1e;border-radius:16px;padding:14px 16px;margin-bottom:10px;overflow-wrap:anywhere}")
        .Append(".s{display:block;color:#a6a6a6;font-size:13px;margin-top:2px}")
        .Append("label{display:block;text-align:center;background:#0a84ff;color:#fff;border-radius:22px;padding:14px;font-weight:600;font-size:17px}")
        .Append("input{position:absolute;opacity:0;width:1px;height:1px}.note{margin:22px 0 0;font-size:13px}")
        .Append("</style></head><body><h1>Send to your computer</h1><p>Photos, videos and files go to its Downloads folder.</p>")
        .Append("<label>Choose photos or files<input id=\"f\" type=\"file\" multiple></label><ul id=\"l\"></ul>")
        .Append("<p class=\"note\">This page only works on the same Wi-Fi as the computer, and only until you're done there.</p>")
        .Append("<script src=\"/").Append(token).Append("/app.js\"></script></body></html>")
        .ToString();

    /// <summary>
    /// Asks the computer first (once for this page), then sends the chosen files one after another, each with its
    /// progress in its row.
    /// </summary>
    const string SendScript = """
        const input = document.getElementById('f'), list = document.getElementById('l');
        const base = location.pathname.replace(/\/?$/, '/');
        function newSession() {
          return Array.from(crypto.getRandomValues(new Uint8Array(16)), b => b.toString(16).padStart(2, '0')).join('');
        }
        let queue = Promise.resolve();
        input.addEventListener('change', () => {
          const files = Array.from(input.files), rows = [];
          for (const file of files) {
            const row = document.createElement('li'), state = document.createElement('span');
            row.textContent = file.name;
            state.className = 's';
            state.textContent = 'Waiting for OK on the computer';
            row.appendChild(state);
            list.appendChild(row);
            rows.push(state);
          }
          input.value = '';
          if (files.length === 0) return;
          queue = queue.then(async () => {
            const session = newSession();
            if (!await ask(session, files)) { for (const state of rows) state.textContent = 'Declined on the computer'; return; }
            for (let i = 0; i < files.length; i++) await send(session, files[i], rows[i]);
          });
        });
        async function ask(session, files) {
          try {
            const headers = {
              'X-Session': session, 'X-Name': encodeURIComponent(files[0].name),
              'X-Count': String(files.length), 'X-Size': String(files.reduce((sum, f) => sum + f.size, 0))
            };
            if (files.length <= 32) headers['X-Names'] = files.map(f => encodeURIComponent(f.name)).join(',');
            const answer = await fetch(base + 'ask', { method: 'POST', headers });
            return answer.status === 200;
          } catch { return false; }
        }
        function send(session, file, state) {
          return new Promise(done => {
            const request = new XMLHttpRequest();
            request.open('POST', base + 'u');
            request.setRequestHeader('X-Session', session);
            request.setRequestHeader('X-Name', encodeURIComponent(file.name));
            request.upload.onprogress = e => { if (e.lengthComputable) state.textContent = Math.floor(e.loaded * 100 / e.total) + ' %'; };
            request.onload = () => { state.textContent = request.status === 200 ? 'On the computer ✓' : (request.responseText || 'Not sent'); done(); };
            request.onerror = () => { state.textContent = 'Not sent. Still on the same Wi-Fi?'; done(); };
            request.send(file);
          });
        }
        """;

    internal static string Size(long bytes) => bytes switch
    {
        < 1024 => $"{bytes} B",
        < 1024 * 1024 => $"{bytes / 1024.0:0.#} KB",
        < 1024L * 1024 * 1024 => $"{bytes / (1024.0 * 1024):0.#} MB",
        _ => $"{bytes / (1024.0 * 1024 * 1024):0.##} GB",
    };

    static string Base64Url(byte[] bytes) => Convert.ToBase64String(bytes).TrimEnd('=').Replace('+', '-').Replace('/', '_');

    int _disposed;

    public void Dispose()
    {
        // Its own flag: after the 30-minute cap the token is cancelled already, and the listener must still close.
        if (Interlocked.Exchange(ref _disposed, 1) != 0) return;
        _cts.Cancel();
        lock (_sessions) _sessions.Clear();
        try { _listener.Stop(); } catch (SocketException) { }
        _cts.Dispose();
    }
}

/// <summary>The address a phone on the same Wi-Fi reaches this PC at.</summary>
public static class LanAddress
{
    public readonly record struct Candidate(string Name, string Description, NetworkInterfaceType Type, bool Up, IPAddress Address, bool HasGateway);

    static readonly string[] Virtual =
    {
        "hyper-v", "vethernet", "virtualbox", "vmware", "wsl", "docker", "vpn", "tap-windows", "wintun", "wireguard",
        "tailscale", "zerotier", "bluetooth", "loopback", "npcap",
    };

    internal static bool IsVirtualAdapter(string? name, string? description)
    {
        string combined = (name ?? "") + " " + (description ?? "");
        return Virtual.Any(v => combined.Contains(v, StringComparison.OrdinalIgnoreCase));
    }

    static readonly NetworkInterfaceType[] Physical =
    {
        NetworkInterfaceType.Wireless80211, NetworkInterfaceType.Ethernet, NetworkInterfaceType.GigabitEthernet,
        NetworkInterfaceType.FastEthernetT, NetworkInterfaceType.FastEthernetFx, NetworkInterfaceType.Ethernet3Megabit,
    };

    /// <summary>A Wi-Fi or Ethernet adapter's IPv4 address on a network with a router, Wi-Fi first. Null if there is none.</summary>
    public static IPAddress? Pick(IEnumerable<Candidate> candidates)
        => candidates
            .Where(c => c.Up && c.HasGateway && Array.IndexOf(Physical, c.Type) >= 0
                        && c.Address.AddressFamily == AddressFamily.InterNetwork && !IPAddress.IsLoopback(c.Address)
                        && !c.Address.ToString().StartsWith("169.254.", StringComparison.Ordinal)
                        && !Virtual.Any(v => (c.Name + " " + c.Description).Contains(v, StringComparison.OrdinalIgnoreCase)))
            .OrderBy(c => c.Type == NetworkInterfaceType.Wireless80211 ? 0 : 1)
            .Select(c => c.Address)
            .FirstOrDefault();

    public static IPAddress? Find()
    {
        var candidates = new List<Candidate>();
        try
        {
            foreach (var nic in NetworkInterface.GetAllNetworkInterfaces())
            {
                IPInterfaceProperties properties;
                try { properties = nic.GetIPProperties(); }
                catch (NetworkInformationException) { continue; }
                bool gateway = properties.GatewayAddresses.Any(g => g.Address.AddressFamily == AddressFamily.InterNetwork && !g.Address.Equals(IPAddress.Any));
                foreach (var unicast in properties.UnicastAddresses)
                    candidates.Add(new Candidate(nic.Name, nic.Description, nic.NetworkInterfaceType, nic.OperationalStatus == OperationalStatus.Up, unicast.Address, gateway));
            }
        }
        catch (NetworkInformationException ex) { Diag.Log("Network adapters unavailable: " + ex.Message); }
        return Pick(candidates);
    }
}
