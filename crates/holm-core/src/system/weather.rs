use std::collections::HashSet;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

use crate::bounded_io::BoundedIo;
use crate::ensure_rustls_provider;
use crate::security::SafeDnsResolver;
use crate::web_search::uri_escape_data_string;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherKind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunder,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherPlace {
    pub name: String,
    pub label: String,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherNow {
    pub temperature: f64,
    pub code: i32,
    pub is_day: bool,
    pub rain_in_minutes: Option<i32>,
    pub rain_mm: f64,
}

impl WeatherNow {
    pub fn kind(&self) -> WeatherKind {
        Weather::kind_of(self.code)
    }

    pub fn summary(&self) -> &'static str {
        Weather::describe(self.code, self.is_day)
    }

    pub fn degrees(&self) -> String {
        Weather::degrees(self.temperature)
    }

    pub fn rain_note(&self) -> Option<String> {
        match self.rain_in_minutes {
            None => None,
            Some(m) if m <= 0 => Some(format!(
                "Rain now · {} in the next hour",
                Weather::mm(self.rain_mm)
            )),
            Some(m) => Some(format!("Rain in {m} min · {}", Weather::mm(self.rain_mm))),
        }
    }
}

/// Weather client and Open-Meteo parsers.
pub struct Weather;

impl Weather {
    pub const EVERY: SignedDuration = SignedDuration::from_mins(30);
    pub const USER_AGENT: &'static str = "Holm (+https://github.com/ademerci/Holm)";
    const MAX_RESPONSE_BYTES: usize = 512 * 1024;

    fn client() -> reqwest::Client {
        ensure_rustls_provider();
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(120))
            .dns_resolver(Arc::new(SafeDnsResolver::with_loopback_allowed(false)))
            .user_agent(Self::USER_AGENT)
            .build()
            .expect("reqwest weather client")
    }

    async fn get_bounded_async(url: String) -> io::Result<String> {
        let response = Self::client()
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(io::Error::other)?;
        BoundedIo::read_response_string_async(response, Self::MAX_RESPONSE_BYTES).await
    }

    pub fn geocode_url(name: &str) -> String {
        Self::geocode_url_with_count(name, 1)
    }

    pub fn geocode_url_with_count(name: &str, count: i32) -> String {
        let clamped = count.clamp(1, 10);
        format!(
            "https://geocoding-api.open-meteo.com/v1/search?count={clamped}&language=en&format=json&name={}",
            uri_escape_data_string(name.trim())
        )
    }

    pub fn forecast_url(latitude: f64, longitude: f64) -> String {
        format!(
            "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,weather_code,is_day&minutely_15=precipitation&forecast_minutely_15=6&timezone=GMT",
            format_coord(latitude),
            format_coord(longitude),
        )
    }

    pub async fn find_async(name: &str) -> io::Result<Option<WeatherPlace>> {
        let body = Self::get_bounded_async(Self::geocode_url(name)).await?;
        Ok(Self::parse_place(&body))
    }

    pub async fn suggest_async(name: &str, count: i32) -> io::Result<Vec<WeatherPlace>> {
        let body = Self::get_bounded_async(Self::geocode_url_with_count(name, count)).await?;
        Ok(Self::parse_places(&body))
    }

    pub async fn now_async(
        latitude: f64,
        longitude: f64,
    ) -> io::Result<Option<WeatherNow>> {
        let body = Self::get_bounded_async(Self::forecast_url(latitude, longitude)).await?;
        Ok(Self::parse_forecast(&body, Timestamp::now()))
    }

    pub fn parse_place(json: &str) -> Option<WeatherPlace> {
        Self::parse_places(json).into_iter().next()
    }

    /// All distinct matches of a geocoding answer, in Open-Meteo's relevance order.
    pub fn parse_places(json: &str) -> Vec<WeatherPlace> {
        let Ok(doc) = serde_json::from_str::<Value>(json) else {
            return Vec::new();
        };
        let Some(results) = doc.get("results").and_then(|v| v.as_array()) else {
            return Vec::new();
        };
        let mut list = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for item in results {
            let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            let Some(latitude) = item.get("latitude").and_then(|v| v.as_f64()) else {
                continue;
            };
            let Some(longitude) = item.get("longitude").and_then(|v| v.as_f64()) else {
                continue;
            };
            let mut label = name.to_string();
            for part in ["admin1", "country"] {
                if let Some(text) = item.get(part).and_then(|v| v.as_str())
                    && !text.is_empty()
                    && text != name
                    && !label.ends_with(text)
                {
                    label.push_str(", ");
                    label.push_str(text);
                }
            }
            if !seen.insert(label.to_lowercase()) {
                continue;
            }
            list.push(WeatherPlace {
                name: name.to_string(),
                label,
                latitude,
                longitude,
            });
        }
        list
    }

    pub fn parse_forecast(json: &str, now_utc: Timestamp) -> Option<WeatherNow> {
        let doc: Value = serde_json::from_str(json).ok()?;
        let current = doc.get("current")?;
        let temperature = current.get("temperature_2m")?.as_f64()?;
        let code = current.get("weather_code")?.as_i64()? as i32;
        let is_day = match current.get("is_day") {
            Some(v) => v.as_i64().unwrap_or(1) == 1,
            None => true,
        };

        let mut rain_in_minutes: Option<i32> = None;
        let mut rain_mm = 0.0;
        if let Some(quarters) = doc.get("minutely_15")
            && let (Some(times), Some(amounts)) = (
                quarters.get("time").and_then(|v| v.as_array()),
                quarters.get("precipitation").and_then(|v| v.as_array()),
            )
        {
            for (time_val, amt_val) in times.iter().zip(amounts.iter()) {
                let Some(mm) = amt_val.as_f64() else {
                    continue;
                };
                let Some(time_str) = time_val.as_str() else {
                    continue;
                };
                let Some(start) = parse_gmt_iso(time_str) else {
                    continue;
                };
                if start + SignedDuration::from_mins(15) <= now_utc
                    || start >= now_utc + SignedDuration::from_hours(1)
                {
                    continue;
                }
                if mm < 0.1 {
                    continue;
                }
                rain_mm += mm;
                if rain_in_minutes.is_none() {
                    let mins = (now_utc.duration_until(start).as_secs_f64() / 60.0).round() as i32;
                    rain_in_minutes = Some(mins.max(0));
                }
            }
        }

        Some(WeatherNow {
            temperature,
            code,
            is_day,
            rain_in_minutes,
            rain_mm,
        })
    }

    pub fn kind_of(code: i32) -> WeatherKind {
        match code {
            0 => WeatherKind::Clear,
            1 | 2 => WeatherKind::PartlyCloudy,
            3 => WeatherKind::Cloudy,
            45 | 48 => WeatherKind::Fog,
            51..=57 => WeatherKind::Drizzle,
            61..=67 | 80..=82 => WeatherKind::Rain,
            71..=77 | 85 | 86 => WeatherKind::Snow,
            95..=99 => WeatherKind::Thunder,
            _ => WeatherKind::Cloudy,
        }
    }

    pub fn describe(code: i32, day: bool) -> &'static str {
        match code {
            0 => {
                if day {
                    "Sunny"
                } else {
                    "Clear"
                }
            }
            1 => {
                if day {
                    "Mostly sunny"
                } else {
                    "Mostly clear"
                }
            }
            2 => "Partly cloudy",
            3 => "Cloudy",
            45 | 48 => "Fog",
            51..=57 => "Drizzle",
            61 | 80 => "Light rain",
            63 | 81 => "Rain",
            65 | 82 => "Heavy rain",
            66 | 67 => "Freezing rain",
            71 | 85 => "Light snow",
            73 | 75 | 77 | 86 => "Snow",
            95..=99 => "Thunderstorm",
            _ => "Cloudy",
        }
    }

    /// `"12°"`, `"-3°"`, `"0°"` (never `"-0°"`).
    pub fn degrees(celsius: f64) -> String {
        let rounded = celsius.round() as i32;
        format!("{}°", if rounded == 0 { 0 } else { rounded })
    }

    pub fn mm(v: f64) -> String {
        if v < 10.0 {
            let rounded = (v * 10.0).round() / 10.0;
            if (rounded.fract()).abs() < 1e-9 {
                format!("{:.0} mm", rounded)
            } else {
                format!("{rounded:.1} mm")
            }
        } else {
            format!("{:.0} mm", v.round())
        }
    }

    pub fn due(last_utc: Option<Timestamp>, now_utc: Timestamp) -> bool {
        match last_utc {
            None => true,
            Some(last) => last.duration_until(now_utc) >= Self::EVERY || now_utc < last,
        }
    }
}

fn format_coord(value: f64) -> String {
    let rounded = (value * 10000.0).round() / 10000.0;
    let mut s = format!("{rounded:.4}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { "0".to_string() } else { s }
}

fn parse_gmt_iso(text: &str) -> Option<Timestamp> {
    if let Ok(ts) = text.parse::<Timestamp>() {
        return Some(ts);
    }
    let dt: jiff::civil::DateTime = text.parse().ok()?;
    dt.to_zoned(TimeZone::UTC).ok().map(|z| z.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_builders_and_place_parsing() {
        assert_eq!(
            Weather::geocode_url("  Zurich "),
            "https://geocoding-api.open-meteo.com/v1/search?count=1&language=en&format=json&name=Zurich"
        );
        assert_eq!(
            Weather::forecast_url(47.3769, 8.5),
            "https://api.open-meteo.com/v1/forecast?latitude=47.3769&longitude=8.5&current=temperature_2m,weather_code,is_day&minutely_15=precipitation&forecast_minutely_15=6&timezone=GMT"
        );

        let place_json = r#"{"results":[{"name":"Zurich","admin1":"Zurich","country":"Switzerland","latitude":47.3769,"longitude":8.5417}]}"#;
        let p = Weather::parse_place(place_json).unwrap();
        assert_eq!(p.name, "Zurich");
        assert_eq!(p.label, "Zurich, Switzerland");

        let place_json2 = r#"{"results":[{"name":"Bern","admin1":"Bern","country":"Switzerland","latitude":46.948,"longitude":7.447}]}"#;
        assert_eq!(Weather::parse_place(place_json2).unwrap().label, "Bern, Switzerland");

        let place_json3 = r#"{"results":[{"name":"Zug","admin1":"Canton of Zug","country":"Switzerland","latitude":47.17,"longitude":8.51}]}"#;
        assert_eq!(
            Weather::parse_place(place_json3).unwrap().label,
            "Zug, Canton of Zug, Switzerland"
        );

        assert!(Weather::parse_place(r#"{"generationtime_ms":0.1}"#).is_none());
    }

    #[test]
    fn forecast_parsing_rain_window_and_codes() {
        let now: Timestamp = "2026-10-27T12:00:00Z".parse().unwrap();
        let json = r#"{
            "current":{"temperature_2m":12.4,"weather_code":61,"is_day":1},
            "minutely_15":{
                "time":["2026-10-27T12:00","2026-10-27T12:15","2026-10-27T12:30"],
                "precipitation":[0.0,0.5,0.7]
            }
        }"#;
        let w = Weather::parse_forecast(json, now).unwrap();
        assert_eq!(w.kind(), WeatherKind::Rain);
        assert_eq!(w.summary(), "Light rain");
        assert_eq!(w.degrees(), "12°");
        assert_eq!(w.rain_in_minutes, Some(15));
        assert_eq!(w.rain_note().as_deref(), Some("Rain in 15 min · 1.2 mm"));

        let no_minutely = r#"{"current":{"temperature_2m":-0.4,"weather_code":0,"is_day":0}}"#;
        let w2 = Weather::parse_forecast(no_minutely, now).unwrap();
        assert_eq!(w2.degrees(), "0°");
        assert_eq!(w2.summary(), "Clear");
        assert_eq!(w2.rain_in_minutes, None);
        assert_eq!(w2.rain_note(), None);

        assert_eq!(Weather::degrees(-0.4), "0°");
        assert!(Weather::due(None, now));
        assert!(!Weather::due(Some(now - SignedDuration::from_mins(29)), now));
        assert!(Weather::due(Some(now - SignedDuration::from_mins(30)), now));
        assert!(Weather::due(Some(now + SignedDuration::from_mins(1)), now));
    }

    #[test]
    fn parse_places_returns_distinct_suggestions_and_clamps_count() {
        let json = r#"{
          "results": [
            { "name": "Bern", "admin1": "Bern", "country": "Switzerland", "latitude": 46.948, "longitude": 7.447 },
            { "name": "Bern", "admin1": "Bern", "country": "Switzerland", "latitude": 46.949, "longitude": 7.448 },
            { "name": "Bern", "admin1": "Kansas", "country": "United States", "latitude": 39.962, "longitude": -95.972 },
            { "name": "Bernau", "admin1": "Brandenburg", "country": "Germany", "latitude": 52.679, "longitude": 13.587 }
          ]
        }"#;
        let places = Weather::parse_places(json);
        assert_eq!(places.len(), 3);
        assert_eq!(places[0].label, "Bern, Switzerland");
        assert_eq!(places[1].label, "Bern, Kansas, United States");
        assert_eq!(places[2].label, "Bernau, Brandenburg, Germany");

        assert!(Weather::geocode_url("Zurich").contains("count=1&"));
        assert!(Weather::geocode_url_with_count("Zurich", 5).contains("count=5&"));
        assert!(Weather::geocode_url_with_count("Zurich", 99).contains("count=10&"));
        assert!(Weather::geocode_url_with_count("Zurich", 0).contains("count=1&"));
    }
}
