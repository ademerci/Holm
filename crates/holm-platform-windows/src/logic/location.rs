//! Approximate location rounding (`WeatherLocation.cs`).

use holm_platform::ApproximateLocation;

pub fn approximate(latitude: f64, longitude: f64) -> Option<ApproximateLocation> {
    if !latitude.is_finite()
        || !longitude.is_finite()
        || latitude.abs() > 90.0
        || longitude.abs() > 180.0
    {
        return None;
    }
    Some(ApproximateLocation {
        label: "Approximate location".to_string(),
        latitude: round_tenth(latitude),
        longitude: round_tenth(longitude),
    })
}

fn round_tenth(v: f64) -> f64 {
    let r = (v * 10.0).round_ties_even() / 10.0;
    if r == 0.0 { 0.0 } else { r }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approximates_and_validates_coordinates() {
        let loc = approximate(47.3769, 8.5417).unwrap();
        assert_eq!(loc.label, "Approximate location");
        assert_eq!(loc.latitude, 47.4);
        assert_eq!(loc.longitude, 8.5);

        // -0.04 rounds to 0.0 (not negative zero)
        let zero = approximate(-0.04, -0.04).unwrap();
        assert!(zero.latitude == 0.0 && !zero.latitude.is_sign_negative());
        assert!(zero.longitude == 0.0 && !zero.longitude.is_sign_negative());

        // Exact boundaries accepted
        assert!(approximate(90.0, -180.0).is_some());
        assert!(approximate(-90.0, 180.0).is_some());

        // Out of range / non-finite rejected
        assert!(approximate(90.1, 0.0).is_none());
        assert!(approximate(0.0, -180.1).is_none());
        assert!(approximate(f64::NAN, 0.0).is_none());
        assert!(approximate(0.0, f64::INFINITY).is_none());
        assert!(approximate(f64::NEG_INFINITY, 0.0).is_none());
    }
}
