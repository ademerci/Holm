#![cfg(target_os = "windows")]

//! One-time approximate Windows location lookup (`WindowsLocationPlatform.cs`).

use holm_platform::{ApproximateLocation, BoxFuture, LocationPlatform};

use crate::win32::async_bridge::spawn_mta_future;
use crate::win32::weather_location;

#[derive(Debug, Default)]
pub struct WindowsLocationPlatform;

impl WindowsLocationPlatform {
    pub fn new() -> Self {
        Self
    }
}

impl LocationPlatform for WindowsLocationPlatform {
    fn is_supported(&self) -> bool {
        true
    }

    fn try_get_approximate_async(&self) -> BoxFuture<'_, Option<ApproximateLocation>> {
        spawn_mta_future(weather_location::try_get_approximate)
    }
}
