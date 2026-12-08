//! The configuration file, `config.toml` (plan.md section 7).
//!
//! Loading never fails: a section that cannot be read or does not make sense
//! is replaced or repaired, and each problem is reported as a
//! [`ConfigIssue`] for the UI to show.

use crate::appearance::Appearance;
use crate::chores::ChoreSettings;
use crate::clock::ClockStyle;
use crate::day_periods::DayPeriods;
use crate::extensions::{self, ExtensionConfig};
use crate::notes::NotesSettings;
use crate::sessions::{self, Session};
use crate::sounds::SoundSettings;
use crate::task_panel::TaskPanelSettings;
use crate::updates::UpdateSettings;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fmt;

/// All user settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub appearance: Appearance,
    pub clock: ClockStyle,
    pub day_periods: DayPeriods,
    pub notes: NotesSettings,
    pub chores: ChoreSettings,
    pub task_panel: TaskPanelSettings,
    pub sounds: SoundSettings,
    pub sessions: Vec<Session>,
    pub extensions: Vec<ExtensionConfig>,
    pub updates: UpdateSettings,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            clock: ClockStyle::default(),
            day_periods: DayPeriods::default(),
            notes: NotesSettings::default(),
            chores: ChoreSettings::default(),
            task_panel: TaskPanelSettings::default(),
            sounds: SoundSettings::default(),
            sessions: sessions::default_sessions(),
            extensions: Vec::new(),
            updates: UpdateSettings::default(),
        }
    }
}

/// A problem found while loading the configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigIssue {
    /// The section (`sessions`, `notes`, ...), or `file` for the whole file.
    pub section: String,
    pub message: String,
}

impl ConfigIssue {
    fn new(section: &str, message: impl Into<String>) -> Self {
        Self {
            section: section.to_owned(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.section, self.message)
    }
}

const SECTIONS: [&str; 10] = [
    "appearance",
    "clock",
    "day_periods",
    "notes",
    "chores",
    "task_panel",
    "sounds",
    "sessions",
    "extensions",
    "updates",
];

impl Config {
    /// Reads `config.toml` text. Problems are reported, never fatal.
    pub fn load(text: &str) -> (Self, Vec<ConfigIssue>) {
        let mut issues = Vec::new();
        let table = match toml::from_str::<toml::Table>(text) {
            Ok(table) => table,
            Err(error) => {
                issues.push(ConfigIssue::new(
                    "file",
                    format!("could not be read, so defaults are used: {error}"),
                ));
                return (Self::default(), issues);
            }
        };

        for key in table.keys().filter(|key| !SECTIONS.contains(&key.as_str())) {
            issues.push(ConfigIssue::new(
                "file",
                format!("unknown setting \"{key}\" was ignored"),
            ));
        }

        let defaults = Self::default();
        let mut config = Self {
            appearance: section(&table, "appearance", defaults.appearance, &mut issues),
            clock: section(&table, "clock", defaults.clock, &mut issues),
            day_periods: section(&table, "day_periods", defaults.day_periods, &mut issues),
            notes: section(&table, "notes", defaults.notes, &mut issues),
            chores: section(&table, "chores", defaults.chores, &mut issues),
            task_panel: section(&table, "task_panel", defaults.task_panel, &mut issues),
            sounds: section(&table, "sounds", defaults.sounds, &mut issues),
            sessions: section(&table, "sessions", defaults.sessions, &mut issues),
            extensions: section(&table, "extensions", defaults.extensions, &mut issues),
            updates: section(&table, "updates", defaults.updates, &mut issues),
        };
        issues.extend(config.sanitize());
        (config, issues)
    }

    /// Repairs settings that were read but do not make sense.
    pub fn sanitize(&mut self) -> Vec<ConfigIssue> {
        let mut issues = Vec::new();
        for message in self.appearance.sanitize() {
            issues.push(ConfigIssue::new("appearance", message));
        }
        if let Err(errors) = sessions::validate(&self.sessions) {
            for error in errors {
                issues.push(ConfigIssue::new("sessions", error.to_string()));
            }
            issues.push(ConfigIssue::new(
                "sessions",
                "the default sessions are used instead",
            ));
            self.sessions = sessions::default_sessions();
        }
        for message in self.day_periods.sanitize() {
            issues.push(ConfigIssue::new("day_periods", message));
        }
        for message in self.notes.sanitize() {
            issues.push(ConfigIssue::new("notes", message));
        }
        for message in self.chores.sanitize() {
            issues.push(ConfigIssue::new("chores", message));
        }
        for message in extensions::sanitize(&mut self.extensions) {
            issues.push(ConfigIssue::new("extensions", message));
        }
        for message in self.task_panel.sanitize() {
            issues.push(ConfigIssue::new("task_panel", message));
        }
        issues
    }

    /// The configuration as `config.toml` text.
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }
}

/// Reads one section, falling back to `default` (with an issue) if it is
/// present but cannot be read.
fn section<T: DeserializeOwned>(
    table: &toml::Table,
    key: &str,
    default: T,
    issues: &mut Vec<ConfigIssue>,
) -> T {
    let Some(value) = table.get(key) else {
        return default;
    };
    match value.clone().try_into::<T>() {
        Ok(parsed) => parsed,
        Err(error) => {
            issues.push(ConfigIssue::new(
                key,
                format!(
                    "could not be read, so defaults are used: {}",
                    error.message()
                ),
            ));
            default
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chores::Chore;
    use crate::time_of_day::hm;
    use std::path::PathBuf;

    #[test]
    fn empty_file_gives_defaults() {
        let (config, issues) = Config::load("");
        assert_eq!(config, Config::default());
        assert!(issues.is_empty(), "{issues:?}");
    }

    #[test]
    fn round_trips() {
        let mut config = Config {
            clock: ClockStyle::TwentyFourHour,
            ..Config::default()
        };
        config.notes.root = Some(PathBuf::from("C:/Notes/Example Vault"));
        config.notes.day.folder = "Daily".into();
        config.chores.list.push(Chore {
            name: "Example chore".into(),
            keywords: vec!["example".into()],
            show_after_days: 3,
            overdue_after_days: 5,
        });
        config.day_periods.rest.label = "Off duty".into();
        config.task_panel.width = 420;
        config.task_panel.hide_done = true;
        config.sounds.session_ended = "C:/Sounds/end.mp3".into();
        config.sessions[0].sound = "C:/Sounds/start.wav".into();
        config.extensions.push(ExtensionConfig {
            enabled: false,
            program: "C:/Tools/example-extension.exe".into(),
            args: vec!["--example".into(), "two words".into()],
        });
        let text = config.to_toml().unwrap();
        let (loaded, issues) = Config::load(&text);
        assert!(issues.is_empty(), "{issues:?}\n{text}");
        assert_eq!(loaded, config);
    }

    #[test]
    fn reads_a_hand_written_file() {
        let text = r#"
clock = "24-hour"

[[sessions]]
name = "Morning"
start = "08:30"
end = "12:00"

[[sessions]]
name = "Afternoon"
start = "13:00"
end = "17:30"

[day_periods.rest]
start = "19:00"
end = "07:00"
label = "Off duty"

[notes]
root = 'D:\Vault'

[notes.week_rule]
first_day = "Mon"
min_days_in_first_week = 4

[notes.day]
folder = "Journal/Daily"
format = "YYYY-MM-DD"

[notes.week]
enabled = false
format = "GGGG-[W]WW"

[chores]
lookback_days = 30

[[chores.list]]
name = "Example chore"
keywords = ["example"]
show_after_days = 7
overdue_after_days = 10
"#;
        let (config, issues) = Config::load(text);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(config.clock, ClockStyle::TwentyFourHour);
        assert_eq!(config.sessions.len(), 2);
        assert_eq!(config.sessions[1].end, hm(17, 30));
        assert_eq!(config.day_periods.rest.label, "Off duty");
        assert!(config.day_periods.rest.window.enabled);
        assert_eq!(config.day_periods.sleep, DayPeriods::default().sleep);
        assert_eq!(config.notes.root, Some(PathBuf::from(r"D:\Vault")));
        assert_eq!(config.notes.week_rule, crate::moment::WeekRule::ISO);
        assert_eq!(config.notes.day.folder, "Journal/Daily");
        assert!(!config.notes.week.enabled);
        assert_eq!(config.notes.month.format, "YYYY-MM");
        assert_eq!(config.chores.lookback_days, 30);
        assert_eq!(config.chores.list[0].overdue_after_days, 10);
    }

    #[test]
    fn a_broken_file_gives_defaults_and_an_issue() {
        let (config, issues) = Config::load("clock = ");
        assert_eq!(config, Config::default());
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].section, "file");
    }

    #[test]
    fn a_broken_section_only_resets_that_section() {
        let text = r#"
clock = "24-hour"
colour = "blue"

[[sessions]]
name = "Bad"
start = "9am"
end = "10:00"
"#;
        let (config, issues) = Config::load(text);
        assert_eq!(config.clock, ClockStyle::TwentyFourHour);
        assert_eq!(config.sessions, sessions::default_sessions());
        let sections: Vec<_> = issues.iter().map(|i| i.section.as_str()).collect();
        assert_eq!(sections, vec!["file", "sessions"]);
        assert!(issues[0].message.contains("colour"));
        assert!(issues[1].message.contains("9am"), "{}", issues[1]);
    }

    #[test]
    fn invalid_values_are_repaired() {
        let text = r#"
[[sessions]]
name = "A"
start = "10:00"
end = "09:00"

[notes.year]
format = "YYYY HH"

[[chores.list]]
name = ""
"#;
        let (config, issues) = Config::load(text);
        assert_eq!(config.sessions, sessions::default_sessions());
        assert!(!config.notes.year.enabled);
        assert!(config.chores.list.is_empty());
        let sections: Vec<_> = issues.iter().map(|i| i.section.as_str()).collect();
        assert_eq!(sections, vec!["sessions", "sessions", "notes", "chores"]);
    }
}
