//! The date and time shown at the right end of the bar (plan.md 6.1).

use crate::english::{MONTHS_LONG, WEEKDAYS_LONG, ordinal};
use chrono::{Datelike, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

/// 12- or 24-hour clock.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClockStyle {
    /// `05:56 pm`
    #[default]
    #[serde(rename = "12-hour")]
    TwelveHour,
    /// `17:56`
    #[serde(rename = "24-hour")]
    TwentyFourHour,
}

/// Formats the bar's date and time, for example
/// `Monday December 7th, 05:56 pm`.
///
/// Behaviour from: original MainView.UpdateTime (weekday, month, ordinal day,
/// `hh:mm` with leading zero, lower-case am/pm).
pub fn format_date_time(now: NaiveDateTime, style: ClockStyle) -> String {
    let weekday = WEEKDAYS_LONG[now.weekday().num_days_from_sunday() as usize];
    let month = MONTHS_LONG[now.month0() as usize];
    let day = ordinal(now.day());
    let time = match style {
        ClockStyle::TwelveHour => {
            let (pm, hour) = now.hour12();
            let suffix = if pm { "pm" } else { "am" };
            format!("{hour:02}:{:02} {suffix}", now.minute())
        }
        ClockStyle::TwentyFourHour => format!("{:02}:{:02}", now.hour(), now.minute()),
    };
    format!("{weekday} {month} {day}, {time}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(y: i32, m: u32, d: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .and_then(|date| date.and_hms_opt(hour, minute, 0))
            .unwrap()
    }

    #[test]
    fn twelve_hour_matches_the_original() {
        let style = ClockStyle::TwelveHour;
        assert_eq!(
            format_date_time(at(2026, 12, 7, 17, 56), style),
            "Monday December 7th, 05:56 pm"
        );
        assert_eq!(
            format_date_time(at(2026, 1, 1, 0, 5), style),
            "Thursday January 1st, 12:05 am"
        );
        assert_eq!(
            format_date_time(at(2026, 3, 22, 12, 0), style),
            "Sunday March 22nd, 12:00 pm"
        );
        assert_eq!(
            format_date_time(at(2026, 4, 13, 9, 7), style),
            "Monday April 13th, 09:07 am"
        );
    }

    #[test]
    fn twenty_four_hour() {
        let style = ClockStyle::TwentyFourHour;
        assert_eq!(
            format_date_time(at(2026, 12, 7, 17, 56), style),
            "Monday December 7th, 17:56"
        );
        assert_eq!(
            format_date_time(at(2026, 12, 31, 0, 0), style),
            "Thursday December 31st, 00:00"
        );
    }
}
