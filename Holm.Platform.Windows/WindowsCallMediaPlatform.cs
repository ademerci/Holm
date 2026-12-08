using System.Threading;
using System.Threading.Tasks;
using Holm.Platform;
using WinNotch;

namespace Holm.Platform.Windows;

/// <summary>Video calls on Windows: the camera through MediaCapture, the microphone and speakers through WASAPI (see <see cref="CallAudio"/>).</summary>
public sealed class WindowsCallMediaPlatform : ICallMediaPlatform
{
    public bool IsSupported => true;

    public Task<CallDevice<ICameraCapture>> OpenCameraAsync(int maxWidth, int maxHeight, CancellationToken ct)
        => CallCamera.OpenAsync(maxWidth, maxHeight, ct);

    public Task<CallDevice<IMicrophoneCapture>> OpenMicrophoneAsync(int sampleRate, CallSamples samples, CancellationToken ct)
        => CallMicrophone.OpenAsync(sampleRate, samples);

    public Task<CallDevice<ISpeakerOutput>> OpenSpeakerAsync(int sampleRate, CancellationToken ct)
        => CallSpeaker.OpenAsync(sampleRate);
}
