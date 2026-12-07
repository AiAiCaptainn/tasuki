//! Work sessions: the day split into named blocks with progress (plan.md 6.2).

use crate::time_of_day::hm;
use chrono::{NaiveTime, TimeDelta};
use serde::{Deserialize, Serialize};
use std::fmt;

/// One named block of the day, from `start` (inclusive) to `end` (exclusive).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub name: String,
    #[serde(with = "crate::time_of_day")]
    pub start: NaiveTime,
    #[serde(with = "crate::time_of_day")]
    pub end: NaiveTime,
    /// Sound file played when the session starts; empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sound: String,
}

impl Session {
    pub fn new(name: impl Into<String>, start: NaiveTime, end: NaiveTime) -> Self {
        Self {
            name: name.into(),
            start,
            end,
            sound: String::new(),
        }
    }

    /// How far through the session `now` is: 0.0 before it, 1.0 after it.
    pub fn progress(&self, now: NaiveTime) -> f32 {
        if now <= self.start {
            0.0
        } else if now >= self.end {
            1.0
        } else {
            let total = (self.end - self.start).num_milliseconds() as f64;
            let done = (now - self.start).num_milliseconds() as f64;
            (done / total) as f32
        }
    }

    /// Whether `now` falls inside the session.
    pub fn contains(&self, now: NaiveTime) -> bool {
        self.start <= now && now < self.end
    }

    /// Time left until the session ends (zero once it has ended).
    pub fn time_left(&self, now: NaiveTime) -> TimeDelta {
        if now >= self.end {
            TimeDelta::zero()
        } else {
            self.end - now
        }
    }
}

/// The session `now` falls in, if any.
///
/// Fixes an original bug: the original derived this from integer percentages,
/// so the first 1% of each session counted as "no session".
pub fn current(sessions: &[Session], now: NaiveTime) -> Option<&Session> {
    sessions.iter().find(|session| session.contains(now))
}

/// The default sessions: an example the user replaces in settings.
///
/// Behaviour from: original DayProgressViewModel (six 2 h 20 min sessions,
/// 09:00 to 23:00).
pub fn default_sessions() -> Vec<Session> {
    let bounds = [
        hm(9, 0),
        hm(11, 20),
        hm(13, 40),
        hm(16, 0),
        hm(18, 20),
        hm(20, 40),
        hm(23, 0),
    ];
    bounds
        .windows(2)
        .enumerate()
        .map(|(i, pair)| Session::new(format!("Session {}", i + 1), pair[0], pair[1]))
        .collect()
}

/// A problem with the configured sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    /// Session number `position` (1-based) has no name.
    EmptyName { position: usize },
    /// The session does not end after it starts.
    EndNotAfterStart { name: String },
    /// Two sessions overlap.
    Overlap { first: String, second: String },
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName { position } => write!(f, "session {position} has no name"),
            Self::EndNotAfterStart { name } => write!(
                f,
                "session \"{name}\" must end after it starts \
                 (sessions crossing midnight are not supported)"
            ),
            Self::Overlap { first, second } => {
                write!(f, "sessions \"{first}\" and \"{second}\" overlap")
            }
        }
    }
}

impl std::error::Error for SessionError {}

/// Checks names, start/end order and overlaps. An empty list is valid.
pub fn validate(sessions: &[Session]) -> Result<(), Vec<SessionError>> {
    let mut errors = Vec::new();
    for (i, session) in sessions.iter().enumerate() {
        if session.name.trim().is_empty() {
            errors.push(SessionError::EmptyName { position: i + 1 });
        }
        if session.end <= session.start {
            errors.push(SessionError::EndNotAfterStart {
                name: session.name.clone(),
            });
        }
    }

    let mut ordered: Vec<&Session> = sessions.iter().filter(|s| s.end > s.start).collect();
    ordered.sort_by_key(|s| s.start);
    for pair in ordered.windows(2) {
        if pair[1].start < pair[0].end {
            errors.push(SessionError::Overlap {
                first: pair[0].name.clone(),
                second: pair[1].name.clone(),
            });
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(h: u32, m: u32) -> NaiveTime {
        hm(h, m)
    }

    #[test]
    fn progress_before_during_and_after() {
        let s = Session::new("A", t(9, 0), t(11, 0));
        assert_eq!(s.progress(t(8, 59)), 0.0);
        assert_eq!(s.progress(t(9, 0)), 0.0);
        assert_eq!(s.progress(t(10, 0)), 0.5);
        assert_eq!(s.progress(t(10, 30)), 0.75);
        assert_eq!(s.progress(t(11, 0)), 1.0);
        assert_eq!(s.progress(t(23, 0)), 1.0);
    }

    #[test]
    fn current_session_includes_the_first_minute() {
        let sessions = default_sessions();
        assert_eq!(current(&sessions, t(8, 59)), None);
        assert_eq!(
            current(&sessions, t(9, 0)).map(|s| s.name.as_str()),
            Some("Session 1")
        );
        assert_eq!(
            current(&sessions, t(9, 1)).map(|s| s.name.as_str()),
            Some("Session 1")
        );
        assert_eq!(
            current(&sessions, t(11, 20)).map(|s| s.name.as_str()),
            Some("Session 2")
        );
        assert_eq!(
            current(&sessions, t(22, 59)).map(|s| s.name.as_str()),
            Some("Session 6")
        );
        assert_eq!(current(&sessions, t(23, 0)), None);
    }

    #[test]
    fn time_left() {
        let s = Session::new("A", t(9, 0), t(11, 20));
        assert_eq!(s.time_left(t(10, 0)), TimeDelta::minutes(80));
        assert_eq!(s.time_left(t(12, 0)), TimeDelta::zero());
    }

    #[test]
    fn defaults_match_the_original_and_are_valid() {
        let sessions = default_sessions();
        assert_eq!(sessions.len(), 6);
        assert_eq!(sessions[0], Session::new("Session 1", t(9, 0), t(11, 20)));
        assert_eq!(sessions[5], Session::new("Session 6", t(20, 40), t(23, 0)));
        assert_eq!(validate(&sessions), Ok(()));
        assert_eq!(validate(&[]), Ok(()));
    }

    #[test]
    fn validation_errors() {
        let sessions = vec![
            Session::new("Late", t(22, 0), t(1, 0)),
            Session::new(" ", t(9, 0), t(10, 0)),
            Session::new("B", t(9, 30), t(11, 0)),
            Session::new("C", t(11, 0), t(12, 0)),
        ];
        let errors = validate(&sessions).unwrap_err();
        assert_eq!(
            errors,
            vec![
                SessionError::EndNotAfterStart {
                    name: "Late".into()
                },
                SessionError::EmptyName { position: 2 },
                SessionError::Overlap {
                    first: " ".into(),
                    second: "B".into()
                },
            ]
        );
        assert!(errors[0].to_string().contains("midnight"));
    }
}
