//! Weather from Open-Meteo (`formats-neighbours.md` 6, `tools-outside.md` W4 to W6, TLB-001): the two addresses,
//! reading the answers, and the texts a forecast shows. No request is sent from here.

use holm_base::json::{self, Node, Value};
use holm_base::time::{ticks_of, ticks_to_wall};
use holm_base::url::escape;

/// A place of the search (6.1).
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub label: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// What a forecast shows (W5), worked out when it arrives.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub temp: f64,
    pub code: i32,
    pub is_day: bool,
    pub rain: Option<Rain>,
}

/// The rain of the next hour (6.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rain {
    /// Minutes to the first counting slot; 0 means now.
    pub minutes: i64,
    pub mm: f64,
}

/// The eight icon kinds (W6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunder,
}

/// The answer could not be used: a failure of the request (retry in 5 minutes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadAnswer;

/// 6.1: the place search, `count` clamped to 1..10.
pub fn search_url(text: &str, count: u32) -> String {
    format!(
        "https://geocoding-api.open-meteo.com/v1/search?count={}&language=en&format=json&name={}",
        count.clamp(1, 10),
        escape(text.trim())
    )
}

/// 6.2: the forecast for saved coordinates.
pub fn forecast_url(lat: f64, lon: f64) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&current=temperature_2m,weather_code,is_day&minutely_15=precipitation&forecast_minutely_15=6&timezone=GMT",
        round_text(lat, 4),
        round_text(lon, 4)
    )
}

/// 6.2: written with 15 significant digits, that decimal rounded half away from zero to `decimals`; trailing
/// zeros and point dropped; a negative value that rounds to zero is `-0`.
pub fn round_text(x: f64, decimals: usize) -> String {
    let sci = format!("{:.14e}", x.abs());
    let (mant, exp) = sci.split_once('e').expect("e");
    let exp: i64 = exp.parse().expect("exponent");
    let digits: String = mant.chars().filter(char::is_ascii_digit).collect();
    let (int, frac) = if exp >= 0 {
        let e = exp as usize + 1;
        let padded = format!("{digits:0<e$}");
        (padded[..e].to_owned(), padded[e..].to_owned())
    } else {
        (
            "0".to_owned(),
            format!("{}{digits}", "0".repeat((-exp - 1) as usize)),
        )
    };
    let frac = format!("{frac:0<w$}", w = decimals + 1);
    let mut kept: Vec<u8> = format!("{int}{}", &frac[..decimals])
        .bytes()
        .map(|b| b - b'0')
        .collect();
    if frac.as_bytes()[decimals] >= b'5' {
        let mut i = kept.len();
        loop {
            if i == 0 {
                kept.insert(0, 1);
                break;
            }
            i -= 1;
            if kept[i] == 9 {
                kept[i] = 0;
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    let text: String = kept.iter().map(|d| (d + b'0') as char).collect();
    let (ip, fp) = text.split_at(text.len() - decimals);
    let ip = ip.trim_start_matches('0');
    let ip = if ip.is_empty() { "0" } else { ip };
    let fp = fp.trim_end_matches('0');
    let body = if fp.is_empty() {
        ip.to_owned()
    } else {
        format!("{ip}.{fp}")
    };
    if x.is_sign_negative() {
        format!("-{body}")
    } else {
        body
    }
}

fn member<'a>(n: &'a Node, name: &str) -> Option<&'a Node> {
    match &n.value {
        Value::Object(m) => m
            .iter()
            .rev()
            .find(|(k, _)| k.as_deref() == Ok(name))
            .map(|(_, v)| v),
        _ => None,
    }
}

/// A finite number; infinity (`1e400`) is of the wrong kind (6.1).
fn number(n: &Node) -> Option<f64> {
    matches!(n.value, Value::Number)
        .then(|| n.raw.parse::<f64>().ok())
        .flatten()
        .filter(|v| v.is_finite())
}

fn whole_int(n: &Node) -> Option<i32> {
    (matches!(n.value, Value::Number) && !n.raw.contains(['.', 'e', 'E']))
        .then(|| n.raw.parse().ok())
        .flatten()
}

fn text_or_null(n: &Node) -> Result<Option<&str>, BadAnswer> {
    match &n.value {
        Value::Null => Ok(None),
        Value::Text(Ok(s)) => Ok(Some(s)),
        _ => Err(BadAnswer),
    }
}

fn parse_body(body: &[u8]) -> Result<Node, BadAnswer> {
    if body.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Err(BadAnswer);
    }
    let text = String::from_utf8_lossy(body);
    let root = json::parse(text.as_bytes(), json::Source::Network).map_err(|_| BadAnswer)?;
    if matches!(root.value, Value::Object(_)) {
        Ok(root)
    } else {
        Err(BadAnswer)
    }
}

/// 6.1: the answer of a place search.
pub fn read_places(body: &[u8]) -> Result<Vec<Place>, BadAnswer> {
    let root = parse_body(body)?;
    let Some(Node {
        value: Value::List(items),
        ..
    }) = member(&root, "results")
    else {
        return Ok(Vec::new());
    };
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for item in items {
        if !matches!(item.value, Value::Object(_)) {
            return Err(BadAnswer);
        }
        let (Some(name), Some(lat), Some(lon)) = (
            member(item, "name"),
            member(item, "latitude"),
            member(item, "longitude"),
        ) else {
            continue;
        };
        let name = text_or_null(name)?;
        let (Some(lat), Some(lon)) = (number(lat), number(lon)) else {
            return Err(BadAnswer);
        };
        let admin = member(item, "admin1")
            .map(text_or_null)
            .transpose()?
            .flatten();
        let country = member(item, "country")
            .map(text_or_null)
            .transpose()?
            .flatten();
        let Some(name) = name.filter(|n| !n.is_empty()) else {
            continue;
        };
        let mut label = name.to_owned();
        for part in [admin, country].into_iter().flatten() {
            if !part.is_empty() && part != name && !label.ends_with(part) {
                label.push_str(", ");
                label.push_str(part);
            }
        }
        let key = label.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(Place {
            label,
            latitude: lat,
            longitude: lon,
        });
    }
    Ok(out)
}

/// `YYYY-MM-DDTHH:MM` (optionally `:SS`) read as UTC, in milliseconds since 1970.
fn slot_time(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let t = s.get(r)?;
        t.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| t.parse().ok())
            .flatten()
    };
    if !(b.len() == 16 || b.len() == 19)
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
    {
        return None;
    }
    let sec = if b.len() == 19 {
        if b[16] != b':' {
            return None;
        }
        num(17..19)?
    } else {
        0
    };
    ticks_of(
        num(0..4)?,
        num(5..7)?,
        num(8..10)?,
        num(11..13)?,
        num(14..16)?,
        sec,
        0,
    )
    .map(ticks_to_wall)
}

/// 6.2: the answer of a forecast. `Ok(None)` is an answer without `current`: well formed, no reading.
pub fn read_forecast(body: &[u8], now_ms: i64) -> Result<Option<Reading>, BadAnswer> {
    let root = parse_body(body)?;
    let Some(cur) = member(&root, "current") else {
        return Ok(None);
    };
    if !matches!(cur.value, Value::Object(_)) {
        return Err(BadAnswer);
    }
    let temp = member(cur, "temperature_2m")
        .and_then(number)
        .ok_or(BadAnswer)?;
    let code = member(cur, "weather_code")
        .and_then(whole_int)
        .ok_or(BadAnswer)?;
    let is_day = match member(cur, "is_day") {
        None => true,
        Some(n) => whole_int(n).ok_or(BadAnswer)? == 1,
    };
    let mut rain = None;
    if let Some(m) = member(&root, "minutely_15") {
        if !matches!(m.value, Value::Object(_)) {
            return Err(BadAnswer);
        }
        if let (Some(t), Some(p)) = (member(m, "time"), member(m, "precipitation")) {
            let (Value::List(times), Value::List(amounts)) = (&t.value, &p.value) else {
                return Err(BadAnswer);
            };
            let mut sum = 0.0;
            let mut first: Option<i64> = None;
            for (time, amount) in times.iter().zip(amounts) {
                let Some(mm) = number(amount) else { continue };
                let start = match &time.value {
                    Value::Text(Ok(s)) => slot_time(s).ok_or(BadAnswer)?,
                    _ => return Err(BadAnswer),
                };
                if start + 15 * 60_000 > now_ms && start < now_ms + 60 * 60_000 && mm >= 0.1 {
                    sum += mm;
                    first.get_or_insert(start);
                }
            }
            rain = first.map(|start| {
                let m = (start - now_ms) as f64 / 60_000.0;
                Rain {
                    minutes: (m.round_ties_even() as i64).max(0),
                    mm: sum,
                }
            });
        }
    }
    Ok(Some(Reading {
        temp,
        code,
        is_day,
        rain,
    }))
}

/// Degrees (6.2): half away from zero, never `-0`.
pub fn degrees(t: f64) -> String {
    let s = round_text(t, 0);
    format!("{}°", if s == "-0" { "0" } else { &s })
}

/// Millimetres (6.2): one decimal below 10, none from 10.
pub fn millimetres(mm: f64) -> String {
    let s = round_text(mm, if mm < 10.0 { 1 } else { 0 });
    if s == "-0" { "0".into() } else { s }
}

/// The rain note of W5, in English (the catalogue translates it).
pub fn rain_note(r: Rain) -> String {
    if r.minutes == 0 {
        format!("Rain now · {} mm in the next hour", millimetres(r.mm))
    } else {
        format!("Rain in {} min · {} mm", r.minutes, millimetres(r.mm))
    }
}

/// The summary word of TLB-001.
pub fn summary(code: i32, is_day: bool) -> &'static str {
    match code {
        0 if is_day => "Sunny",
        0 => "Clear",
        1 if is_day => "Mostly sunny",
        1 => "Mostly clear",
        2 => "Partly cloudy",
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

/// The icon kind of TLB-001.
pub fn kind(code: i32) -> Kind {
    match code {
        0 => Kind::Clear,
        1 | 2 => Kind::PartlyCloudy,
        45 | 48 => Kind::Fog,
        51..=57 => Kind::Drizzle,
        61..=67 | 80..=82 => Kind::Rain,
        71..=77 | 85 | 86 => Kind::Snow,
        95..=99 => Kind::Thunder,
        _ => Kind::Cloudy,
    }
}

/// The city of a label: up to its first comma (W5).
pub fn city(label: &str) -> &str {
    label.split(',').next().unwrap_or(label)
}

/// How old a forecast may be and how often it is asked (W4, *Limits*), in milliseconds.
pub const TICK_MS: i64 = 30 * 60_000;
pub const RETRY_MS: i64 = 5 * 60_000;
pub const STALE_MS: i64 = 3 * 60 * 60_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn we1_to_we3_addresses() {
        assert_eq!(
            search_url(" São Paulo ", 5),
            "https://geocoding-api.open-meteo.com/v1/search?count=5&language=en&format=json&name=S%C3%A3o%20Paulo"
        );
        assert!(search_url("x", 0).contains("count=1&"));
        assert!(search_url("x", 99).contains("count=10&"));
        let f = forecast_url(47.376887, -8.541694);
        assert!(f.starts_with(
            "https://api.open-meteo.com/v1/forecast?latitude=47.3769&longitude=-8.5417&current="
        ));
        assert!(f.ends_with("&timezone=GMT"));
        assert!(forecast_url(47.4, 8.5).contains("latitude=47.4&longitude=8.5&"));
        assert_eq!(round_text(0.00015, 4), "0.0002");
        assert_eq!(round_text(-0.00001, 4), "-0");
        assert_eq!(round_text(99.99999, 4), "100");
        assert_eq!(round_text(-180.0, 4), "-180");
        assert_eq!(round_text(0.00005, 4), "0.0001");
    }

    #[test]
    fn we4_places() {
        let body = br#"{"results":[{"name":"Bern","latitude":46.94809,"longitude":7.44744,"admin1":"Bern","country":"Switzerland"},{"name":"Bern","latitude":38.0,"longitude":-99.0,"admin1":"Kansas","country":"United States"},{"name":"Bern","latitude":46.9,"longitude":7.4,"admin1":"Bern","country":"Switzerland"}]}"#;
        let p = read_places(body).unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!(
            p[0],
            Place {
                label: "Bern, Switzerland".into(),
                latitude: 46.94809,
                longitude: 7.44744
            }
        );
        assert_eq!(p[1].label, "Bern, Kansas, United States");
        assert_eq!(read_places(b"{}").unwrap(), vec![]);
        assert_eq!(read_places(b"[]"), Err(BadAnswer));
        assert_eq!(read_places(b"nope"), Err(BadAnswer));
        assert_eq!(read_places(br#"{"results":[1]}"#), Err(BadAnswer));
        assert_eq!(
            read_places(br#"{"results":[{"name":5,"latitude":1,"longitude":2}]}"#),
            Err(BadAnswer)
        );
        assert_eq!(
            read_places(br#"{"results":[{"name":"A","latitude":1e400,"longitude":2}]}"#),
            Err(BadAnswer)
        );
        assert_eq!(read_places(br#"{"results":[{"name":null,"latitude":1,"longitude":2},{"name":"B","latitude":1}]}"#).unwrap(), vec![]);
    }

    fn at(s: &str) -> i64 {
        slot_time(s).unwrap()
    }

    #[test]
    fn we5_forecast() {
        let body = br#"{"current":{"time":"2026-12-27T10:00","temperature_2m":18.4,"weather_code":61,"is_day":1},"minutely_15":{"time":["2026-12-27T09:45","2026-12-27T10:00","2026-12-27T10:15","2026-12-27T10:30","2026-12-27T10:45","2026-12-27T11:00"],"precipitation":[0.5,0.0,null,0.6,0.05,0.4]}}"#;
        let r = read_forecast(body, at("2026-12-27T10:05"))
            .unwrap()
            .unwrap();
        assert_eq!(degrees(r.temp), "18°");
        assert_eq!(summary(r.code, r.is_day), "Light rain");
        assert_eq!(kind(r.code), Kind::Rain);
        assert_eq!(rain_note(r.rain.unwrap()), "Rain in 25 min · 1 mm");
        assert_eq!(read_forecast(br#"{"hourly":{}}"#, 0), Ok(None));
        assert_eq!(
            read_forecast(br#"{"current":{"temperature_2m":1}}"#, 0),
            Err(BadAnswer)
        );
        assert_eq!(
            read_forecast(br#"{"current":{"temperature_2m":1,"weather_code":2.0}}"#, 0),
            Err(BadAnswer)
        );
        let no_day = read_forecast(br#"{"current":{"temperature_2m":1,"weather_code":0}}"#, 0)
            .unwrap()
            .unwrap();
        assert!(no_day.is_day && no_day.rain.is_none());
        assert_eq!(
            read_forecast(
                br#"{"current":{"temperature_2m":1,"weather_code":0,"is_day":true}}"#,
                0
            ),
            Err(BadAnswer)
        );
        assert_eq!(read_forecast(br#"{"current":{"temperature_2m":1,"weather_code":0},"minutely_15":{"time":[5],"precipitation":[1]}}"#, 0), Err(BadAnswer));
        let now_rain = br#"{"current":{"temperature_2m":1,"weather_code":0},"minutely_15":{"time":["2026-12-27T10:00"],"precipitation":[0.6]}}"#;
        let r = read_forecast(now_rain, at("2026-12-27T10:05"))
            .unwrap()
            .unwrap();
        assert_eq!(
            rain_note(r.rain.unwrap()),
            "Rain now · 0.6 mm in the next hour"
        );
    }

    #[test]
    fn we6_we7_numbers() {
        let d: Vec<String> = [-0.4, -0.5, 0.5, 2.5, 12.49]
            .iter()
            .map(|&t| degrees(t))
            .collect();
        assert_eq!(d, ["0°", "-1°", "1°", "3°", "12°"]);
        let m: Vec<String> = [0.1, 0.25, 9.96, 12.5]
            .iter()
            .map(|&t| millimetres(t))
            .collect();
        assert_eq!(m, ["0.1", "0.3", "10", "13"]);
        assert_eq!(round_text(2.675, 1), "2.7");
    }

    #[test]
    fn tlb001_words_and_icons() {
        assert_eq!(summary(0, false), "Clear");
        assert_eq!(summary(1, true), "Mostly sunny");
        assert_eq!(summary(42, true), "Cloudy");
        assert_eq!(kind(42), Kind::Cloudy);
        assert_eq!(kind(77), Kind::Snow);
        assert_eq!(kind(2), Kind::PartlyCloudy);
        assert_eq!(city("Bern, Kansas, United States"), "Bern");
    }
}
