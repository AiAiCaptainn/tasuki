//! Human-readable durations for "time left in this session".

use chrono::TimeDelta;

/// Formats a duration with at most two units, minutes being the smallest,
/// for example `1 hour, 20 minutes`. Seconds are dropped (rounded down).
///
/// Behaviour from: original DayProgressViewModel (Humanizer with precision 2
/// and minutes as the smallest unit; empty units are skipped).
pub fn humanize(duration: TimeDelta) -> String {
    let total_minutes = duration.num_minutes();
    if total_minutes < 1 {
        return "less than a minute".to_owned();
    }
    let units = [
        (total_minutes / (24 * 60), "day"),
        (total_minutes / 60 % 24, "hour"),
        (total_minutes % 60, "minute"),
    ];
    units
        .iter()
        .filter(|(count, _)| *count > 0)
        .take(2)
        .map(|(count, unit)| {
            if *count == 1 {
                format!("1 {unit}")
            } else {
                format!("{count} {unit}s")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::humanize;
    use chrono::TimeDelta;

    fn minutes(m: i64) -> TimeDelta {
        TimeDelta::minutes(m)
    }

    #[test]
    fn two_largest_non_empty_units() {
        assert_eq!(humanize(minutes(80)), "1 hour, 20 minutes");
        assert_eq!(humanize(minutes(140)), "2 hours, 20 minutes");
        assert_eq!(humanize(minutes(120)), "2 hours");
        assert_eq!(humanize(minutes(60)), "1 hour");
        assert_eq!(humanize(minutes(1)), "1 minute");
        assert_eq!(humanize(minutes(45)), "45 minutes");
        assert_eq!(humanize(minutes(24 * 60 + 5)), "1 day, 5 minutes");
        assert_eq!(
            humanize(minutes(2 * 24 * 60 + 3 * 60 + 4)),
            "2 days, 3 hours"
        );
    }

    #[test]
    fn seconds_are_dropped() {
        assert_eq!(humanize(TimeDelta::seconds(119)), "1 minute");
        assert_eq!(humanize(TimeDelta::seconds(59)), "less than a minute");
        assert_eq!(humanize(TimeDelta::zero()), "less than a minute");
        assert_eq!(humanize(TimeDelta::seconds(-30)), "less than a minute");
    }
}
