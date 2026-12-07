//! Chores: recurring jobs that light up on the bar when they are due
//! (plan.md 6.7).

use crate::tasks::{TaskStatus, parse_tasks};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One chore, configured in settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chore {
    pub name: String,
    /// A ticked task containing any of these (ignoring case) marks the chore
    /// done on that note's day.
    pub keywords: Vec<String>,
    /// The lamp appears once this many days have passed since it was done.
    pub show_after_days: u32,
    /// The lamp turns yellow once more than this many days have passed.
    pub overdue_after_days: u32,
}

impl Default for Chore {
    fn default() -> Self {
        Self {
            name: String::new(),
            keywords: Vec::new(),
            show_after_days: 7,
            overdue_after_days: 14,
        }
    }
}

/// Chore settings: the list and how far back to search daily notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChoreSettings {
    /// Days of daily notes searched before today (default 60).
    pub lookback_days: u32,
    /// Left out of the file when empty: `list = []` would clash with the
    /// `[[chores.list]]` blocks a user adds below it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub list: Vec<Chore>,
}

impl Default for ChoreSettings {
    /// No chores ship: chores are personal (AGENTS.md section 4).
    fn default() -> Self {
        Self {
            lookback_days: 60,
            list: Vec::new(),
        }
    }
}

impl ChoreSettings {
    /// About ten years of daily notes; more would make every check slow.
    pub const MAX_LOOKBACK_DAYS: u32 = 3660;

    /// Removes chores without a name, duplicates, and chores that would turn
    /// yellow before they appear. Returns a message for each.
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut issues = Vec::new();
        if self.lookback_days > Self::MAX_LOOKBACK_DAYS {
            issues.push(format!(
                "lookback_days {} is more than {}; using {}",
                self.lookback_days,
                Self::MAX_LOOKBACK_DAYS,
                Self::MAX_LOOKBACK_DAYS
            ));
            self.lookback_days = Self::MAX_LOOKBACK_DAYS;
        }
        let mut seen = BTreeSet::new();
        self.list.retain(|chore| {
            let name = chore.name.trim();
            if name.is_empty() {
                issues.push("a chore without a name was ignored".to_owned());
                false
            } else if !seen.insert(name.to_lowercase()) {
                issues.push(format!("a second chore named \"{name}\" was ignored"));
                false
            } else if chore.overdue_after_days < chore.show_after_days {
                issues.push(format!(
                    "chore \"{name}\": \"overdue after\" ({}) must not be less than \"show after\" ({}); it was ignored",
                    chore.overdue_after_days, chore.show_after_days
                ));
                false
            } else {
                true
            }
        });
        issues
    }
}

/// Whether a note has a ticked task containing one of the chore's keywords.
///
/// Behaviour from: original TodayTaskViewModel.HasMatchingCheckedTask
/// (case-insensitive substring match on ticked tasks). `[X]` now counts too.
pub fn done_in_note(chore: &Chore, note: &str) -> bool {
    let keywords: Vec<String> = chore
        .keywords
        .iter()
        .map(|k| k.trim().to_lowercase())
        .filter(|k| !k.is_empty())
        .collect();
    if keywords.is_empty() {
        return false;
    }
    parse_tasks(note)
        .iter()
        .filter(|task| task.status == TaskStatus::Done)
        .any(|task| {
            let text = task.text.to_lowercase();
            keywords.iter().any(|k| text.contains(k.as_str()))
        })
}

/// The most recent day the chore was done: in a daily note from `today` back
/// `lookback_days` days, or marked by hand (on or before `today`).
pub fn last_done(
    chore: &Chore,
    today: NaiveDate,
    lookback_days: u32,
    daily_notes: &BTreeMap<NaiveDate, String>,
    marked_done: &BTreeSet<NaiveDate>,
) -> Option<NaiveDate> {
    let earliest = today
        .checked_sub_days(chrono::Days::new(u64::from(lookback_days)))
        .unwrap_or(NaiveDate::MIN);
    let from_notes = daily_notes
        .range(earliest..=today)
        .rev()
        .find(|(_, note)| done_in_note(chore, note))
        .map(|(date, _)| *date);
    let by_hand = marked_done.range(..=today).next_back().copied();
    from_notes.max(by_hand)
}

/// How a chore's lamp looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoreState {
    /// Not due yet: no lamp.
    Hidden,
    /// Due: a normal lamp.
    Due,
    /// Overdue or never done: a yellow lamp.
    Overdue,
}

/// A chore's state and the days since it was last done (`None`: never).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChoreStatus {
    pub state: ChoreState,
    pub days_since: Option<u32>,
}

impl ChoreStatus {
    /// Behaviour from: original TodayTaskViewModel.UpdateWarningIndicators
    /// (shown at "show after" days or more, highlighted at more than "overdue
    /// after"). Fixes the original's `9999 days ago` for chores never done.
    pub fn new(chore: &Chore, last_done: Option<NaiveDate>, today: NaiveDate) -> Self {
        let days_since = last_done
            .map(|date| u32::try_from((today - date).num_days().max(0)).unwrap_or(u32::MAX));
        let state = match days_since {
            None => ChoreState::Overdue,
            Some(days) if days < chore.show_after_days => ChoreState::Hidden,
            Some(days) if days > chore.overdue_after_days => ChoreState::Overdue,
            Some(_) => ChoreState::Due,
        };
        Self { state, days_since }
    }

    /// The lamp's tooltip, for example `Last done 9 days ago`.
    pub fn tooltip(&self) -> String {
        match self.days_since {
            None => "Never done".to_owned(),
            Some(0) => "Last done today".to_owned(),
            Some(1) => "Last done yesterday".to_owned(),
            Some(days) => format!("Last done {days} days ago"),
        }
    }
}

/// Chores marked done by hand, by chore name (`chores-done.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChoreHistory {
    pub done: BTreeMap<String, BTreeSet<NaiveDate>>,
}

impl ChoreHistory {
    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    pub fn mark_done(&mut self, chore: &str, date: NaiveDate) {
        self.done.entry(chore.to_owned()).or_default().insert(date);
    }

    /// The dates a chore was marked done (empty if never).
    pub fn dates(&self, chore: &str) -> BTreeSet<NaiveDate> {
        self.done.get(chore).cloned().unwrap_or_default()
    }

    /// Whether the chore was marked done by hand on `date`.
    pub fn is_marked(&self, chore: &str, date: NaiveDate) -> bool {
        self.done
            .get(chore)
            .is_some_and(|dates| dates.contains(&date))
    }

    /// Removes a mark made by hand (for example one clicked by mistake).
    pub fn unmark(&mut self, chore: &str, date: NaiveDate) {
        if let Some(dates) = self.done.get_mut(chore) {
            dates.remove(&date);
            if dates.is_empty() {
                self.done.remove(chore);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn plants() -> Chore {
        Chore {
            name: "Water plants".into(),
            keywords: vec!["water the plants".into(), " Plants ".into()],
            show_after_days: 3,
            overdue_after_days: 5,
        }
    }

    #[test]
    fn matches_ticked_tasks_by_keyword() {
        let chore = plants();
        assert!(done_in_note(
            &chore,
            "- [x] Water the PLANTS on the balcony"
        ));
        assert!(done_in_note(&chore, "    - [X] repot plants"));
        assert!(!done_in_note(&chore, "- [ ] water the plants"));
        assert!(!done_in_note(&chore, "Watered the plants today"));
        assert!(!done_in_note(&chore, "- [x] tidy desk"));
        let no_keywords = Chore {
            keywords: vec![" ".into()],
            ..plants()
        };
        assert!(!done_in_note(&no_keywords, "- [x] anything"));
    }

    #[test]
    fn last_done_uses_notes_in_range_and_manual_marks() {
        let chore = plants();
        let today = date(2026, 12, 7);
        let mut notes = BTreeMap::new();
        notes.insert(date(2026, 10, 1), "- [x] water the plants".to_owned());
        notes.insert(date(2026, 12, 1), "- [x] water the plants".to_owned());
        notes.insert(date(2026, 12, 2), "- [ ] water the plants".to_owned());
        notes.insert(date(2026, 12, 8), "- [x] water the plants".to_owned());
        let none = BTreeSet::new();

        assert_eq!(
            last_done(&chore, today, 60, &notes, &none),
            Some(date(2026, 12, 1))
        );
        assert_eq!(last_done(&chore, today, 5, &notes, &none), None);

        let marked = BTreeSet::from([date(2026, 12, 4), date(2026, 12, 9)]);
        assert_eq!(
            last_done(&chore, today, 60, &notes, &marked),
            Some(date(2026, 12, 4))
        );
        assert_eq!(
            last_done(&chore, today, 0, &BTreeMap::new(), &marked),
            Some(date(2026, 12, 4))
        );
    }

    #[test]
    fn lamp_states() {
        let chore = plants();
        let today = date(2026, 12, 10);
        let status = |days: u64| {
            ChoreStatus::new(
                &chore,
                today.checked_sub_days(chrono::Days::new(days)),
                today,
            )
        };
        assert_eq!(status(2).state, ChoreState::Hidden);
        assert_eq!(status(3).state, ChoreState::Due);
        assert_eq!(status(5).state, ChoreState::Due);
        assert_eq!(status(6).state, ChoreState::Overdue);
        assert_eq!(status(6).tooltip(), "Last done 6 days ago");
        assert_eq!(status(0).tooltip(), "Last done today");
        assert_eq!(status(1).tooltip(), "Last done yesterday");

        let never = ChoreStatus::new(&chore, None, today);
        assert_eq!(never.state, ChoreState::Overdue);
        assert_eq!(never.tooltip(), "Never done");
    }

    #[test]
    fn sanitize_drops_bad_chores() {
        let mut settings = ChoreSettings {
            lookback_days: 99_999,
            list: vec![
                plants(),
                Chore::default(),
                Chore {
                    name: "water PLANTS".into(),
                    ..plants()
                },
                Chore {
                    name: "Backwards".into(),
                    show_after_days: 10,
                    overdue_after_days: 2,
                    ..Chore::default()
                },
            ],
        };
        let issues = settings.sanitize();
        assert_eq!(issues.len(), 4);
        assert_eq!(settings.list, vec![plants()]);
        assert_eq!(settings.lookback_days, ChoreSettings::MAX_LOOKBACK_DAYS);
    }

    #[test]
    fn empty_list_is_left_out_so_users_can_add_blocks() {
        let text = toml::to_string(&ChoreSettings::default()).unwrap();
        assert!(!text.contains("list"), "{text}");
        let added = format!(
            "{text}
[[list]]
name = \"Plants\"
"
        );
        let settings: ChoreSettings = toml::from_str(&added).unwrap();
        assert_eq!(settings.list.len(), 1);
    }

    #[test]
    fn history_round_trips() {
        let mut history = ChoreHistory::default();
        history.mark_done("Water plants", date(2026, 12, 7));
        history.mark_done("Water plants", date(2026, 12, 1));
        history.mark_done("Water plants", date(2026, 12, 7));
        let text = history.to_toml().unwrap();
        assert_eq!(ChoreHistory::from_toml(&text).unwrap(), history);
        assert_eq!(history.dates("Water plants").len(), 2);
        assert!(history.dates("Unknown").is_empty());
        assert!(history.is_marked("Water plants", date(2026, 12, 1)));
        history.unmark("Water plants", date(2026, 12, 1));
        history.unmark("Water plants", date(2026, 12, 7));
        history.unmark("Unknown", date(2026, 12, 7));
        assert_eq!(history, ChoreHistory::default());
        assert_eq!(
            ChoreHistory::from_toml("").unwrap(),
            ChoreHistory::default()
        );
    }
}
