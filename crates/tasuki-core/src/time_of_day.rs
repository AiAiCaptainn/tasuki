//! Times of day as `HH:MM` text in configuration files.

use chrono::NaiveTime;
use serde::{Deserialize, Deserializer, Serializer};

/// Parses `HH:MM` (24-hour), for example `09:30` or `9:30`.
pub fn parse_hhmm(text: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(text.trim(), "%H:%M").ok()
}

/// A time of day from hours and minutes, for built-in defaults. Out-of-range
/// values give midnight; callers only pass constants.
pub(crate) fn hm(hour: u32, minute: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(hour, minute, 0).unwrap_or(NaiveTime::MIN)
}

/// Serde adapter: `#[serde(with = "crate::time_of_day")]`.
pub(crate) fn serialize<S: Serializer>(time: &NaiveTime, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&time.format("%H:%M").to_string())
}

/// Serde adapter: `#[serde(with = "crate::time_of_day")]`.
pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<NaiveTime, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_hhmm(&text).ok_or_else(|| {
        serde::de::Error::custom(format!(
            "invalid time \"{text}\": expected HH:MM, for example 09:30"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hours_and_minutes() {
        assert_eq!(parse_hhmm("09:30"), Some(hm(9, 30)));
        assert_eq!(parse_hhmm(" 9:30 "), Some(hm(9, 30)));
        assert_eq!(parse_hhmm("23:59"), Some(hm(23, 59)));
        assert_eq!(parse_hhmm("00:00"), Some(hm(0, 0)));
    }

    #[test]
    fn rejects_bad_times() {
        for bad in ["24:00", "12:60", "noon", "", "9", "09:30:00"] {
            assert_eq!(parse_hhmm(bad), None, "{bad:?}");
        }
    }
}
