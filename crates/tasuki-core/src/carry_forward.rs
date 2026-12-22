//! Carrying unfinished tasks forward (plan.md 6.15).
//!
//! When a period ends, the open tasks left in its note are copied, with
//! their subtasks, to the end of the next longer period's current note (a
//! day's to this week's, a week's to this month's, and so on; the longest
//! period turned on carries into its own next note). In the old note they
//! are marked `[>]`, the bullet-journal sign for a task moved on, so the
//! note still shows what was planned and they are never carried twice.

use crate::moment::WeekRule;
use crate::notes::{NotesSettings, Period};
use crate::task_edit::{self, Block, EditError, TaskRef};
use crate::tasks::{TaskStatus, parse_tasks, set_task_mark};
use chrono::NaiveDate;

/// The mark a carried task gets in the note it was carried from.
pub const CARRIED: char = '>';

/// At most this many ended notes of one period are looked at in one go
/// (a year of daily notes).
const MAX_ENDED: usize = 366;

/// The period whose current note gets `period`'s open tasks when one of its
/// notes ends: the next longer period that is turned on, or `period` itself
/// when it is the longest. `None` when `period` is turned off.
pub fn target_period(settings: &NotesSettings, period: Period) -> Option<Period> {
    if !settings.period(period).enabled {
        return None;
    }
    Period::ALL
        .into_iter()
        .filter(|&longer| longer > period && settings.period(longer).enabled)
        .chain(std::iter::once(period))
        .next()
}

/// The first days of the `period`s that have ended since `last` (the last
/// day tasks were carried for), up to `today`: from the period containing
/// `last` to the one before the period containing `today`. Oldest first, at
/// most a year of daily notes.
pub fn ended(period: Period, last: NaiveDate, today: NaiveDate, rule: WeekRule) -> Vec<NaiveDate> {
    let stop = period.start(today, rule);
    let mut start = period.start(last, rule);
    let mut starts = Vec::new();
    while start < stop && starts.len() < MAX_ENDED {
        starts.push(start);
        match period.shift(start, 1, rule) {
            Some(next) => start = next,
            None => break,
        }
    }
    starts
}

/// The open tasks taken from a note to be carried forward.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carried {
    /// The note with the carried tasks marked `[>]`.
    pub source: String,
    /// Each carried task with its subtree, in note order, for
    /// [`task_edit::insert_block`] in the next note.
    pub blocks: Vec<Block>,
    /// How many open tasks were carried, subtasks included.
    pub open: usize,
}

/// Works out what to carry forward from a note that has ended. `None` when
/// it has no open tasks to carry.
///
/// Each open task is carried with its whole subtree (done subtasks
/// included, so the next note shows how far it got). An open task under a
/// done one is carried on its own; one under a task with another mark (for
/// example `[-]` cancelled, or already `[>]`) stays.
pub fn carry_out(content: &str) -> Result<Option<Carried>, EditError> {
    let tasks = parse_tasks(content);
    let mut source = content.to_owned();
    let mut blocks = Vec::new();
    let mut open = 0;
    // The end of the last carried subtree: tasks before it went with it.
    let mut covered_until = 0;
    // Indentation and status of each enclosing task, outermost first.
    let mut ancestors: Vec<(usize, TaskStatus)> = Vec::new();
    for task in &tasks {
        while ancestors
            .last()
            .is_some_and(|&(indent, _)| indent >= task.indent)
        {
            ancestors.pop();
        }
        let set_aside = ancestors
            .iter()
            .any(|&(_, status)| matches!(status, TaskStatus::Other(_)));
        ancestors.push((task.indent, task.status));
        if task.line < covered_until || set_aside || task.status != TaskStatus::Open {
            continue;
        }
        let (block, range) = task_edit::copy_task(content, &TaskRef::from(task))?;
        for inner in tasks
            .iter()
            .filter(|inner| range.contains(&inner.line) && inner.status == TaskStatus::Open)
        {
            // Only this line's mark changes, so the other lines stay as read.
            source = set_task_mark(&source, inner.line, &inner.raw, CARRIED)
                .map_err(|_| EditError::LineChanged { line: inner.line })?;
            open += 1;
        }
        covered_until = range.end;
        blocks.push(block);
    }
    Ok((!blocks.is_empty()).then_some(Carried {
        source,
        blocks,
        open,
    }))
}

const STATE_KEY: &str = "last_day";
const STATE_DATE: &str = "%Y-%m-%d";

/// Reads `carry-forward.toml`: the last day tasks were carried for.
pub fn read_state(text: &str) -> Option<NaiveDate> {
    let table: toml::Table = text.parse().ok()?;
    let day = table.get(STATE_KEY)?.as_str()?;
    NaiveDate::parse_from_str(day, STATE_DATE).ok()
}

/// The text of `carry-forward.toml` for `last_day`.
pub fn write_state(last_day: NaiveDate) -> String {
    format!("{STATE_KEY} = \"{}\"\n", last_day.format(STATE_DATE))
}

/// Returns `content` with the carried `blocks` added after its last task.
pub fn carry_in(content: &str, blocks: &[Block]) -> Result<String, EditError> {
    blocks.iter().try_fold(content.to_owned(), |text, block| {
        task_edit::insert_block(&text, &task_edit::Placement::End, block)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn state_round_trips() {
        let day = date(2026, 12, 21);
        assert_eq!(write_state(day), "last_day = \"2026-12-21\"\n");
        assert_eq!(read_state(&write_state(day)), Some(day));
        assert_eq!(read_state("last_day = \"yesterday\""), None);
        assert_eq!(read_state("not toml ="), None);
    }

    #[test]
    fn tasks_go_to_the_next_longer_period_turned_on() {
        let mut settings = NotesSettings::default();
        // Quarters are off by default.
        assert_eq!(target_period(&settings, Period::Day), Some(Period::Week));
        assert_eq!(target_period(&settings, Period::Month), Some(Period::Year));
        assert_eq!(target_period(&settings, Period::Quarter), None);
        // The longest carries into its own next note.
        assert_eq!(target_period(&settings, Period::Year), Some(Period::Year));
        settings.quarter.enabled = true;
        settings.week.enabled = false;
        assert_eq!(target_period(&settings, Period::Day), Some(Period::Month));
        assert_eq!(
            target_period(&settings, Period::Month),
            Some(Period::Quarter)
        );
        settings.year.enabled = false;
        assert_eq!(
            target_period(&settings, Period::Quarter),
            Some(Period::Quarter)
        );
    }

    #[test]
    fn ended_periods_run_from_the_last_day_to_before_today() {
        let rule = WeekRule::default();
        assert!(ended(Period::Day, date(2026, 12, 22), date(2026, 12, 22), rule).is_empty());
        assert_eq!(
            ended(Period::Day, date(2026, 12, 21), date(2026, 12, 22), rule),
            vec![date(2026, 12, 21)]
        );
        assert_eq!(
            ended(Period::Day, date(2026, 12, 19), date(2026, 12, 22), rule),
            vec![date(2026, 12, 19), date(2026, 12, 20), date(2026, 12, 21)]
        );
        // Weeks start on Sunday by default: 20 December 2026 is one.
        assert!(ended(Period::Week, date(2026, 12, 21), date(2026, 12, 26), rule).is_empty());
        assert_eq!(
            ended(Period::Week, date(2026, 12, 19), date(2026, 12, 20), rule),
            vec![date(2026, 12, 13)]
        );
        assert_eq!(
            ended(Period::Year, date(2026, 12, 31), date(2027, 1, 1), rule),
            vec![date(2026, 1, 1)]
        );
        // A clock set back finds nothing ended.
        assert!(ended(Period::Day, date(2026, 12, 22), date(2026, 12, 1), rule).is_empty());
        assert_eq!(
            ended(Period::Day, date(2020, 1, 1), date(2026, 1, 1), rule).len(),
            MAX_ENDED
        );
    }

    #[test]
    fn open_tasks_are_copied_and_marked() {
        let note = "\
# Monday
- [ ] Write report
\t- [x] Outline
\t- [ ] Draft
\t\tnotes under the draft
- [x] Shopping
\t- [ ] Forgot milk
- [-] Cancelled
\t- [ ] Not carried
- [ ] Call back
";
        let carried = carry_out(note).unwrap().unwrap();
        assert_eq!(carried.open, 4);
        assert_eq!(carried.blocks.len(), 3);
        assert_eq!(
            carried.source,
            "\
# Monday
- [>] Write report
\t- [x] Outline
\t- [>] Draft
\t\tnotes under the draft
- [x] Shopping
\t- [>] Forgot milk
- [-] Cancelled
\t- [ ] Not carried
- [>] Call back
"
        );
        let week = carry_in("# Week\n- [ ] Existing\n\nSome text\n", &carried.blocks).unwrap();
        assert_eq!(
            week,
            "\
# Week
- [ ] Existing
- [ ] Write report
\t- [x] Outline
\t- [ ] Draft
\t\tnotes under the draft
- [ ] Forgot milk
- [ ] Call back

Some text
"
        );
        // Carrying again finds nothing left.
        assert_eq!(carry_out(&carried.source).unwrap(), None);
    }

    #[test]
    fn notes_without_open_tasks_carry_nothing() {
        assert_eq!(carry_out("").unwrap(), None);
        assert_eq!(carry_out("- [x] done\n- [>] moved\ntext\n").unwrap(), None);
    }

    #[test]
    fn carried_tasks_take_the_next_notes_indentation() {
        let carried = carry_out("- [ ] A\r\n\t- [ ] B\r\n").unwrap().unwrap();
        assert_eq!(carried.source, "- [>] A\r\n\t- [>] B\r\n");
        assert_eq!(
            carry_in("* [ ] W\r\n  * [ ] W1\r\n", &carried.blocks).unwrap(),
            "* [ ] W\r\n  * [ ] W1\r\n- [ ] A\r\n  - [ ] B\r\n"
        );
        assert_eq!(
            carry_in("", &carried.blocks).unwrap(),
            "- [ ] A\n\t- [ ] B\n"
        );
    }
}
