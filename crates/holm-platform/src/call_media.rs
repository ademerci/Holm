use std::future::ready;
use std::sync::Arc;

use crate::BoxFuture;

/// Sound samples handed over from the microphone during a call (16-bit mono PCM).
pub type CallSamples = Arc<dyn Fn(&[i16]) + Send + Sync>;

/// Why a call device couldn't be opened (`ICallMediaPlatform.cs`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CallDeviceProblem {
    #[default]
    None,
    /// There is no such device.
    Missing,
    /// The system's privacy settings (or permissions) don't let Holm use it.
    Blocked,
    /// Another app holds it.
    InUse,
    /// Anything else.
    Failed,
}

/// A call device that opened, or why it didn't (`CallDevice<T>`).
#[derive(Debug)]
pub struct CallDevice<T> {
    pub device: Option<T>,
    pub problem: CallDeviceProblem,
}

impl<T> CallDevice<T> {
    pub fn ok(device: T) -> Self {
        Self {
            device: Some(device),
            problem: CallDeviceProblem::None,
        }
    }

    pub fn fail(problem: CallDeviceProblem) -> Self {
        Self {
            device: None,
            problem,
        }
    }

    pub fn is_ok(&self) -> bool {
        self.device.is_some() && self.problem == CallDeviceProblem::None
    }
}

/// A camera's picture: `bgra` holds `width` × `height` pixels, four bytes each, rows without gaps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraFrame {
    pub width: i32,
    pub height: i32,
    pub bgra: Vec<u8>,
}

/// Open camera capture handle for a video call (`ICameraCapture`).
/// Dropping the value closes the camera.
pub trait CameraCapture: Send + Sync {
    /// The next picture, waiting at most `timeout_ms`; `None` when none came (or the camera was taken away).
    fn next(&self, timeout_ms: i32) -> Option<CameraFrame>;
}

/// An open microphone; its sound goes to the handler it was opened with until dropped (`IMicrophoneCapture`).
pub trait MicrophoneCapture: Send + Sync {}

/// An open speaker/headphone playback handle for a video call (`ISpeakerOutput`).
pub trait SpeakerOutput: Send + Sync {
    /// Plays these samples after what waits already (any thread). What doesn't fit the device's buffer is left out.
    fn write(&self, samples: &[i16]);

    /// How much sound waits to be played, in milliseconds.
    fn buffered_ms(&self) -> i32;
}

/// The camera, the microphone and the speakers for a video call with a friend (`ICallMediaPlatform`).
/// Nothing is opened until a call starts and everything is closed when it ends; sound is 16-bit mono at the rate asked for.
pub trait CallMediaPlatform: Send + Sync {
    /// Whether this system can make calls at all (sound both ways). `false` hides the call button.
    fn is_supported(&self) -> bool;

    /// Opens the camera, at most about `max_width` by `max_height`.
    fn open_camera_async(
        &self,
        max_width: i32,
        max_height: i32,
    ) -> BoxFuture<'_, CallDevice<Box<dyn CameraCapture>>>;

    /// Opens the microphone. `samples` gets its sound as it comes on a backend thread; the handler must return quickly.
    fn open_microphone_async(
        &self,
        sample_rate: i32,
        samples: CallSamples,
    ) -> BoxFuture<'_, CallDevice<Box<dyn MicrophoneCapture>>>;

    /// Opens the speakers (or headphones) calls go to.
    fn open_speaker_async(
        &self,
        sample_rate: i32,
    ) -> BoxFuture<'_, CallDevice<Box<dyn SpeakerOutput>>>;
}

/// Fallback when no call media backend is present (`NoCallMediaPlatform`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoCallMediaPlatform;

impl CallMediaPlatform for NoCallMediaPlatform {
    fn is_supported(&self) -> bool {
        false
    }

    fn open_camera_async(
        &self,
        _max_width: i32,
        _max_height: i32,
    ) -> BoxFuture<'_, CallDevice<Box<dyn CameraCapture>>> {
        Box::pin(ready(CallDevice::fail(CallDeviceProblem::Missing)))
    }

    fn open_microphone_async(
        &self,
        _sample_rate: i32,
        _samples: CallSamples,
    ) -> BoxFuture<'_, CallDevice<Box<dyn MicrophoneCapture>>> {
        Box::pin(ready(CallDevice::fail(CallDeviceProblem::Missing)))
    }

    fn open_speaker_async(
        &self,
        _sample_rate: i32,
    ) -> BoxFuture<'_, CallDevice<Box<dyn SpeakerOutput>>> {
        Box::pin(ready(CallDevice::fail(CallDeviceProblem::Missing)))
    }
}
