using System;
using System.Threading;
using System.Threading.Tasks;

namespace Holm.Platform;

/// <summary>
/// The camera, the microphone and the speakers for a video call with a friend. Nothing is opened until a call starts
/// and everything is closed when it ends; sound is 16-bit mono at the rate asked for. Where the system offers echo
/// cancellation for calls (Windows' communications mode, PulseAudio's and PipeWire's echo-cancel), the microphone asks
/// for it.
/// </summary>
public interface ICallMediaPlatform
{
    /// <summary>Whether this system can make calls at all (sound both ways). False hides the call button.</summary>
    bool IsSupported { get; }

    /// <summary>Opens the camera, at most about <paramref name="maxWidth"/> by <paramref name="maxHeight"/>.</summary>
    Task<CallDevice<ICameraCapture>> OpenCameraAsync(int maxWidth, int maxHeight, CancellationToken ct);

    /// <summary>
    /// Opens the microphone. <paramref name="samples"/> gets its sound as it comes, on a thread of the backend's; the span
    /// is only valid during the call and the handler must return quickly.
    /// </summary>
    Task<CallDevice<IMicrophoneCapture>> OpenMicrophoneAsync(int sampleRate, CallSamples samples, CancellationToken ct);

    /// <summary>Opens the speakers (or headphones) calls go to.</summary>
    Task<CallDevice<ISpeakerOutput>> OpenSpeakerAsync(int sampleRate, CancellationToken ct);
}

/// <summary>Sound from the microphone.</summary>
public delegate void CallSamples(ReadOnlySpan<short> samples);

/// <summary>Why a device couldn't be opened.</summary>
public enum CallDeviceProblem
{
    None,
    /// <summary>There is no such device.</summary>
    Missing,
    /// <summary>The system's privacy settings (or permissions) don't let Holm use it.</summary>
    Blocked,
    /// <summary>Another app holds it.</summary>
    InUse,
    /// <summary>Anything else.</summary>
    Failed,
}

/// <summary>A device that opened, or why it didn't.</summary>
public readonly record struct CallDevice<T>(T? Device, CallDeviceProblem Problem) where T : class, IDisposable
{
    public static CallDevice<T> Fail(CallDeviceProblem problem) => new(null, problem);
}

/// <summary>A camera's picture: <see cref="Bgra"/> holds <see cref="Width"/> × <see cref="Height"/> pixels, four bytes each, rows without gaps.</summary>
public sealed record CameraFrame(int Width, int Height, byte[] Bgra);

public interface ICameraCapture : IDisposable
{
    /// <summary>The next picture, waiting at most <paramref name="timeoutMs"/>; null when none came (or the camera was taken away).</summary>
    CameraFrame? Next(int timeoutMs);
}

/// <summary>An open microphone; its sound goes to the handler it was opened with until it is disposed.</summary>
public interface IMicrophoneCapture : IDisposable
{
}

public interface ISpeakerOutput : IDisposable
{
    /// <summary>Plays these samples after what waits already (any thread). What doesn't fit the device's buffer is left out.</summary>
    void Write(ReadOnlySpan<short> samples);

    /// <summary>How much sound waits to be played, in milliseconds.</summary>
    int BufferedMs { get; }
}

/// <summary>For systems without a backend yet: no calls.</summary>
public sealed class NoCallMediaPlatform : ICallMediaPlatform
{
    public bool IsSupported => false;

    public Task<CallDevice<ICameraCapture>> OpenCameraAsync(int maxWidth, int maxHeight, CancellationToken ct)
        => Task.FromResult(CallDevice<ICameraCapture>.Fail(CallDeviceProblem.Missing));

    public Task<CallDevice<IMicrophoneCapture>> OpenMicrophoneAsync(int sampleRate, CallSamples samples, CancellationToken ct)
        => Task.FromResult(CallDevice<IMicrophoneCapture>.Fail(CallDeviceProblem.Missing));

    public Task<CallDevice<ISpeakerOutput>> OpenSpeakerAsync(int sampleRate, CancellationToken ct)
        => Task.FromResult(CallDevice<ISpeakerOutput>.Fail(CallDeviceProblem.Missing));
}
