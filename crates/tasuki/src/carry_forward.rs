//! Carrying unfinished tasks forward when a period ends (plan.md 6.15).
//!
//! `carry-forward.toml` in the data folder remembers the last day this ran
//! for. Each day it is brought up to today, whether the setting is on or
//! not, so turning it on never sweeps through old notes. When Tasuki was not
//! running for a while, the notes of every period that ended meanwhile are
//! carried (at most a year back).

use crate::{note_open, task_write};
use chrono::{NaiveDate, TimeDelta};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tasuki_core::carry_forward::{ended, read_state, target_period, write_state};
use tasuki_core::notes::{NotesSettings, Period};

const FILE: &str = "carry-forward.toml";
/// After a failure (a note locked by another program, say), try again this
/// much later. Notes already carried are marked `[>]`, so they are not
/// carried twice.
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);
/// How far back notes are carried after a long time without Tasuki.
const LOOK_BACK_DAYS: i64 = 366;

#[derive(Debug)]
pub struct CarryForward {
    path: PathBuf,
    /// The last day tasks were carried for; `None` before the first run.
    last: Option<NaiveDate>,
    retry_at: Option<Instant>,
}

impl CarryForward {
    /// Reads the state in `dir`. A missing or broken file starts afresh
    /// from today, carrying nothing old.
    pub fn open(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let last = match std::fs::read_to_string(&path) {
            Ok(text) => {
                let day = read_state(&text);
                if day.is_none() {
                    tracing::warn!("{} is not valid; starting from today", path.display());
                }
                day
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                tracing::error!("could not read {}: {error}", path.display());
                None
            }
        };
        Self {
            path,
            last,
            retry_at: None,
        }
    }

    /// Carries the tasks of notes that ended since the last run. Call it
    /// regularly; it does nothing until the day changes. Returns whether any
    /// note was written.
    pub fn update(&mut self, settings: &NotesSettings, today: NaiveDate) -> bool {
        if self.last == Some(today) || self.retry_at.is_some_and(|at| Instant::now() < at) {
            return false;
        }
        let Some(last) = self
            .last
            .filter(|_| settings.carry_forward && settings.root.is_some())
        else {
            self.done(today);
            return false;
        };
        let earliest = today - TimeDelta::days(LOOK_BACK_DAYS);
        let (written, failed) = carry(settings, last.max(earliest), today);
        if failed {
            self.retry_at = Some(Instant::now() + RETRY_AFTER);
        } else {
            self.done(today);
        }
        written
    }

    fn done(&mut self, today: NaiveDate) {
        self.last = Some(today);
        self.retry_at = None;
        let text = write_state(today);
        // Through a temporary file, so a crash never leaves half a file.
        let temporary = self.path.with_extension("toml.new");
        let result =
            std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, &self.path));
        if let Err(error) = result {
            tracing::error!("could not save {}: {error}", self.path.display());
        }
    }
}

/// Carries every ended note's open tasks. Returns whether any note was
/// written, and whether anything failed (each failure is logged).
fn carry(settings: &NotesSettings, last: NaiveDate, today: NaiveDate) -> (bool, bool) {
    let mut written = false;
    let mut failed = false;
    for period in Period::ALL {
        let Some(target) = target_period(settings, period) else {
            continue;
        };
        let to = match settings.note_path(target, today) {
            Ok(Some(path)) => path,
            Ok(None) => continue,
            Err(error) => {
                tracing::warn!("cannot work out the {target} note: {error}");
                failed = true;
                continue;
            }
        };
        for start in ended(period, last, today, settings.week_rule) {
            let from = match settings.note_path(period, start) {
                Ok(Some(path)) => path,
                Ok(None) => continue,
                Err(error) => {
                    tracing::warn!("cannot work out the {period} note for {start}: {error}");
                    failed = true;
                    continue;
                }
            };
            // Two periods named alike would carry a note into itself.
            if from == to || !from.exists() {
                continue;
            }
            let create = || note_open::create_note(settings, target, today, &to);
            match task_write::carry_forward(&from, &to, create) {
                Ok(0) => {}
                Ok(count) => {
                    written = true;
                    tracing::info!(
                        "carried {count} open tasks from {} to {}",
                        from.display(),
                        to.display()
                    );
                }
                Err(failure) => {
                    failed = true;
                    tracing::warn!("could not carry tasks forward: {failure}");
                }
            }
        }
    }
    (written, failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carries_a_day_into_the_week_creating_it() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/test-carry-forward");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // Monday 21 and Tuesday 22 December 2026; weeks start on Sunday.
        std::fs::write(root.join("2026-12-21.md"), "- [ ] A\n- [x] B\n").unwrap();
        std::fs::write(root.join("2026-12-20.md"), "- [ ] before the last day\n").unwrap();
        let settings = NotesSettings {
            root: Some(root.clone()),
            carry_forward: true,
            ..NotesSettings::default()
        };
        let day = |d| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        let mut state = CarryForward::open(&root);
        // The first run only remembers the day.
        assert!(!state.update(&settings, day(21)));
        assert!(state.update(&settings, day(22)));
        assert_eq!(
            std::fs::read_to_string(root.join("2026-12-21.md")).unwrap(),
            "- [>] A\n- [x] B\n"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("2026-W52.md")).unwrap(),
            "- [ ] A\n"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("2026-12-20.md")).unwrap(),
            "- [ ] before the last day\n"
        );
        // Remembered across restarts.
        assert_eq!(CarryForward::open(&root).last, Some(day(22)));
    }
}
