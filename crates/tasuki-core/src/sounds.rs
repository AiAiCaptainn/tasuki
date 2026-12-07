//! Session sounds (plan.md 6.9): which sound plays when the session changes.
//!
//! Behaviour from: original MainView.UpdateTime (a session's own sound when
//! it starts; "Melody" when the day moves out of a session, between sessions
//! or after the last one). Unlike the original, nothing plays when Tasuki
//! starts in the middle of a session.

use crate::sessions::Session;
use serde::{Deserialize, Serialize};

/// Sound settings. Each session's own sound is in [`Session::sound`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundSettings {
    pub enabled: bool,
    /// Played when a session ends and no other starts straight away;
    /// empty for none.
    pub session_ended: String,
}

impl Default for SoundSettings {
    /// No sounds ship (AGENTS.md section 3): files are the user's own.
    fn default() -> Self {
        Self {
            enabled: true,
            session_ended: String::new(),
        }
    }
}

/// What the day is in, as far as sounds go: a session (by position) or none.
pub type SessionSlot = Option<usize>;

/// The session `now` falls in, by position.
pub fn slot(sessions: &[Session], now: chrono::NaiveTime) -> SessionSlot {
    sessions.iter().position(|session| session.contains(now))
}

/// The sound to play when the day moves from `before` to `after`, if any.
pub fn sound_for_change<'a>(
    settings: &'a SoundSettings,
    sessions: &'a [Session],
    before: SessionSlot,
    after: SessionSlot,
) -> Option<&'a str> {
    if !settings.enabled || before == after {
        return None;
    }
    let path = match after {
        Some(index) => sessions.get(index)?.sound.as_str(),
        None => settings.session_ended.as_str(),
    };
    let path = path.trim();
    (!path.is_empty()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time_of_day::hm;

    fn sessions() -> Vec<Session> {
        let mut a = Session::new("A", hm(9, 0), hm(10, 0));
        a.sound = "a.mp3".into();
        let b = Session::new("B", hm(10, 0), hm(11, 0));
        let mut c = Session::new("C", hm(12, 0), hm(13, 0));
        c.sound = " c.wav ".into();
        vec![a, b, c]
    }

    fn settings() -> SoundSettings {
        SoundSettings {
            enabled: true,
            session_ended: "end.mp3".into(),
        }
    }

    #[test]
    fn slots() {
        let s = sessions();
        assert_eq!(slot(&s, hm(8, 59)), None);
        assert_eq!(slot(&s, hm(9, 0)), Some(0));
        assert_eq!(slot(&s, hm(10, 0)), Some(1));
        assert_eq!(slot(&s, hm(11, 30)), None);
    }

    #[test]
    fn sounds_on_changes() {
        let s = sessions();
        let set = settings();
        assert_eq!(sound_for_change(&set, &s, None, Some(0)), Some("a.mp3"));
        // B has no sound of its own.
        assert_eq!(sound_for_change(&set, &s, Some(0), Some(1)), None);
        assert_eq!(sound_for_change(&set, &s, Some(1), None), Some("end.mp3"));
        assert_eq!(sound_for_change(&set, &s, None, Some(2)), Some("c.wav"));
        assert_eq!(sound_for_change(&set, &s, Some(2), Some(2)), None);
        // A session that was removed from the settings meanwhile.
        assert_eq!(sound_for_change(&set, &s, None, Some(9)), None);
    }

    #[test]
    fn off_or_empty_plays_nothing() {
        let s = sessions();
        let off = SoundSettings {
            enabled: false,
            ..settings()
        };
        assert_eq!(sound_for_change(&off, &s, None, Some(0)), None);
        let no_end = SoundSettings {
            session_ended: "  ".into(),
            ..settings()
        };
        assert_eq!(sound_for_change(&no_end, &s, Some(0), None), None);
    }
}
