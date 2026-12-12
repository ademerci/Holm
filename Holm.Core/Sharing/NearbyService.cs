using System;
using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.NetworkInformation;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;

namespace WinNotch.Sharing;

/// <summary>Another Holm on the same network (unauthenticated LAN announcement unless verified via SAS).</summary>
public sealed record NearbyPeer(Guid Id, string Name, IPEndPoint Endpoint, DateTime LastSeen, bool Authenticated = false);

/// <summary>
/// Finds other Holm apps on the local network (a small UDP broadcast) and accepts their transfers
/// (TCP). Each connection agrees on a fresh key (ECDH P-256), so nothing crosses the network in clear text.
/// Nothing polls: there is one small query every 30 seconds (and one when the network changes), and others answer it.
/// </summary>
public sealed class NearbyService : IDisposable
{
    public const int DefaultDiscoveryPort = 47811;
    const string App = "WinNotch"; // the app's former name, kept so Holm and older versions still find each other
    static readonly TimeSpan PeerLifetime = TimeSpan.FromMinutes(3);
    /// <summary>A connection has this long for its key exchange and its first Offer before it is closed.</summary>
    public static readonly TimeSpan HandshakeTimeout = TimeSpan.FromSeconds(20);
    /// <summary>Key exchanges run side by side up to this many; only a valid Offer then competes for the one transfer slot.</summary>
    internal const int MaxConcurrentHandshakes = 4;
    /// <summary>Hard cap on discovered peers in memory and per source IP.</summary>
    public const int MaxPeers = 64;
    public const int MaxPeersPerIp = 2;
    /// <summary>Maximum simultaneous TCP handshakes allowed from a single LAN IP.</summary>
    internal const int MaxHandshakesPerIp = 1;
    /// <summary>Cooldown applied to a remote IP after a transfer is declined.</summary>
    internal static readonly TimeSpan DeclineCooldown = TimeSpan.FromSeconds(60);
    static readonly TimeSpan QueryReplyPerIpInterval = TimeSpan.FromSeconds(2);
    const int MaxQueryRepliesPerSecond = 10;
    const int MaxTrackedAddresses = 256;

    readonly Guid _id = Guid.NewGuid();
    readonly string _name;
    readonly int _discoveryPort;
    readonly TimeSpan _handshakeTimeout;
    readonly IReadOnlyList<IPEndPoint> _extraTargets;
    readonly ConcurrentDictionary<Guid, NearbyPeer> _peers = new();
    readonly SemaphoreSlim _incomingSlot = new(1, 1);
    readonly SemaphoreSlim _handshakes = new(MaxConcurrentHandshakes, MaxConcurrentHandshakes);
    readonly object _ipGuardLock = new();
    readonly Dictionary<IPAddress, int> _handshakesByIp = new();
    readonly Dictionary<IPAddress, DateTime> _declinedUntil = new();
    readonly Dictionary<IPAddress, DateTime> _lastQueryReplyByIp = new();
    DateTime _queryWindowStart = DateTime.MinValue;
    int _queryRepliesInWindow;
    UdpClient? _udp;
    TcpListener? _tcp;
    CancellationTokenSource? _cts;
    int _tcpPort;
    IPEndPoint[]? _targets; // where to announce; looked up again when an address changes

    /// <summary>Test hook: enforce <see cref="MaxHandshakesPerIp"/> on loopback connections too.</summary>
    internal bool EnforcePerIpOnLoopback { get; set; }

    /// <summary>The peer list changed. Raised on a worker thread.</summary>
    public event Action? PeersChanged;

    /// <summary>
    /// Handles an incoming transfer (normally <see cref="FileTransfer.ReceiveAsync"/> with the user's answer).
    /// Only one runs at a time; others are turned away while it does.
    /// </summary>
    public Func<SecureChannel, string, Task>? Incoming { get; set; }

    /// <param name="extraTargets">Also announce to these endpoints (used by the tests, which run two services on one machine).</param>
    public NearbyService(string name, int discoveryPort = DefaultDiscoveryPort, IReadOnlyList<IPEndPoint>? extraTargets = null)
        : this(name, discoveryPort, extraTargets, HandshakeTimeout) { }

    internal NearbyService(string name, int discoveryPort, IReadOnlyList<IPEndPoint>? extraTargets, TimeSpan handshakeTimeout)
    {
        _name = name;
        _discoveryPort = discoveryPort;
        _handshakeTimeout = handshakeTimeout > TimeSpan.Zero ? handshakeTimeout : HandshakeTimeout;
        _extraTargets = extraTargets ?? Array.Empty<IPEndPoint>();
    }

    public bool IsRunning => _cts != null;
    public Guid Id => _id;

    public IReadOnlyList<NearbyPeer> Peers
        => _peers.Values.Where(p => DateTime.UtcNow - p.LastSeen < PeerLifetime).OrderBy(p => p.Name, StringComparer.CurrentCultureIgnoreCase).ToList();

    public void Start()
    {
        if (_cts != null) return;
        var cts = new CancellationTokenSource();
        try
        {
            _tcp = new TcpListener(IPAddress.Any, 0);
            _tcp.Start(4);
            _tcpPort = ((IPEndPoint)_tcp.LocalEndpoint).Port;

            _udp = new UdpClient(AddressFamily.InterNetwork) { ExclusiveAddressUse = false, EnableBroadcast = true };
            _udp.Client.SetSocketOption(SocketOptionLevel.Socket, SocketOptionName.ReuseAddress, true);
            _udp.Client.Bind(new IPEndPoint(IPAddress.Any, _discoveryPort));
        }
        catch
        {
            _tcp?.Stop(); _tcp = null;
            _udp?.Dispose(); _udp = null;
            cts.Dispose();
            throw;
        }
        _cts = cts;
        NetworkChange.NetworkAddressChanged += OnAddressChanged;
        _ = ListenAsync(cts.Token);
        _ = AcceptAsync(cts.Token);
        _ = AnnounceAsync(cts.Token);
    }

    public void Stop()
    {
        if (_cts == null) return;
        try { Broadcast("bye"); } catch { }
        NetworkChange.NetworkAddressChanged -= OnAddressChanged;
        _targets = null;
        _cts.Cancel();
        _cts.Dispose();
        _cts = null;
        _tcp?.Stop(); _tcp = null;
        _udp?.Dispose(); _udp = null;
        if (!_peers.IsEmpty) { _peers.Clear(); PeersChanged?.Invoke(); }
    }

    public void Dispose() => Stop();

    /// <summary>Asks everyone to answer now, and waits a moment for the answers.</summary>
    public async Task RefreshAsync(CancellationToken ct = default)
    {
        if (_cts == null) return;
        Broadcast("query");
        await Task.Delay(700, ct).ConfigureAwait(false);
    }

    /// <summary>Records a declined transfer from <paramref name="ip"/>, silencing follow-up handshakes during cooldown.</summary>
    public void RecordDeclined(IPAddress ip)
    {
        var normalized = ip.IsIPv4MappedToIPv6 ? ip.MapToIPv4() : ip;
        var now = DateTime.UtcNow;
        lock (_ipGuardLock)
        {
            PruneIpMap(_declinedUntil, now);
            _declinedUntil[normalized] = now + DeclineCooldown;
        }
    }

    public void RecordDeclined(string? ipText)
    {
        if (!string.IsNullOrWhiteSpace(ipText) && IPAddress.TryParse(ipText, out var ip))
            RecordDeclined(ip);
    }

    internal bool IsInDeclineCooldown(IPAddress ip, DateTime? nowUtc = null)
    {
        var normalized = ip.IsIPv4MappedToIPv6 ? ip.MapToIPv4() : ip;
        var now = nowUtc ?? DateTime.UtcNow;
        lock (_ipGuardLock)
        {
            if (!_declinedUntil.TryGetValue(normalized, out var until)) return false;
            if (now < until) return true;
            _declinedUntil.Remove(normalized);
            return false;
        }
    }

    internal bool TryAcquireHandshakeIp(IPAddress ip)
    {
        var normalized = ip.IsIPv4MappedToIPv6 ? ip.MapToIPv4() : ip;
        int cap = IPAddress.IsLoopback(normalized) && !EnforcePerIpOnLoopback ? MaxConcurrentHandshakes : MaxHandshakesPerIp;
        lock (_ipGuardLock)
        {
            _handshakesByIp.TryGetValue(normalized, out int current);
            if (current >= cap) return false;
            _handshakesByIp[normalized] = current + 1;
            return true;
        }
    }

    internal void ReleaseHandshakeIp(IPAddress ip)
    {
        var normalized = ip.IsIPv4MappedToIPv6 ? ip.MapToIPv4() : ip;
        lock (_ipGuardLock)
        {
            if (!_handshakesByIp.TryGetValue(normalized, out int current)) return;
            if (current <= 1) _handshakesByIp.Remove(normalized);
            else _handshakesByIp[normalized] = current - 1;
        }
    }

    internal bool AllowQueryReply(IPAddress ip, DateTime now)
    {
        var normalized = ip.IsIPv4MappedToIPv6 ? ip.MapToIPv4() : ip;
        lock (_ipGuardLock)
        {
            if (now - _queryWindowStart >= TimeSpan.FromSeconds(1))
            {
                _queryWindowStart = now;
                _queryRepliesInWindow = 0;
            }
            if (_queryRepliesInWindow >= MaxQueryRepliesPerSecond) return false;
            if (_lastQueryReplyByIp.TryGetValue(normalized, out var last) && now - last < QueryReplyPerIpInterval)
                return false;
            if (_lastQueryReplyByIp.Count >= MaxTrackedAddresses)
            {
                foreach (var k in _lastQueryReplyByIp.Where(p => now - p.Value >= QueryReplyPerIpInterval).Select(p => p.Key).ToList())
                    _lastQueryReplyByIp.Remove(k);
                if (_lastQueryReplyByIp.Count >= MaxTrackedAddresses)
                    _lastQueryReplyByIp.Clear();
            }
            _lastQueryReplyByIp[normalized] = now;
            _queryRepliesInWindow++;
            return true;
        }
    }

    static void PruneIpMap(Dictionary<IPAddress, DateTime> map, DateTime now)
    {
        foreach (var key in map.Where(p => p.Value <= now).Select(p => p.Key).ToList())
            map.Remove(key);
        while (map.Count >= MaxTrackedAddresses)
        {
            var oldest = map.OrderBy(p => p.Value).First().Key;
            map.Remove(oldest);
        }
    }

    /// <summary>Connects to a peer for sending; the returned channel is encrypted with an out-of-band SAS code.</summary>
    public static async Task<SecureChannel> ConnectAsync(NearbyPeer peer, CancellationToken ct)
    {
        var client = new TcpClient(AddressFamily.InterNetwork) { NoDelay = true };
        try
        {
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
            timeout.CancelAfter(TimeSpan.FromSeconds(8));
            await client.ConnectAsync(peer.Endpoint, timeout.Token).ConfigureAwait(false);
            var stream = new NetworkStream(client.Client, ownsSocket: true);
            var (key, sas) = await AgreeKeyWithSasAsync(stream, initiator: true, timeout.Token).ConfigureAwait(false);
            try { return new SecureChannel(stream, key, initiator: true, verificationCode: sas, authenticated: false); }
            finally { CryptographicOperations.ZeroMemory(key); }
        }
        catch
        {
            client.Dispose();
            throw;
        }
    }

    // ───────────── discovery ─────────────

    sealed record Packet(string App, int V, string T, Guid Id, string Name, int Port);

    async Task AnnounceAsync(CancellationToken ct)
    {
        try
        {
            Broadcast("query"); // introduces us and asks the others to say hello
            await Task.Delay(TimeSpan.FromMilliseconds(900), ct).ConfigureAwait(false);
            Broadcast("query"); // once more, in case Wi-Fi dropped the first broadcast
            while (!ct.IsCancellationRequested)
            {
                // A query rather than a hello: the others answer it, so a peer that missed us finds us within 30 s.
                await Task.Delay(TimeSpan.FromSeconds(30), ct).ConfigureAwait(false);
                Broadcast("query");
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { Diag.Log("Nearby announce stopped: " + ex.Message); }
    }

    void Broadcast(string type)
    {
        var udp = _udp;
        if (udp == null) return;
        var bytes = Serialize(type);
        foreach (var target in Targets())
        {
            try { udp.Send(bytes, bytes.Length, target); }
            catch (SocketException) { } // an interface that went away
        }
    }

    byte[] Serialize(string type)
        => JsonSerializer.SerializeToUtf8Bytes(new Packet(App, 1, type, _id, _name, _tcpPort));

    void OnAddressChanged(object? sender, EventArgs e)
    {
        _targets = null;
        // A new network (Wi-Fi switched, VPN, wake from sleep): ask who's there now instead of waiting for the next round.
        try { Broadcast("query"); } catch { }
    }

    /// <summary>
    /// The broadcast address of every IPv4 network we're on, plus the extra targets. Listing the network adapters
    /// is the expensive part of the announcement, so the list is kept until Windows reports a changed address.
    /// </summary>
    IPEndPoint[] Targets() => _targets ??= FindTargets().ToArray();

    IEnumerable<IPEndPoint> FindTargets()
    {
        var seen = new HashSet<IPAddress> { IPAddress.Broadcast };
        yield return new IPEndPoint(IPAddress.Broadcast, _discoveryPort);
        NetworkInterface[] interfaces;
        try { interfaces = NetworkInterface.GetAllNetworkInterfaces(); } catch { interfaces = Array.Empty<NetworkInterface>(); }
        foreach (var nic in interfaces)
        {
            if (nic.OperationalStatus != OperationalStatus.Up || nic.NetworkInterfaceType == NetworkInterfaceType.Loopback) continue;
            if (LanAddress.IsVirtualAdapter(nic.Name, nic.Description)) continue;
            UnicastIPAddressInformationCollection addresses;
            try { addresses = nic.GetIPProperties().UnicastAddresses; } catch { continue; }
            foreach (var address in addresses)
            {
                if (address.Address.AddressFamily != AddressFamily.InterNetwork || address.IPv4Mask == null) continue;
                var ip = address.Address.GetAddressBytes();
                var mask = address.IPv4Mask.GetAddressBytes();
                if (mask.All(b => b == 0)) continue;
                var broadcast = new byte[4];
                for (int i = 0; i < 4; i++) broadcast[i] = (byte)(ip[i] | ~mask[i]);
                var target = new IPAddress(broadcast);
                if (seen.Add(target)) yield return new IPEndPoint(target, _discoveryPort);
            }
        }
        foreach (var extra in _extraTargets) yield return extra;
    }

    async Task ListenAsync(CancellationToken ct)
    {
        var udp = _udp!;
        while (!ct.IsCancellationRequested)
        {
            UdpReceiveResult result;
            try { result = await udp.ReceiveAsync(ct).ConfigureAwait(false); }
            catch (OperationCanceledException) { return; }
            catch (ObjectDisposedException) { return; }
            catch (SocketException) { continue; } // e.g. ICMP "port unreachable" from an earlier send

            Packet? packet;
            try { packet = result.Buffer.Length <= 2048 ? JsonSerializer.Deserialize<Packet>(result.Buffer) : null; }
            catch (JsonException) { continue; }
            if (packet == null || packet.App != App || packet.V != 1 || packet.Id == _id) continue;

            var now = DateTime.UtcNow;
            var senderIp = result.RemoteEndPoint.Address;
            if (result.RemoteEndPoint.Port <= 0 || !SharingGuards.IsLocalLanAddress(senderIp)) continue;
            PruneExpiredPeers(now);
            if (packet.T == "bye")
            {
                if (_peers.TryGetValue(packet.Id, out var existingBye)
                    && existingBye.Endpoint.Address.Equals(senderIp)
                    && _peers.TryRemove(packet.Id, out _))
                    PeersChanged?.Invoke();
                continue;
            }
            if (packet.Port is <= 0 or > 65535) continue;

            // Refuse to overwrite an active, non-expired peer entry from a different source IP (HOLM-SEC-002).
            if (_peers.TryGetValue(packet.Id, out var existing)
                && now - existing.LastSeen < PeerLifetime
                && !existing.Endpoint.Address.Equals(senderIp))
            {
                continue;
            }

            string name = FileTransfer.CleanDisplayName(packet.Name, 40);
            var peer = new NearbyPeer(packet.Id, name.Length > 0 ? name : "Holm", new IPEndPoint(senderIp, packet.Port), now, Authenticated: false);
            bool isNew = !_peers.ContainsKey(packet.Id);
            if (isNew)
            {
                // Remove restarted duplicate (same name + same IP) before checking per-IP & global caps.
                RemoveRestartedDuplicates(_peers, peer);
                int fromIp = _peers.Values.Count(p => p.Id != peer.Id && now - p.LastSeen < PeerLifetime && p.Endpoint.Address.Equals(senderIp));
                if (fromIp >= MaxPeersPerIp || _peers.Count >= MaxPeers)
                    continue;
            }
            _peers[packet.Id] = peer;
            if (isNew) PeersChanged?.Invoke();

            if (packet.T == "query" && AllowQueryReply(senderIp, now))
            {
                var reply = Serialize("hello");
                try { await udp.SendAsync(reply, reply.Length, result.RemoteEndPoint).ConfigureAwait(false); }
                catch (Exception) { }
            }
        }
    }

    void PruneExpiredPeers(DateTime now)
    {
        bool removed = false;
        foreach (var pair in _peers)
        {
            if (now - pair.Value.LastSeen >= PeerLifetime && _peers.TryRemove(pair.Key, out _))
                removed = true;
        }
        if (removed) PeersChanged?.Invoke();
    }

    /// <summary>Drops older entries with the same name and address as <paramref name="peer"/> but another id.</summary>
    internal static void RemoveRestartedDuplicates(ConcurrentDictionary<Guid, NearbyPeer> peers, NearbyPeer peer)
    {
        foreach (var old in peers.Values.Where(p => p.Id != peer.Id && p.Name == peer.Name
                                                    && p.Endpoint.Address.Equals(peer.Endpoint.Address)).ToList())
            peers.TryRemove(old.Id, out _);
    }

    // ───────────── incoming transfers ─────────────

    async Task AcceptAsync(CancellationToken ct)
    {
        var listener = _tcp!;
        while (!ct.IsCancellationRequested)
        {
            TcpClient client;
            try { client = await listener.AcceptTcpClientAsync(ct).ConfigureAwait(false); }
            catch (OperationCanceledException) { return; }
            catch (ObjectDisposedException) { return; }
            catch (SocketException) { continue; }
            var remoteIp = (client.Client.RemoteEndPoint as IPEndPoint)?.Address;
            if (remoteIp == null || !SharingGuards.IsLocalLanAddress(remoteIp) || IsInDeclineCooldown(remoteIp))
            {
                client.Dispose();
                continue;
            }
            if (!_handshakes.Wait(0)) { client.Dispose(); continue; } // too many half-open connections at once
            if (!TryAcquireHandshakeIp(remoteIp))
            {
                _handshakes.Release();
                client.Dispose();
                continue;
            }
            _ = HandleAsync(client, remoteIp, ct);
        }
    }

    /// <summary>
    /// One incoming connection. The key exchange and the first frame run under a short timeout and only take one of
    /// a few handshake permits; the single transfer slot is taken only once a valid Offer has arrived (HOLM-SEC-005),
    /// so silent connections from someone on the network cannot block real transfers.
    /// </summary>
    async Task HandleAsync(TcpClient client, IPAddress remoteIp, CancellationToken ct)
    {
        bool handshakeHeld = true;
        bool hasSlot = false;
        void ReleaseHandshake()
        {
            if (!handshakeHeld) return;
            handshakeHeld = false;
            ReleaseHandshakeIp(remoteIp);
            _handshakes.Release();
        }
        try
        {
            using (client)
            {
                var handler = Incoming;
                if (handler == null) return;
                client.NoDelay = true;
                var stream = new NetworkStream(client.Client, ownsSocket: false);
                using var handshake = CancellationTokenSource.CreateLinkedTokenSource(ct);
                handshake.CancelAfter(_handshakeTimeout);
                var (key, sas) = await AgreeKeyWithSasAsync(stream, initiator: false, handshake.Token).ConfigureAwait(false);
                SecureChannel channel;
                try { channel = new SecureChannel(stream, key, initiator: false, verificationCode: sas, authenticated: false); }
                finally { CryptographicOperations.ZeroMemory(key); }
                await using (channel)
                {
                    // Check and keep the Offer; the handler then reads that same frame, so the conversation is unchanged.
                    var first = await channel.ReceiveAndBufferAsync(handshake.Token).ConfigureAwait(false);
                    FileTransfer.ParseOfferFrame(first);
                    ReleaseHandshake();

                    if (!await _incomingSlot.WaitAsync(0, ct).ConfigureAwait(false)) return; // already busy with someone
                    hasSlot = true;
                    await handler(channel, remoteIp.ToString()).ConfigureAwait(false);
                }
            }
        }
        catch (Exception ex) { Diag.Log("Incoming transfer failed: " + ex.Message); }
        finally
        {
            if (hasSlot) _incomingSlot.Release();
            ReleaseHandshake();
        }
    }

    /// <summary>
    /// Ephemeral ECDH: both sides send a fresh NIST P-256 public key; the shared key and a 6-digit
    /// Short Authentication String (SAS) both cover the transcript of the two public keys.
    /// </summary>
    internal static async Task<byte[]> AgreeKeyAsync(Stream stream, bool initiator, CancellationToken ct)
        => (await AgreeKeyWithSasAsync(stream, initiator, ct).ConfigureAwait(false)).Key;

    internal static async Task<(byte[] Key, string Sas)> AgreeKeyWithSasAsync(Stream stream, bool initiator, CancellationToken ct)
    {
        using var ecdh = ECDiffieHellman.Create(ECCurve.NamedCurves.nistP256);
        byte[] mine = ecdh.PublicKey.ExportSubjectPublicKeyInfo();
        var lengthPrefix = new byte[] { (byte)(mine.Length >> 8), (byte)mine.Length };
        await stream.WriteAsync(lengthPrefix, ct).ConfigureAwait(false);
        await stream.WriteAsync(mine, ct).ConfigureAwait(false);

        var header = new byte[2];
        await stream.ReadExactlyAsync(header, ct).ConfigureAwait(false);
        int length = (header[0] << 8) | header[1];
        if (length is < 32 or > 512) throw new InvalidDataException("Bad key.");
        var theirs = new byte[length];
        await stream.ReadExactlyAsync(theirs, ct).ConfigureAwait(false);

        ECDiffieHellman other;
        try { other = SecurityGuards.ImportP256PublicKey(theirs); }
        catch (Exception ex) when (ex is CryptographicException or ArgumentException)
        {
            throw new InvalidDataException("Bad key.", ex);
        }
        using (other)
        {
            byte[] transcript = SHA256.HashData(initiator ? Concat(mine, theirs) : Concat(theirs, mine));
            byte[] key = ecdh.DeriveKeyFromHash(other.PublicKey, HashAlgorithmName.SHA256, Encoding.ASCII.GetBytes("WinNotch LAN v1"), transcript);
            string sas = ComputeSas(transcript);
            return (key, sas);
        }
    }

    internal static string ComputeSas(byte[] transcript)
    {
        byte[] label = "Holm LAN SAS v1"u8.ToArray();
        byte[] input = new byte[transcript.Length + label.Length];
        transcript.CopyTo(input, 0);
        label.CopyTo(input, transcript.Length);
        byte[] hash = SHA256.HashData(input);
        uint code = BinaryPrimitives.ReadUInt32BigEndian(hash) % 1_000_000;
        return code.ToString("D6", CultureInfo.InvariantCulture);
    }

    static byte[] Concat(byte[] a, byte[] b)
    {
        var all = new byte[a.Length + b.Length];
        a.CopyTo(all, 0);
        b.CopyTo(all, a.Length);
        return all;
    }
}
