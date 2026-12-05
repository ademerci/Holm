using System.Collections.Concurrent;
using System.Net;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text.Json;
using WinNotch.Sharing;

namespace WinNotch.Tests;

/// <summary>Two notches on "the same network": two services on this machine that announce to each other over loopback.</summary>
public class NearbyServiceTests
{
    static (NearbyService A, NearbyService B) Pair(string nameA, string nameB, TimeSpan? handshakeTimeout = null)
    {
        int portA = Random.Shared.Next(48000, 49000), portB = portA + 1;
        var a = new NearbyService(nameA, portA, new[] { new IPEndPoint(IPAddress.Loopback, portB) });
        var b = handshakeTimeout is { } timeout
            ? new NearbyService(nameB, portB, new[] { new IPEndPoint(IPAddress.Loopback, portA) }, timeout)
            : new NearbyService(nameB, portB, new[] { new IPEndPoint(IPAddress.Loopback, portA) });
        return (a, b);
    }

    static byte[] OfferFrame(string name = "Lena.txt") => new byte[] { 1 }.Concat(JsonSerializer.SerializeToUtf8Bytes(new
    {
        Sender = "Noah", Files = new[] { new { Name = name, Size = 1 } },
    })).ToArray();

    static async Task<NearbyPeer> WaitForPeerAsync(NearbyService service, string name)
    {
        for (int i = 0; i < 100; i++)
        {
            var peer = service.Peers.FirstOrDefault(p => p.Name == name);
            if (peer != null) return peer;
            await Task.Delay(100);
        }
        throw new TimeoutException($"{name} was never discovered.");
    }

    [Fact]
    public async Task Services_find_each_other_and_forget_on_stop()
    {
        var (a, b) = Pair("Noah", "Lena");
        using (a)
        using (b)
        {
            a.Start();
            b.Start();
            var lena = await WaitForPeerAsync(a, "Lena");
            var noah = await WaitForPeerAsync(b, "Noah");

            Assert.Equal(b.Id, lena.Id);
            Assert.Equal(a.Id, noah.Id);
            Assert.DoesNotContain(a.Peers, p => p.Id == a.Id); // never lists itself

            b.Stop(); // says goodbye
            for (int i = 0; i < 50 && a.Peers.Any(p => p.Id == lena.Id); i++) await Task.Delay(100);
            Assert.DoesNotContain(a.Peers, p => p.Id == lena.Id);
        }
    }

    [Fact]
    public async Task A_file_goes_from_one_notch_to_the_other_encrypted()
    {
        using var source = new TempFolder();
        using var downloads = new TempFolder();
        var content = RandomNumberGenerator.GetBytes(200_000);
        string path = source.File("Holiday.zip", content);
        var (a, b) = Pair("Noah", "Lena");
        var received = new TaskCompletionSource<IReadOnlyList<string>?>();
        b.Incoming = async (channel, from) =>
        {
            try { received.TrySetResult(await FileTransfer.ReceiveAsync(channel, _ => Task.FromResult(true), downloads.Path, null, Net.Timeout())); }
            catch (Exception ex) { received.TrySetException(ex); }
        };

        using (a)
        using (b)
        {
            a.Start();
            b.Start();
            var lena = await WaitForPeerAsync(a, "Lena");

            await using var channel = await NearbyService.ConnectAsync(lena, Net.Timeout());
            bool accepted = await FileTransfer.SendAsync(channel, "Noah", new[] { path }, null, Net.Timeout());
            var saved = await received.Task.WaitAsync(TimeSpan.FromSeconds(30));

            Assert.True(accepted);
            Assert.Equal(content, File.ReadAllBytes(saved!.Single()));
        }
    }

    [Fact]
    public async Task Only_one_incoming_transfer_at_a_time()
    {
        var (a, b) = Pair("Noah", "Lena");
        var firstArrived = new TaskCompletionSource();
        var release = new TaskCompletionSource();
        b.Incoming = async (channel, from) => { firstArrived.TrySetResult(); await release.Task; };

        using (a)
        using (b)
        {
            a.Start();
            b.Start();
            var lena = await WaitForPeerAsync(a, "Lena");

            await using var first = await NearbyService.ConnectAsync(lena, Net.Timeout());
            await first.SendAsync(OfferFrame(), Net.Timeout());
            await firstArrived.Task.WaitAsync(TimeSpan.FromSeconds(10));

            // A second valid Offer is turned away while the first one owns the slot.
            await Assert.ThrowsAnyAsync<Exception>(async () =>
            {
                await using var second = await NearbyService.ConnectAsync(lena, Net.Timeout(10));
                await second.SendAsync(OfferFrame(), Net.Timeout(10));
                await second.ReceiveAsync(Net.Timeout(10));
            });
            release.SetResult();
        }
    }

    [Fact]
    public async Task Silent_connections_do_not_take_the_transfer_slot()
    {
        using var source = new TempFolder();
        using var downloads = new TempFolder();
        string path = source.File("hello.txt", "hello"u8.ToArray());
        var (a, b) = Pair("Noah", "Lena", TimeSpan.FromSeconds(30));
        var received = new TaskCompletionSource<IReadOnlyList<string>?>(TaskCreationOptions.RunContinuationsAsynchronously);
        b.Incoming = async (channel, from) =>
        {
            try { received.TrySetResult(await FileTransfer.ReceiveAsync(channel, _ => Task.FromResult(true), downloads.Path, null, Net.Timeout())); }
            catch (Exception ex) { received.TrySetException(ex); }
        };

        using (a)
        using (b)
        {
            a.Start();
            b.Start();
            var lena = await WaitForPeerAsync(a, "Lena");
            var silent = new List<TcpClient>();
            try
            {
                // Fewer than the handshake limit: they stay open, sending nothing, for the whole test.
                for (int i = 0; i < NearbyService.MaxConcurrentHandshakes - 1; i++)
                {
                    var client = new TcpClient();
                    await client.ConnectAsync(lena.Endpoint);
                    silent.Add(client);
                }
                await Task.Delay(200);

                await using var channel = await NearbyService.ConnectAsync(lena, Net.Timeout());
                Assert.True(await FileTransfer.SendAsync(channel, "Noah", new[] { path }, null, Net.Timeout()));
                var saved = await received.Task.WaitAsync(TimeSpan.FromSeconds(10));
                Assert.Equal("hello", File.ReadAllText(saved!.Single()));
            }
            finally
            {
                foreach (var client in silent) client.Dispose();
            }
        }
    }

    [Fact]
    public async Task Silent_handshakes_time_out_and_return_their_permits()
    {
        var (a, b) = Pair("Noah", "Lena", TimeSpan.FromMilliseconds(500));
        b.Incoming = (_, _) => Task.CompletedTask;
        using (a)
        using (b)
        {
            a.Start();
            b.Start();
            var lena = await WaitForPeerAsync(a, "Lena");
            var silent = new List<TcpClient>();
            try
            {
                for (int i = 0; i < NearbyService.MaxConcurrentHandshakes; i++)
                {
                    var client = new TcpClient();
                    await client.ConnectAsync(lena.Endpoint);
                    silent.Add(client);
                }
                await Task.Delay(100);
                using (var extra = new TcpClient())
                {
                    // Over the limit: closed straight away, without a key.
                    await extra.ConnectAsync(lena.Endpoint);
                    Assert.Equal(0, await extra.GetStream().ReadAsync(new byte[1]).AsTask().WaitAsync(TimeSpan.FromSeconds(2)));
                }
            }
            finally
            {
                foreach (var client in silent) client.Dispose();
            }

            await Task.Delay(800); // the handshakes timed out and gave their permits back
            using var probe = new TcpClient();
            await probe.ConnectAsync(lena.Endpoint);
            var header = new byte[2];
            await probe.GetStream().ReadExactlyAsync(header).AsTask().WaitAsync(TimeSpan.FromSeconds(2));
            Assert.InRange((header[0] << 8) | header[1], 32, 512); // a new handshake was let in and sent its key
        }
    }

    [Fact]
    public void A_restarted_device_replaces_its_old_entry_but_namesakes_elsewhere_stay()
    {
        var peers = new ConcurrentDictionary<Guid, NearbyPeer>();
        var old = new NearbyPeer(Guid.NewGuid(), "Lena", new IPEndPoint(IPAddress.Parse("192.168.1.20"), 4000), DateTime.UtcNow);
        var namesake = new NearbyPeer(Guid.NewGuid(), "Lena", new IPEndPoint(IPAddress.Parse("192.168.1.21"), 4000), DateTime.UtcNow);
        var other = new NearbyPeer(Guid.NewGuid(), "Noah", new IPEndPoint(IPAddress.Parse("192.168.1.20"), 4001), DateTime.UtcNow);
        var restarted = old with { Id = Guid.NewGuid(), Endpoint = new IPEndPoint(old.Endpoint.Address, 4100) };
        foreach (var p in new[] { old, namesake, other, restarted }) peers[p.Id] = p;

        NearbyService.RemoveRestartedDuplicates(peers, restarted);

        Assert.False(peers.ContainsKey(old.Id));
        Assert.True(peers.ContainsKey(namesake.Id));
        Assert.True(peers.ContainsKey(other.Id));
        Assert.True(peers.ContainsKey(restarted.Id));
    }
}
