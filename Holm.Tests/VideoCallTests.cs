using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
using WinNotch.Sharing;

namespace WinNotch.Tests;

public class VideoCallTests
{
    [Fact]
    public void A_call_note_opens_with_its_secret()
    {
        using var noah = FriendIdentity.Create("Noah", null);
        using var lena = FriendIdentity.Create("Lena", null);
        byte[] secret = ShareCode.NewSecret();

        var note = FriendNotes.Open(lena, FriendNotes.Seal(noah, lena.AsFriend(), new FriendNote(FriendNoteKind.VideoCall, "Noah", 5, Secret: secret)), out string sender);

        Assert.Equal(FriendNoteKind.VideoCall, note!.Kind);
        Assert.Equal(secret, note.Secret);
        Assert.Equal(noah.PublicKey, sender);
    }

    [Fact]
    public void A_call_note_without_a_whole_secret_stays_unopened()
    {
        using var noah = FriendIdentity.Create("Noah", null);
        using var lena = FriendIdentity.Create("Lena", null);

        Assert.Null(FriendNotes.Open(lena, FriendNotes.SealKind(noah, lena.AsFriend(), "video-call", "Noah", 5), out _));
        Assert.Null(FriendNotes.Open(lena, FriendNotes.Seal(noah, lena.AsFriend(), new FriendNote(FriendNoteKind.VideoCall, "Noah", 5, Secret: new byte[5])), out _));
    }

    [Fact]
    public void Reconnect_secrets_are_per_attempt_and_differ_from_a_streams()
    {
        byte[] secret = ShareCode.NewSecret();

        Assert.Equal(32, CallProtocol.ReconnectSecret(secret, 1).Length);
        Assert.Equal(CallProtocol.ReconnectSecret(secret, 1), CallProtocol.ReconnectSecret(secret, 1));
        Assert.NotEqual(CallProtocol.ReconnectSecret(secret, 1), CallProtocol.ReconnectSecret(secret, 2));
        Assert.NotEqual(CallProtocol.ReconnectSecret(secret, 1), StreamProtocol.ReconnectSecret(secret, 1));
    }

    [Fact]
    public void Sound_messages_carry_the_samples_unchanged()
    {
        short[] samples = { 0, 1, -1, short.MaxValue, short.MinValue, 1234 };

        Assert.Equal(samples, CallProtocol.ReadAudio(CallProtocol.AudioMessage(samples)));
    }

    [Fact]
    public void Broken_or_oversized_sound_is_refused()
    {
        Assert.Null(CallProtocol.ReadAudio(new byte[] { CallProtocol.Audio, 1, 2, 3 }));   // half a sample
        Assert.Null(CallProtocol.ReadAudio(new byte[] { CallProtocol.Audio }));
        Assert.Null(CallProtocol.ReadAudio(new byte[] { CallProtocol.Video, 1, 2 }));
        var tooLong = new byte[1 + (CallProtocol.MaxAudioSamples + 1) * 2];
        tooLong[0] = CallProtocol.Audio;
        Assert.Null(CallProtocol.ReadAudio(tooLong));
        Assert.Throws<ArgumentException>(() => CallProtocol.AudioMessage(new short[CallProtocol.MaxAudioSamples + 1]));
    }

    [Theory]
    [InlineData(true, true)]
    [InlineData(true, false)]
    [InlineData(false, true)]
    [InlineData(false, false)]
    public void State_says_what_is_on(bool camera, bool microphone)
        => Assert.Equal((camera, microphone), CallProtocol.ReadState(CallProtocol.StateMessage(camera, microphone)));

    [Fact]
    public void Answers_are_read_as_sent()
    {
        Assert.Equal(CallProtocol.Answer.Accepted, CallProtocol.ReadAnswer(CallProtocol.AcceptMessage()));
        Assert.Equal(CallProtocol.Answer.Declined, CallProtocol.ReadAnswer(CallProtocol.DeclineMessage(CallProtocol.DeclinedByUser)));
        Assert.Equal(CallProtocol.Answer.Busy, CallProtocol.ReadAnswer(CallProtocol.DeclineMessage(CallProtocol.DeclinedBusy)));
        Assert.Equal(CallProtocol.Answer.NoAnswer, CallProtocol.ReadAnswer(CallProtocol.DeclineMessage(CallProtocol.DeclinedNoAnswer)));
        Assert.Equal(CallProtocol.Answer.HungUp, CallProtocol.ReadAnswer(new[] { CallProtocol.End }));
        Assert.Equal(CallProtocol.Answer.Declined, CallProtocol.ReadAnswer(new[] { CallProtocol.Decline }));
        Assert.Equal(CallProtocol.Answer.Declined, CallProtocol.ReadAnswer(ReadOnlySpan<byte>.Empty));
    }

    [Theory]
    [InlineData(1280, 720, 640, 360)]
    [InlineData(640, 480, 640, 480)]
    [InlineData(320, 240, 320, 240)]
    [InlineData(1920, 1440, 640, 480)]
    [InlineData(480, 640, 360, 480)]
    public void Pictures_fit_the_call_size_keeping_their_shape(int width, int height, int fitWidth, int fitHeight)
        => Assert.Equal((fitWidth, fitHeight), CallProtocol.FitVideo(width, height));

    [Fact]
    public void Quality_backs_off_on_a_slow_connection_and_stays_in_range()
    {
        Assert.Equal(CallProtocol.StartQuality - 10, CallProtocol.NextQuality(CallProtocol.StartQuality, 800));
        Assert.Equal(CallProtocol.StartQuality - 4, CallProtocol.NextQuality(CallProtocol.StartQuality, 300));
        Assert.Equal(CallProtocol.StartQuality + 2, CallProtocol.NextQuality(CallProtocol.StartQuality, 50));
        Assert.Equal(CallProtocol.StartQuality, CallProtocol.NextQuality(CallProtocol.StartQuality, 0));
        Assert.Equal(CallProtocol.MinQuality, CallProtocol.NextQuality(CallProtocol.MinQuality, 5000));
        Assert.Equal(CallProtocol.MaxQuality, CallProtocol.NextQuality(CallProtocol.MaxQuality, 10));
    }

    [Fact]
    public void The_chunker_hands_out_whole_pieces_in_order()
    {
        var chunker = new AudioChunker();
        var pieces = new List<short[]>();
        var input = Enumerable.Range(0, CallProtocol.ChunkSamples * 2 + 17).Select(i => (short)i).ToArray();

        chunker.Add(input.AsSpan(0, 100), piece => pieces.Add(piece.ToArray()));
        chunker.Add(input.AsSpan(100), piece => pieces.Add(piece.ToArray()));

        Assert.Equal(2, pieces.Count);
        Assert.Equal(input.Take(CallProtocol.ChunkSamples * 2), pieces.SelectMany(p => p));
    }

    [Fact]
    public void Playout_cushions_a_dry_speaker_and_drops_when_far_behind()
    {
        Assert.Equal((CallPlayout.CushionMs, false), CallPlayout.Plan(0, 40));
        Assert.Equal((0, false), CallPlayout.Plan(100, 40));
        Assert.Equal((0, true), CallPlayout.Plan(CallPlayout.MaxBufferedMs, 40));
        Assert.Equal(640, CallPlayout.Samples(40));
        Assert.Equal(40, CallPlayout.Milliseconds(640));
    }

    [Fact]
    public async Task Both_sides_get_sound_pictures_and_state_then_a_hang_up_ends_both()
    {
        var (caller, callee) = await Net.ChannelPairAsync();
        await using var _ = caller;
        await using var __ = callee;
        var a = new CallSession(caller);
        var b = new CallSession(callee);
        var sound = new TaskCompletionSource<short[]>(TaskCreationOptions.RunContinuationsAsynchronously);
        var picture = new TaskCompletionSource<byte[]>(TaskCreationOptions.RunContinuationsAsynchronously);
        var state = new TaskCompletionSource<(bool, bool)>(TaskCreationOptions.RunContinuationsAsynchronously);
        b.AudioReceived += s => sound.TrySetResult(s);
        a.VideoReceived += p => picture.TrySetResult(p);
        a.StateReceived += (c, m) => state.TrySetResult((c, m));
        using var stopA = new CancellationTokenSource();
        var runA = a.RunAsync(stopA.Token);
        var runB = b.RunAsync(Net.Timeout());

        short[] samples = Enumerable.Range(0, CallProtocol.ChunkSamples).Select(i => (short)(i * 7)).ToArray();
        a.SendAudio(samples);
        Assert.True(b.SendVideo(new byte[] { 0xFF, 0xD8, 1, 2, 3 }));
        Assert.False(b.SendVideo(new byte[] { 9 })); // one picture on the way at a time
        b.SendState(camera: false, microphone: true);

        Assert.Equal(samples, await sound.Task.WaitAsync(TimeSpan.FromSeconds(10)));
        Assert.Equal(new byte[] { 0xFF, 0xD8, 1, 2, 3 }, await picture.Task.WaitAsync(TimeSpan.FromSeconds(10)));
        Assert.Equal((false, true), await state.Task.WaitAsync(TimeSpan.FromSeconds(10)));
        // The receipt frees the next picture.
        await WaitUntilAsync(() => b.VideoReady);
        Assert.True(b.RoundTripMs > 0);

        stopA.Cancel();
        Assert.Equal(CallEnd.Local, await runA.WaitAsync(TimeSpan.FromSeconds(10)));
        Assert.Equal(CallEnd.HungUp, await runB.WaitAsync(TimeSpan.FromSeconds(10)));
    }

    [Fact]
    public async Task A_dropped_connection_ends_the_call_as_lost()
    {
        var (caller, callee) = await Net.ChannelPairAsync();
        await using var _ = caller;
        var run = new CallSession(caller).RunAsync(Net.Timeout());

        await callee.DisposeAsync();

        Assert.Equal(CallEnd.Lost, await run.WaitAsync(TimeSpan.FromSeconds(10)));
    }

    [Fact]
    public async Task The_receive_started_while_ringing_counts_as_the_first_message()
    {
        var (caller, callee) = await Net.ChannelPairAsync();
        await using var _ = caller;
        await using var __ = callee;
        var ringing = callee.ReceiveAsync(CancellationToken.None);
        await callee.SendAsync(CallProtocol.AcceptMessage(), Net.Timeout());
        Assert.Equal(CallProtocol.Answer.Accepted, await CallProtocol.WaitForAnswerAsync(caller, Net.Timeout()));

        var b = new CallSession(callee, ringing);
        var sound = new TaskCompletionSource<short[]>(TaskCreationOptions.RunContinuationsAsynchronously);
        b.AudioReceived += s => sound.TrySetResult(s);
        using var stop = new CancellationTokenSource();
        var runB = b.RunAsync(stop.Token);
        await caller.SendAsync(CallProtocol.AudioMessage(new short[] { 5, 6 }), Net.Timeout());

        Assert.Equal(new short[] { 5, 6 }, await sound.Task.WaitAsync(TimeSpan.FromSeconds(10)));
        stop.Cancel();
        Assert.Equal(CallEnd.Local, await runB.WaitAsync(TimeSpan.FromSeconds(10)));
    }

    [Fact]
    public async Task Sound_that_cannot_leave_in_time_is_dropped_not_piled_up()
    {
        var (caller, callee) = await Net.ChannelPairAsync();
        await using var _ = caller;
        await using var __ = callee;
        var session = new CallSession(caller); // not running: nothing leaves

        for (int i = 0; i < CallSession.MaxQueuedAudio + 5; i++) session.SendAudio(new short[] { (short)i });

        Assert.Equal(5, session.DroppedAudio);
    }

    static async Task WaitUntilAsync(Func<bool> condition)
    {
        var until = DateTime.UtcNow + TimeSpan.FromSeconds(10);
        while (!condition())
        {
            if (DateTime.UtcNow > until) throw new TimeoutException();
            await Task.Delay(20);
        }
    }
}
