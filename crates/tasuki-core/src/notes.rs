//! Period notes: where the daily, weekly, monthly and yearly notes live
//! (plan.md 6.4).

use crate::moment::{FormatError, MomentFormat, WeekRule};
use chrono::{Datelike, Months, NaiveDate, TimeDelta};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

/// A kind of period note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Period {
    Day,
    Week,
    Month,
    /// Quarters of the calendar year, as Periodic Notes has them.
    Quarter,
    Year,
}

impl Period {
    pub const ALL: [Self; 5] = [
        Self::Day,
        Self::Week,
        Self::Month,
        Self::Quarter,
        Self::Year,
    ];

    /// The first day of the period containing `date`. Notes are named from
    /// this date, as Obsidian's Periodic Notes plugin does.
    pub fn start(self, date: NaiveDate, rule: WeekRule) -> NaiveDate {
        match self {
            Self::Day => date,
            Self::Week => rule.start_of_week(date),
            Self::Month => date.with_day(1).unwrap_or(date),
            Self::Quarter => date
                .with_day(1)
                .and_then(|first| first.with_month0(date.month0() / 3 * 3))
                .unwrap_or(date),
            Self::Year => date.with_ordinal(1).unwrap_or(date),
        }
    }

    /// The start of the period `count` periods after (or, if negative,
    /// before) the one containing `date`. `None` if out of range.
    pub fn shift(self, date: NaiveDate, count: i32, rule: WeekRule) -> Option<NaiveDate> {
        let start = self.start(date, rule);
        let months = |n: i32| {
            let delta = Months::new(n.unsigned_abs());
            if n >= 0 {
                start.checked_add_months(delta)
            } else {
                start.checked_sub_months(delta)
            }
        };
        match self {
            Self::Day => start.checked_add_signed(TimeDelta::days(i64::from(count))),
            Self::Week => start.checked_add_signed(TimeDelta::weeks(i64::from(count))),
            Self::Month => months(count),
            Self::Quarter => months(count.checked_mul(3)?),
            Self::Year => months(count.checked_mul(12)?),
        }
    }
}

impl fmt::Display for Period {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Day => "daily",
            Self::Week => "weekly",
            Self::Month => "monthly",
            Self::Quarter => "quarterly",
            Self::Year => "yearly",
        })
    }
}

/// Settings for one kind of period note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodNote {
    #[serde(default = "enabled")]
    pub enabled: bool,
    /// Folder relative to the notes root, `/`-separated; empty for the root.
    #[serde(default)]
    pub folder: String,
    /// Moment.js date format for the note name, without `.md`. May contain
    /// `/` for dated subfolders.
    pub format: String,
    /// Template note relative to the notes root; empty for none.
    #[serde(default)]
    pub template: String,
}

fn enabled() -> bool {
    true
}

impl PeriodNote {
    fn with_format(format: &str) -> Self {
        Self {
            enabled: true,
            folder: String::new(),
            format: format.to_owned(),
            template: String::new(),
        }
    }

    /// Obsidian's default format for each period (Periodic Notes' for
    /// quarters). Quarterly notes start turned off: Obsidian itself has none,
    /// and Periodic Notes starts with them off too.
    pub fn default_for(period: Period) -> Self {
        let mut note = Self::with_format(match period {
            Period::Day => "YYYY-MM-DD",
            Period::Week => "gggg-[W]ww",
            Period::Month => "YYYY-MM",
            Period::Quarter => "YYYY-[Q]Q",
            Period::Year => "YYYY",
        });
        note.enabled = period != Period::Quarter;
        note
    }
}

/// How notes are opened from the bar (plan.md 6.6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OpenWith {
    /// Through an `obsidian://` link. A missing note is first created from
    /// the period's template, except today's daily note when Obsidian's
    /// Daily notes plugin is on: Obsidian creates that one itself.
    #[default]
    Obsidian,
    /// With the default app for `.md` files. A missing note is first created
    /// from the period's template.
    DefaultApp,
}

/// Where period notes live and how they are named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotesSettings {
    /// The notes root (an Obsidian vault folder). Unset turns note features
    /// off.
    pub root: Option<PathBuf>,
    pub open_with: OpenWith,
    pub week_rule: WeekRule,
    pub day: PeriodNote,
    pub week: PeriodNote,
    pub month: PeriodNote,
    pub quarter: PeriodNote,
    pub year: PeriodNote,
    /// When a period ends, copy its note's open tasks to the next longer
    /// period's note and mark them `[>]` (plan.md 6.15). Off by default, as
    /// it changes notes on its own.
    pub carry_forward: bool,
}

impl Default for NotesSettings {
    fn default() -> Self {
        Self {
            root: None,
            open_with: OpenWith::default(),
            week_rule: WeekRule::default(),
            day: PeriodNote::default_for(Period::Day),
            week: PeriodNote::default_for(Period::Week),
            month: PeriodNote::default_for(Period::Month),
            quarter: PeriodNote::default_for(Period::Quarter),
            year: PeriodNote::default_for(Period::Year),
            carry_forward: false,
        }
    }
}

/// Why a note path could not be worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotePathError {
    /// The date format could not be used.
    Format(FormatError),
    /// The format produced an empty note name.
    EmptyName,
    /// A folder or name part is `..`, which would leave the notes root.
    ParentFolder,
    /// A part looks like an absolute path or drive (`C:`).
    Absolute(String),
    /// A part contains a character Windows does not allow in file names.
    InvalidCharacter { part: String, character: char },
}

impl fmt::Display for NotePathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format(error) => error.fmt(f),
            Self::EmptyName => f.write_str("the date format gives an empty note name"),
            Self::ParentFolder => f.write_str("\"..\" is not allowed in note folders or names"),
            Self::Absolute(part) => write!(
                f,
                "\"{part}\" looks like a drive or absolute path; folders are relative to the notes root"
            ),
            Self::InvalidCharacter { part, character } => {
                write!(
                    f,
                    "\"{part}\" contains '{character}', which Windows does not allow in file names"
                )
            }
        }
    }
}

impl std::error::Error for NotePathError {}

impl NotesSettings {
    pub fn period(&self, period: Period) -> &PeriodNote {
        match period {
            Period::Day => &self.day,
            Period::Week => &self.week,
            Period::Month => &self.month,
            Period::Quarter => &self.quarter,
            Period::Year => &self.year,
        }
    }

    pub fn period_mut(&mut self, period: Period) -> &mut PeriodNote {
        match period {
            Period::Day => &mut self.day,
            Period::Week => &mut self.week,
            Period::Month => &mut self.month,
            Period::Quarter => &mut self.quarter,
            Period::Year => &mut self.year,
        }
    }

    /// The note for the period containing `date`, or `None` when no root is
    /// set or the period is turned off.
    pub fn note_path(
        &self,
        period: Period,
        date: NaiveDate,
    ) -> Result<Option<PathBuf>, NotePathError> {
        let Some(root) = &self.root else {
            return Ok(None);
        };
        let note = self.period(period);
        if !note.enabled {
            return Ok(None);
        }
        let relative =
            relative_note_path(note, period.start(date, self.week_rule), self.week_rule)?;
        Ok(Some(root.join(relative)))
    }

    /// The period's template note, or `None` when it has none (or no root
    /// is set). Like Obsidian, `.md` may be left off.
    pub fn template_path(&self, period: Period) -> Result<Option<PathBuf>, NotePathError> {
        let (Some(root), template) = (&self.root, self.period(period).template.trim()) else {
            return Ok(None);
        };
        if template.is_empty() {
            return Ok(None);
        }
        let mut path = root.clone();
        for part in split_parts(template)? {
            path.push(part);
        }
        if path.extension().is_none() {
            path.set_extension("md");
        }
        Ok(Some(path))
    }

    /// Turns off periods whose settings cannot produce a note path, and
    /// resets an invalid week rule. Returns a message for each change.
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut issues = Vec::new();
        if !self.week_rule.is_valid() {
            issues.push(format!(
                "minimum days in the first week must be 1 to 7, not {}; using {}",
                self.week_rule.min_days_in_first_week,
                WeekRule::default().min_days_in_first_week
            ));
            self.week_rule.min_days_in_first_week = WeekRule::default().min_days_in_first_week;
        }
        let rule = self.week_rule;
        // Any fixed date works: the checks are about the settings' shape.
        let sample = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap_or_default();
        for period in Period::ALL {
            let note = self.period_mut(period);
            if !note.enabled {
                continue;
            }
            if let Err(error) = relative_note_path(note, period.start(sample, rule), rule) {
                issues.push(format!(
                    "{period} notes: {error}; {period} notes were turned off"
                ));
                note.enabled = false;
            }
        }
        issues
    }
}

/// One entry of the open-notes menu: a label and the period note it opens,
/// `offset` periods from the current one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteMenuEntry {
    pub label: &'static str,
    pub period: Period,
    pub offset: i32,
}

/// The open-notes menu in groups (separators between them): this period's
/// notes, then the next ones, then the previous ones.
///
/// Behaviour from: original TodayTaskLabel.axaml (Today, This Month, This
/// Year; Tomorrow, Next ...; Yesterday, Last ...). Weeks and quarters are
/// new.
pub const NOTE_MENU: [[NoteMenuEntry; 5]; 3] = {
    const fn entry(label: &'static str, period: Period, offset: i32) -> NoteMenuEntry {
        NoteMenuEntry {
            label,
            period,
            offset,
        }
    }
    [
        [
            entry("Today", Period::Day, 0),
            entry("This week", Period::Week, 0),
            entry("This month", Period::Month, 0),
            entry("This quarter", Period::Quarter, 0),
            entry("This year", Period::Year, 0),
        ],
        [
            entry("Tomorrow", Period::Day, 1),
            entry("Next week", Period::Week, 1),
            entry("Next month", Period::Month, 1),
            entry("Next quarter", Period::Quarter, 1),
            entry("Next year", Period::Year, 1),
        ],
        [
            entry("Yesterday", Period::Day, -1),
            entry("Last week", Period::Week, -1),
            entry("Last month", Period::Month, -1),
            entry("Last quarter", Period::Quarter, -1),
            entry("Last year", Period::Year, -1),
        ],
    ]
};

/// The note's path relative to the notes root: folder, then the formatted
/// name (which may contain subfolders), plus `.md`.
fn relative_note_path(
    note: &PeriodNote,
    date: NaiveDate,
    rule: WeekRule,
) -> Result<PathBuf, NotePathError> {
    let format = MomentFormat::parse(&note.format).map_err(NotePathError::Format)?;
    let name = format.format(date, rule);
    let mut path = PathBuf::new();
    for part in split_parts(&note.folder)? {
        path.push(part);
    }
    let name_parts = split_parts(&name)?;
    let Some((last, folders)) = name_parts.split_last() else {
        return Err(NotePathError::EmptyName);
    };
    if name.ends_with(['/', '\\']) {
        return Err(NotePathError::EmptyName);
    }
    for part in folders {
        path.push(part);
    }
    path.push(format!("{last}.md"));
    Ok(path)
}

/// Splits on `/` and `\`, dropping empty and `.` parts and rejecting parts
/// that would escape the root or that Windows cannot store.
fn split_parts(text: &str) -> Result<Vec<&str>, NotePathError> {
    let mut parts = Vec::new();
    for part in text.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return Err(NotePathError::ParentFolder),
            _ => {}
        }
        if part.contains(':') || Path::new(part).has_root() {
            return Err(NotePathError::Absolute(part.to_owned()));
        }
        if let Some(character) = part
            .chars()
            .find(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*') || c.is_control())
        {
            return Err(NotePathError::InvalidCharacter {
                part: part.to_owned(),
                character,
            });
        }
        parts.push(part);
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn settings() -> NotesSettings {
        NotesSettings {
            root: Some(PathBuf::from("vault")),
            ..NotesSettings::default()
        }
    }

    fn path(settings: &NotesSettings, period: Period, d: NaiveDate) -> PathBuf {
        settings.note_path(period, d).unwrap().unwrap()
    }

    #[test]
    fn obsidian_defaults_in_the_root() {
        let s = settings();
        let d = date(2026, 12, 7);
        let root = PathBuf::from("vault");
        assert_eq!(path(&s, Period::Day, d), root.join("2026-12-07.md"));
        assert_eq!(path(&s, Period::Week, d), root.join("2026-W50.md"));
        assert_eq!(path(&s, Period::Month, d), root.join("2026-12.md"));
        assert_eq!(path(&s, Period::Year, d), root.join("2026.md"));
    }

    #[test]
    fn separate_folders_and_dated_subfolders() {
        let mut s = settings();
        s.day.folder = "Diary".into();
        s.day.format = "YYYY/MM/YYYY-MM-DD".into();
        s.week.folder = "Diary/Week Notes/".into();
        s.month.folder = "Diary\\Month Notes".into();
        let d = date(2026, 12, 7);
        let root = PathBuf::from("vault");
        assert_eq!(
            path(&s, Period::Day, d),
            root.join("Diary")
                .join("2026")
                .join("12")
                .join("2026-12-07.md")
        );
        assert_eq!(
            path(&s, Period::Week, d),
            root.join("Diary").join("Week Notes").join("2026-W50.md")
        );
        assert_eq!(
            path(&s, Period::Month, d),
            root.join("Diary").join("Month Notes").join("2026-12.md")
        );
    }

    #[test]
    fn notes_are_named_from_the_period_start() {
        let mut s = settings();
        s.week.format = "YYYY-MM-DD".into();
        s.month.format = "YYYY-MM-DD".into();
        s.year.format = "YYYY-MM-DD".into();
        let d = date(2026, 12, 9);
        let root = PathBuf::from("vault");
        assert_eq!(path(&s, Period::Week, d), root.join("2026-12-06.md"));
        assert_eq!(path(&s, Period::Month, d), root.join("2026-12-01.md"));
        assert_eq!(path(&s, Period::Year, d), root.join("2026-01-01.md"));
    }

    #[test]
    fn no_root_or_disabled_gives_none() {
        let d = date(2026, 12, 7);
        assert_eq!(NotesSettings::default().note_path(Period::Day, d), Ok(None));
        let mut s = settings();
        s.week.enabled = false;
        assert_eq!(s.note_path(Period::Week, d), Ok(None));
    }

    #[test]
    fn rejects_unsafe_or_broken_paths() {
        let d = date(2026, 12, 7);
        let check = |folder: &str, format: &str| {
            let mut s = settings();
            s.day.folder = folder.into();
            s.day.format = format.into();
            s.note_path(Period::Day, d)
        };
        assert_eq!(
            check("../outside", "YYYY"),
            Err(NotePathError::ParentFolder)
        );
        assert_eq!(check("", "[..]/YYYY"), Err(NotePathError::ParentFolder));
        assert_eq!(
            check("C:", "YYYY"),
            Err(NotePathError::Absolute("C:".into()))
        );
        assert_eq!(check("", "[]"), Err(NotePathError::EmptyName));
        assert_eq!(check("", "YYYY/"), Err(NotePathError::EmptyName));
        assert_eq!(
            check("", "[What?] YYYY"),
            Err(NotePathError::InvalidCharacter {
                part: "What? 2026".into(),
                character: '?'
            })
        );
        assert!(matches!(check("", "HH"), Err(NotePathError::Format(_))));
    }

    #[test]
    fn sanitize_turns_off_broken_periods() {
        let mut s = settings();
        s.month.format = "HH:mm".into();
        s.week_rule.min_days_in_first_week = 9;
        let issues = s.sanitize();
        assert_eq!(issues.len(), 2);
        assert!(!s.month.enabled);
        assert!(s.day.enabled && s.week.enabled && s.year.enabled);
        assert_eq!(s.week_rule, WeekRule::default());
        assert!(s.sanitize().is_empty());
    }

    #[test]
    fn template_paths() {
        let mut s = settings();
        assert_eq!(s.template_path(Period::Day), Ok(None));
        s.day.template = "Templates/Daily".into();
        s.week.template = r"Templates\Weekly.md".into();
        s.month.template = "../outside".into();
        let root = PathBuf::from("vault");
        assert_eq!(
            s.template_path(Period::Day),
            Ok(Some(root.join("Templates").join("Daily.md")))
        );
        assert_eq!(
            s.template_path(Period::Week),
            Ok(Some(root.join("Templates").join("Weekly.md")))
        );
        assert_eq!(
            s.template_path(Period::Month),
            Err(NotePathError::ParentFolder)
        );
        assert_eq!(
            NotesSettings::default().template_path(Period::Day),
            Ok(None)
        );
    }

    #[test]
    fn open_with_names() {
        let text = toml::to_string(&settings()).unwrap();
        assert!(text.contains("open_with = \"obsidian\""), "{text}");
        let s: NotesSettings = toml::from_str("open_with = \"default-app\"").unwrap();
        assert_eq!(s.open_with, OpenWith::DefaultApp);
    }

    #[test]
    fn note_menu_covers_every_period_once_per_group() {
        for group in NOTE_MENU {
            let periods: Vec<Period> = group.iter().map(|e| e.period).collect();
            assert_eq!(periods, Period::ALL);
        }
    }

    #[test]
    fn shifting_periods() {
        let rule = WeekRule::MOMENT_ENGLISH;
        let d = date(2026, 12, 9);
        assert_eq!(Period::Day.shift(d, 1, rule), Some(date(2026, 12, 10)));
        assert_eq!(Period::Day.shift(d, -9, rule), Some(date(2026, 11, 30)));
        assert_eq!(Period::Week.shift(d, 1, rule), Some(date(2026, 12, 13)));
        assert_eq!(Period::Week.shift(d, -1, rule), Some(date(2026, 11, 29)));
        assert_eq!(Period::Month.shift(d, 1, rule), Some(date(2027, 1, 1)));
        assert_eq!(Period::Month.shift(d, -12, rule), Some(date(2025, 12, 1)));
        assert_eq!(Period::Year.shift(d, -1, rule), Some(date(2025, 1, 1)));
        assert_eq!(
            Period::Month.shift(date(2026, 1, 31), 1, rule),
            Some(date(2026, 2, 1))
        );
    }
}
