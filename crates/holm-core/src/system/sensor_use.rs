use jiff::Timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sensor {
    Microphone,
    Camera,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SensorUse {
    pub sensor: Sensor,
    pub name: String,
    pub key: String,
    pub since: Timestamp,
}

impl SensorUse {
    pub fn new(
        sensor: Sensor,
        name: impl Into<String>,
        key: impl Into<String>,
        since: Timestamp,
    ) -> Self {
        Self {
            sensor,
            name: name.into(),
            key: key.into(),
            since,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SensorEntry {
    pub name: String,
    pub non_packaged: bool,
    pub start: i64,
    pub stop: i64,
}

impl SensorEntry {
    pub fn new(name: impl Into<String>, non_packaged: bool, start: i64, stop: i64) -> Self {
        Self {
            name: name.into(),
            non_packaged,
            start,
            stop,
        }
    }
}
