//! Rest, sleep and very-late windows (plan.md 6.3).

use crate::time_of_day::hm;
use chrono::NaiveTime;
use serde::{Deserialize, Serialize};

/// A daily time window from `start` (inclusive) to `end` (exclusive). It may
/// cross midnight (for example 22:00 to 08:00).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeWindow {
    #[serde(default = "enabled")]
    pub enabled: bool,
    #[serde(with = "crate::time_of_day")]
    pub start: NaiveTime,
    #[serde(with = "crate::time_of_day")]
    pub end: NaiveTime,
}

fn enabled() -> bool {
    true
}

impl TimeWindow {
    pub fn new(start: NaiveTime, end: NaiveTime) -> Self {
        Self {
            enabled: true,
            start,
            end,
        }
    }

    /// Whether `now` is inside the window. A disabled window, or one whose
    /// start equals its end, contains nothing.
    pub fn contains(&self, now: NaiveTime) -> bool {
        if !self.enabled || self.start == self.end {
            false
        } else if self.start < self.end {
            self.start <= now && now < self.end
        } else {
            now >= self.start || now < self.end
        }
    }
}

/// A time window with the text the bar shows during it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelledWindow {
    #[serde(flatten)]
    pub window: TimeWindow,
    pub label: String,
}

/// The configurable rest, sleep and very-late windows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DayPeriods {
    /// Rest: the label replaces the current task; chore lamps are hidden.
    pub rest: LabelledWindow,
    /// Sleep: the label replaces the session progress.
    pub sleep: LabelledWindow,
    /// Very late: the sleep label is shown, in yellow.
    pub very_late: TimeWindow,
}

impl Default for DayPeriods {
    /// Behaviour from: original MainView.UpdateTime (rest 22:00 to 08:00,
    /// sleep 23:45 to 06:00, very late 01:00 to 06:00). The original's rest
    /// label, "Off-Duty", was the human's own; the public default is neutral.
    fn default() -> Self {
        Self {
            rest: LabelledWindow {
                window: TimeWindow::new(hm(22, 0), hm(8, 0)),
                label: "Resting".to_owned(),
            },
            sleep: LabelledWindow {
                window: TimeWindow::new(hm(23, 45), hm(6, 0)),
                label: "Sleep time".to_owned(),
            },
            very_late: TimeWindow::new(hm(1, 0), hm(6, 0)),
        }
    }
}

/// What the bar should show for the day periods at a given time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayState<'a> {
    /// Shown instead of the current task, when resting.
    pub rest_label: Option<&'a str>,
    /// Shown instead of the session progress, when sleeping or very late.
    pub sleep_label: Option<&'a str>,
    /// Whether the sleep label is shown in red.
    pub very_late: bool,
}

impl DayPeriods {
    pub fn state(&self, now: NaiveTime) -> DayState<'_> {
        let very_late = self.very_late.contains(now);
        let sleeping = self.sleep.window.contains(now) || very_late;
        DayState {
            rest_label: self
                .rest
                .window
                .contains(now)
                .then_some(self.rest.label.as_str()),
            sleep_label: sleeping.then_some(self.sleep.label.as_str()),
            very_late,
        }
    }

    /// Disables any enabled window that is empty or has an empty label, and
    /// returns a message for each.
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut issues = Vec::new();
        for (name, labelled) in [("rest", &mut self.rest), ("sleep", &mut self.sleep)] {
            if labelled.window.enabled && labelled.label.trim().is_empty() {
                issues.push(format!("the {name} window has no label; it was turned off"));
                labelled.window.enabled = false;
            }
        }
        for (name, window) in [
            ("rest", &mut self.rest.window),
            ("sleep", &mut self.sleep.window),
            ("very late", &mut self.very_late),
        ] {
            if window.enabled && window.start == window.end {
                issues.push(format!(
                    "the {name} window starts and ends at the same time; it was turned off"
                ));
                window.enabled = false;
            }
        }
        issues
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_inside_one_day() {
        let w = TimeWindow::new(hm(9, 0), hm(17, 0));
        assert!(!w.contains(hm(8, 59)));
        assert!(w.contains(hm(9, 0)));
        assert!(w.contains(hm(16, 59)));
        assert!(!w.contains(hm(17, 0)));
    }

    #[test]
    fn windows_crossing_midnight() {
        let w = TimeWindow::new(hm(22, 0), hm(8, 0));
        assert!(w.contains(hm(22, 0)));
        assert!(w.contains(hm(23, 59)));
        assert!(w.contains(hm(0, 0)));
        assert!(w.contains(hm(7, 59)));
        assert!(!w.contains(hm(8, 0)));
        assert!(!w.contains(hm(21, 59)));
    }

    #[test]
    fn disabled_and_empty_windows_contain_nothing() {
        let mut w = TimeWindow::new(hm(22, 0), hm(8, 0));
        w.enabled = false;
        assert!(!w.contains(hm(23, 0)));
        assert!(!TimeWindow::new(hm(5, 0), hm(5, 0)).contains(hm(5, 0)));
    }

    #[test]
    fn default_states_through_the_night() {
        let periods = DayPeriods::default();

        let day = periods.state(hm(12, 0));
        assert_eq!(day.rest_label, None);
        assert_eq!(day.sleep_label, None);
        assert!(!day.very_late);

        let evening = periods.state(hm(22, 30));
        assert_eq!(evening.rest_label, Some("Resting"));
        assert_eq!(evening.sleep_label, None);

        let bedtime = periods.state(hm(23, 50));
        assert_eq!(bedtime.sleep_label, Some("Sleep time"));
        assert!(!bedtime.very_late);

        let late = periods.state(hm(2, 0));
        assert_eq!(late.rest_label, Some("Resting"));
        assert_eq!(late.sleep_label, Some("Sleep time"));
        assert!(late.very_late);

        let morning = periods.state(hm(7, 0));
        assert_eq!(morning.rest_label, Some("Resting"));
        assert_eq!(morning.sleep_label, None);
        assert!(!morning.very_late);
    }

    #[test]
    fn very_late_shows_the_sleep_label_even_with_sleep_off() {
        let mut periods = DayPeriods::default();
        periods.sleep.window.enabled = false;
        let state = periods.state(hm(2, 0));
        assert_eq!(state.sleep_label, Some("Sleep time"));
        assert!(state.very_late);
    }

    #[test]
    fn sanitize_turns_off_broken_windows() {
        let mut periods = DayPeriods::default();
        periods.rest.label = "  ".into();
        periods.very_late.end = periods.very_late.start;
        let issues = periods.sanitize();
        assert_eq!(issues.len(), 2);
        assert!(!periods.rest.window.enabled);
        assert!(!periods.very_late.enabled);
        assert!(periods.sleep.window.enabled);
        assert!(periods.sanitize().is_empty());
    }
}
