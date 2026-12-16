#![cfg(target_os = "windows")]

//! Video call camera, microphone, and speaker adapter (`WindowsCallMediaPlatform.cs`).

use holm_platform::{
    BoxFuture, CallDevice, CallMediaPlatform, CallSamples, CameraCapture, MicrophoneCapture,
    SpeakerOutput,
};

use crate::win32::call_audio::{WindowsCallMicrophone, WindowsCallSpeaker};
use crate::win32::call_camera::WindowsCallCamera;

#[derive(Debug, Default)]
pub struct WindowsCallMediaPlatform;

impl WindowsCallMediaPlatform {
    pub fn new() -> Self {
        Self
    }
}

impl CallMediaPlatform for WindowsCallMediaPlatform {
    fn is_supported(&self) -> bool {
        true
    }

    fn open_camera_async(
        &self,
        max_width: i32,
        max_height: i32,
    ) -> BoxFuture<'_, CallDevice<Box<dyn CameraCapture>>> {
        WindowsCallCamera::open_async(max_width, max_height)
    }

    fn open_microphone_async(
        &self,
        sample_rate: i32,
        samples: CallSamples,
    ) -> BoxFuture<'_, CallDevice<Box<dyn MicrophoneCapture>>> {
        WindowsCallMicrophone::open_async(sample_rate, samples)
    }

    fn open_speaker_async(
        &self,
        sample_rate: i32,
    ) -> BoxFuture<'_, CallDevice<Box<dyn SpeakerOutput>>> {
        WindowsCallSpeaker::open_async(sample_rate)
    }
}
