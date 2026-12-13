//! Reads the dummy vaults in `tests/fixtures` the way the app will: work out
//! each period note's path, read it, and evaluate tasks and chores.

// Test helpers may panic on bad fixtures; that is a test failure.
#![allow(clippy::unwrap_used)]

use chrono::NaiveDate;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use tasuki_core::chores::{Chore, ChoreState, ChoreStatus, last_done};
use tasuki_core::moment::WeekRule;
use tasuki_core::notes::{NotesSettings, Period};
use tasuki_core::tasks::{TaskStatus, current_task, parse_tasks};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()
}

/// Each period in its own folder, Obsidian's default formats. Quarterly
/// notes are off, as by default.
fn separate() -> NotesSettings {
    let mut s = NotesSettings {
        root: Some(fixtures().join("vault-separate")),
        ..NotesSettings::default()
    };
    s.day.folder = "Daily".into();
    s.week.folder = "Periodic/Weekly".into();
    s.month.folder = "Periodic/Monthly".into();
    s.year.folder = "Periodic/Yearly".into();
    s
}

/// Every period in one folder, ISO weeks, quarterly notes on.
fn single() -> NotesSettings {
    let mut s = NotesSettings {
        root: Some(fixtures().join("vault-single")),
        week_rule: WeekRule::ISO,
        ..NotesSettings::default()
    };
    for period in Period::ALL {
        s.period_mut(period).folder = "Journal".into();
    }
    s.week.format = "GGGG-[W]WW".into();
    s.quarter.enabled = true;
    s
}

fn read(settings: &NotesSettings, period: Period, date: NaiveDate) -> Option<String> {
    let path = settings.note_path(period, date).unwrap()?;
    std::fs::read_to_string(path).ok()
}

fn daily_notes(settings: &NotesSettings, lookback: u32) -> BTreeMap<NaiveDate, String> {
    (0..=lookback)
        .filter_map(|days| today().checked_sub_days(chrono::Days::new(u64::from(days))))
        .filter_map(|date| read(settings, Period::Day, date).map(|note| (date, note)))
        .collect()
}

#[test]
fn every_period_note_is_found_in_both_layouts() {
    // Turned off: no note, rather than a missing one.
    assert_eq!(separate().note_path(Period::Quarter, today()), Ok(None));
    for settings in [separate(), single()] {
        for period in Period::ALL {
            if !settings.period(period).enabled {
                continue;
            }
            assert!(
                read(&settings, period, today()).is_some(),
                "{period} note missing for {:?}",
                settings.root
            );
        }
        // The note for a day with no file is simply absent.
        let later = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        assert!(read(&settings, Period::Day, later).is_none());
    }
}

#[test]
fn current_task_from_todays_note() {
    for settings in [separate(), single()] {
        let note = read(&settings, Period::Day, today()).unwrap();
        assert_eq!(
            current_task(&note).as_deref(),
            Some("Write the quarterly report -> Draft the summary -> Check last quarter's numbers")
        );
    }
}

#[test]
fn task_panel_sections() {
    let settings = separate();
    let open_count = |period| {
        let note = read(&settings, period, today()).unwrap();
        parse_tasks(&note)
            .iter()
            .filter(|t| t.status == TaskStatus::Open)
            .count()
    };
    assert_eq!(open_count(Period::Day), 6);
    assert_eq!(open_count(Period::Week), 2);
    assert_eq!(open_count(Period::Month), 2);
    assert_eq!(open_count(Period::Year), 1);

    let single = single();
    let quarter = read(&single, Period::Quarter, today()).unwrap();
    let open = parse_tasks(&quarter)
        .iter()
        .filter(|t| t.status == TaskStatus::Open)
        .count();
    assert_eq!(open, 1);
}

#[test]
fn chores_from_daily_notes() {
    let chore = |name: &str, keyword: &str| Chore {
        name: name.into(),
        keywords: vec![keyword.into()],
        show_after_days: 3,
        overdue_after_days: 10,
    };
    let plants = chore("Plants", "water the plants");
    let windows = chore("Windows", "windows");
    let none = BTreeSet::new();

    for settings in [separate(), single()] {
        let notes = daily_notes(&settings, 60);
        assert_eq!(notes.len(), 3);

        let plants_done = last_done(&plants, today(), 60, &notes, &none);
        assert_eq!(plants_done, NaiveDate::from_ymd_opt(2026, 12, 3));
        let status = ChoreStatus::new(&plants, plants_done, today());
        assert_eq!(status.state, ChoreState::Due);
        assert_eq!(status.tooltip(), "Last done 4 days ago");

        let windows_done = last_done(&windows, today(), 60, &notes, &none);
        assert_eq!(windows_done, NaiveDate::from_ymd_opt(2026, 11, 20));
        let status = ChoreStatus::new(&windows, windows_done, today());
        assert_eq!(status.state, ChoreState::Overdue);
    }
}

/// Importing each vault's `.obsidian` settings finds every existing note.
#[test]
fn import_from_obsidian_finds_the_notes() {
    use tasuki_core::obsidian_import::{DAILY_NOTES_FILE, PERIODIC_NOTES_FILE, import};

    for (vault, week_rule) in [
        ("vault-separate", WeekRule::MOMENT_ENGLISH),
        ("vault-single", WeekRule::ISO),
    ] {
        let root = fixtures().join(vault);
        let mut settings = NotesSettings {
            root: Some(root.clone()),
            week_rule,
            ..NotesSettings::default()
        };
        let daily = std::fs::read_to_string(root.join(DAILY_NOTES_FILE)).ok();
        let periodic = std::fs::read_to_string(root.join(PERIODIC_NOTES_FILE)).ok();
        let report = import(&mut settings, daily.as_deref(), periodic.as_deref());
        assert!(report.found_anything, "{vault}: {report:?}");
        assert!(settings.day.enabled, "{vault}");
        // vault-separate: Periodic Notes has daily notes off, so the Daily
        // notes core plugin's settings are used for them. It has quarterly
        // notes off; vault-single (calendar sets) has them on.
        assert_eq!(settings.quarter.enabled, vault == "vault-single", "{vault}");
        for period in Period::ALL {
            if !settings.period(period).enabled {
                continue;
            }
            assert!(
                read(&settings, period, today()).is_some(),
                "{vault}: no {period} note at {:?}",
                settings.note_path(period, today())
            );
        }
    }
}
