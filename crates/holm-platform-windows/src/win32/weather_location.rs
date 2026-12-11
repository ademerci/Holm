//! One-time approximate Windows geolocation (`WeatherLocation.cs`).

use holm_platform::ApproximateLocation;
use windows_core::Interface;

use crate::logic::location::approximate;
use crate::win32::async_bridge::ComGuard;
use crate::win32::winrt_abi::{Geolocator, IReference, TimeSpan, box_u32};

const TICKS_PER_SEC: i64 = 10_000_000;

/// Reads cached/coarse Windows location (10 km accuracy, 24 h max age, 10 s timeout)
/// and rounds coordinates to 0.1 degree before returning.
pub fn try_get_approximate() -> Option<ApproximateLocation> {
    let _com = ComGuard::enter_mta();
    let locator = Geolocator::new().ok()?;
    if let Ok(boxed) = box_u32(10_000)
        && let Ok(accuracy) = Interface::cast::<IReference<u32>>(&boxed)
    {
        let _ = locator.SetDesiredAccuracyInMeters(&accuracy);
    }
    let _ = locator.AllowFallbackToConsentlessPositions();

    let max_age = TimeSpan {
        Duration: 24 * 3600 * TICKS_PER_SEC,
    };
    let timeout = TimeSpan {
        Duration: 10 * TICKS_PER_SEC,
    };
    let pos = locator
        .GetGeopositionAsyncWithAgeAndTimeout(max_age, timeout)
        .ok()?
        .get()
        .ok()?;
    let coord = pos.Coordinate().ok()?;
    let point = coord.Point().ok()?;
    let basic = point.Position().ok()?;
    approximate(basic.Latitude, basic.Longitude)
}
