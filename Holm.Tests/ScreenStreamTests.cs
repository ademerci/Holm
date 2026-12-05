using System;
using System.Security.Cryptography;
using System.Threading;
using System.Threading.Tasks;
using WinNotch.Sharing;

namespace WinNotch.Tests;

public class ScreenStreamTests
{
    [Fact]
    public void ReconnectSecret_is_deterministic_32_bytes_and_unique_per_attempt_and_secret()
    {
        byte[] a = ShareCode.NewSecret();
        byte[] b = ShareCode.NewSecret();

        byte[] a1 = StreamProtocol.ReconnectSecret(a, 1);
        byte[] a1Again = StreamProtocol.ReconnectSecret(a, 1);
        byte[] a2 = StreamProtocol.ReconnectSecret(a, 2);
        byte[] b1 = StreamProtocol.ReconnectSecret(b, 1);

        Assert.Equal(32, a1.Length);
        Assert.Equal(a1, a1Again);
        Assert.NotEqual(a1, a2);
        Assert.NotEqual(a1, b1);
        Assert.NotEqual(a, a1);
    }

    [Fact]
    public async Task Closing_viewer_sends_End_and_reports_clean_drop()
    {
        var (hostChannel, viewerChannel) = await Net.ChannelPairAsync();
        await using var host = new StreamHost();
        var dropped = new TaskCompletionSource<(string Key, string Name, bool CleanEnd)>(TaskCreationOptions.RunContinuationsAsynchronously);
        host.ViewerDropped += (key, name, cleanEnd) => dropped.TrySetResult((key, name, cleanEnd));

        using var stopViewer = new CancellationTokenSource();
        var watch = Task.Run(() => StreamProtocol.WatchAsync(viewerChannel, _ => { }, stopViewer.Token));
        var (watching, paced) = await StreamProtocol.AnswerAsync(hostChannel, Net.Timeout());
        Assert.True(watching);
        Assert.True(paced);

        host.Add("friend-1", "Lena", hostChannel, paced);
        await Task.Delay(100);

        stopViewer.Cancel();
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => watch.WaitAsync(TimeSpan.FromSeconds(5)));

        var drop = await dropped.Task.WaitAsync(TimeSpan.FromSeconds(5));
        Assert.Equal(("friend-1", "Lena", true), drop);
    }

    [Fact]
    public async Task Unexpected_drop_reports_unclean_ViewerDropped_for_reconnect()
    {
        var (hostChannel, viewerChannel) = await Net.ChannelPairAsync();
        await using var host = new StreamHost();
        var dropped = new TaskCompletionSource<(string Key, string Name, bool CleanEnd)>(TaskCreationOptions.RunContinuationsAsynchronously);
        host.ViewerDropped += (key, name, cleanEnd) => dropped.TrySetResult((key, name, cleanEnd));

        await viewerChannel.SendAsync(new[] { StreamProtocol.Watch, StreamProtocol.Receipts }, Net.Timeout());
        var (watching, paced) = await StreamProtocol.AnswerAsync(hostChannel, Net.Timeout());
        Assert.True(watching);
        Assert.True(paced);

        host.Add("friend-2", "Noah", hostChannel, paced);
        await Task.Delay(100);

        // Drop connection without sending StreamProtocol.End
        await viewerChannel.DisposeAsync();

        var drop = await dropped.Task.WaitAsync(TimeSpan.FromSeconds(5));
        Assert.Equal(("friend-2", "Noah", false), drop);
    }

    [Fact]
    public async Task Host_dispose_ends_stream_cleanly_without_triggering_ViewerDropped()
    {
        var (hostChannel, viewerChannel) = await Net.ChannelPairAsync();
        var host = new StreamHost();
        int dropEvents = 0;
        host.ViewerDropped += (_, _, _) => Interlocked.Increment(ref dropEvents);

        var watch = Task.Run(() => StreamProtocol.WatchAsync(viewerChannel, _ => { }, Net.Timeout()));
        var (watching, paced) = await StreamProtocol.AnswerAsync(hostChannel, Net.Timeout());
        Assert.True(watching);
        host.Add("friend-3", "Mia", hostChannel, paced);
        await Task.Delay(100);

        await host.DisposeAsync();
        bool endedCleanly = await watch.WaitAsync(TimeSpan.FromSeconds(5));

        Assert.True(endedCleanly);
        Assert.Equal(0, dropEvents);
    }
}
