//! The task panel: settings, and which tasks it lists (plan.md 6.8).

use crate::tasks::{Task, TaskStatus};
use serde::{Deserialize, Serialize};

/// Task panel settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskPanelSettings {
    /// Width in logical pixels (scaled by the monitor's DPI).
    pub width: u32,
    /// Leave ticked tasks (and everything nested under them) out.
    pub hide_done: bool,
}

impl TaskPanelSettings {
    pub const MIN_WIDTH: u32 = 200;
    pub const MAX_WIDTH: u32 = 1200;

    /// Clamps out-of-range values, returning a message for each.
    pub fn sanitize(&mut self) -> Vec<String> {
        let mut issues = Vec::new();
        if !(Self::MIN_WIDTH..=Self::MAX_WIDTH).contains(&self.width) {
            let clamped = self.width.clamp(Self::MIN_WIDTH, Self::MAX_WIDTH);
            issues.push(format!(
                "width {} is outside {} to {}; using {clamped}",
                self.width,
                Self::MIN_WIDTH,
                Self::MAX_WIDTH
            ));
            self.width = clamped;
        }
        issues
    }
}

impl Default for TaskPanelSettings {
    fn default() -> Self {
        Self {
            width: 360,
            hide_done: false,
        }
    }
}

/// A task as the panel lists it: nesting depth (0 for top level) and the
/// task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listed<'a> {
    pub depth: usize,
    pub task: &'a Task,
}

/// The tasks to list, with their nesting depth worked out from indentation:
/// a task is nested under the nearest task above it that is indented less.
/// With `hide_done`, done tasks are left out with everything nested under
/// them.
pub fn listed_tasks(tasks: &[Task], hide_done: bool) -> Vec<Listed<'_>> {
    let mut listed = Vec::new();
    // Indentation of each open ancestor, outermost first.
    let mut ancestors: Vec<usize> = Vec::new();
    // While set, tasks indented more than this are skipped.
    let mut hidden_below: Option<usize> = None;
    for task in tasks {
        if let Some(indent) = hidden_below {
            if task.indent > indent {
                continue;
            }
            hidden_below = None;
        }
        while ancestors
            .last()
            .is_some_and(|&indent| indent >= task.indent)
        {
            ancestors.pop();
        }
        if hide_done && task.status == TaskStatus::Done {
            hidden_below = Some(task.indent);
            continue;
        }
        listed.push(Listed {
            depth: ancestors.len(),
            task,
        });
        ancestors.push(task.indent);
    }
    listed
}

/// A row of the panel as dragging sees it: its nesting depth, and whether it
/// is folded (its subtasks hidden).
pub type RowShape = (usize, bool);

/// The nesting depths a dragged task may take when dropped into `slot`, the
/// gap before `rows[slot]` (`rows` without the dragged task and its
/// subtree). At most one level below the row above (none under a folded
/// row, whose subtasks are out of sight), and no shallower than the row
/// below, which would otherwise end up nested under the dropped task.
pub fn drop_depths(rows: &[RowShape], slot: usize) -> (usize, usize) {
    let slot = slot.min(rows.len());
    let above = slot.checked_sub(1).map(|i| rows[i]);
    let max = above.map_or(0, |(depth, folded)| depth + usize::from(!folded));
    let min = rows.get(slot).map_or(0, |&(depth, _)| depth).min(max);
    (min, max)
}

/// Where a dropped task goes, by index into the rows given to [`drop_at`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropAt {
    /// The list is empty: after everything in the note.
    End,
    Before(usize),
    /// The first subtask of that row.
    FirstChildOf(usize),
    /// Just after that row and its subtree.
    After(usize),
}

/// Turns a drop into `slot` at nesting `depth` (clamped by [`drop_depths`])
/// into a place relative to a row.
pub fn drop_at(rows: &[RowShape], slot: usize, depth: usize) -> DropAt {
    let slot = slot.min(rows.len());
    let (min, max) = drop_depths(rows, slot);
    let depth = depth.clamp(min, max);
    let Some(above) = slot.checked_sub(1) else {
        return if rows.is_empty() {
            DropAt::End
        } else {
            DropAt::Before(0)
        };
    };
    if depth > rows[above].0 {
        return DropAt::FirstChildOf(above);
    }
    // Depth only grows a level at a time going down, so going up the first
    // row this shallow is the one to follow.
    let sibling = (0..=above).rev().find(|&i| rows[i].0 <= depth).unwrap_or(0);
    DropAt::After(sibling)
}

/// The nesting depth of a new task being typed into `slot`, after Tab
/// (`deeper`) or Shift+Tab, as Obsidian indents list items: one level at a
/// time, at most one level below the row above, and no shallower than the
/// row below (the same limits as dropping a dragged task there).
pub fn indent_new_task(rows: &[RowShape], slot: usize, depth: usize, deeper: bool) -> usize {
    let (min, max) = drop_depths(rows, slot);
    let wanted = if deeper {
        depth + 1
    } else {
        depth.saturating_sub(1)
    };
    wanted.clamp(min, max)
}

/// The row a task put into `slot` at `depth` is nested under: the nearest
/// row above it that is shallower. `None` at the top level.
pub fn parent_row(rows: &[RowShape], slot: usize, depth: usize) -> Option<usize> {
    let slot = slot.min(rows.len());
    (0..slot).rev().find(|&i| rows[i].0 < depth)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::parse_tasks;

    // A, A1, A1a, B (folded), C
    const ROWS: [RowShape; 5] = [(0, false), (1, false), (2, false), (0, true), (0, false)];

    #[test]
    fn drop_depths_follow_the_rows_around_the_gap() {
        assert_eq!(drop_depths(&ROWS, 0), (0, 0));
        assert_eq!(drop_depths(&ROWS, 1), (1, 1));
        assert_eq!(drop_depths(&ROWS, 3), (0, 3));
        // Under a folded row: not inside it.
        assert_eq!(drop_depths(&ROWS, 4), (0, 0));
        assert_eq!(drop_depths(&ROWS, 5), (0, 1));
        assert_eq!(drop_depths(&[], 0), (0, 0));
    }

    #[test]
    fn drops_become_places_next_to_rows() {
        assert_eq!(drop_at(&ROWS, 0, 3), DropAt::Before(0));
        assert_eq!(drop_at(&ROWS, 1, 0), DropAt::FirstChildOf(0));
        assert_eq!(drop_at(&ROWS, 3, 3), DropAt::FirstChildOf(2));
        assert_eq!(drop_at(&ROWS, 3, 2), DropAt::After(2));
        assert_eq!(drop_at(&ROWS, 3, 1), DropAt::After(1));
        assert_eq!(drop_at(&ROWS, 3, 0), DropAt::After(0));
        assert_eq!(drop_at(&ROWS, 4, 1), DropAt::After(3));
        assert_eq!(drop_at(&ROWS, 5, 1), DropAt::FirstChildOf(4));
        assert_eq!(drop_at(&ROWS, 9, 0), DropAt::After(4));
        assert_eq!(drop_at(&[], 0, 2), DropAt::End);
    }

    #[test]
    fn tab_nests_a_new_task_a_level_at_a_time() {
        // At the end, after C (depth 0): one level in at most.
        assert_eq!(indent_new_task(&ROWS, 5, 0, true), 1);
        assert_eq!(indent_new_task(&ROWS, 5, 1, true), 1);
        assert_eq!(indent_new_task(&ROWS, 5, 1, false), 0);
        assert_eq!(indent_new_task(&ROWS, 5, 0, false), 0);
        // Between A1a (depth 2) and B: anywhere from 0 to 3.
        assert_eq!(indent_new_task(&ROWS, 3, 2, true), 3);
        assert_eq!(indent_new_task(&ROWS, 3, 3, true), 3);
        // Between A and A1: no shallower than A1, so Shift+Tab stays.
        assert_eq!(indent_new_task(&ROWS, 1, 1, false), 1);
        // Not under a folded row.
        assert_eq!(indent_new_task(&ROWS, 4, 0, true), 0);
        assert_eq!(indent_new_task(&[], 0, 0, true), 0);
    }

    #[test]
    fn parents_are_the_nearest_shallower_row_above() {
        assert_eq!(parent_row(&ROWS, 3, 0), None);
        assert_eq!(parent_row(&ROWS, 3, 1), Some(0));
        assert_eq!(parent_row(&ROWS, 3, 2), Some(1));
        assert_eq!(parent_row(&ROWS, 3, 3), Some(2));
        assert_eq!(parent_row(&ROWS, 5, 1), Some(4));
        assert_eq!(parent_row(&ROWS, 9, 1), Some(4));
    }

    fn summary(note: &str, hide_done: bool) -> Vec<(usize, String)> {
        let tasks = parse_tasks(note);
        listed_tasks(&tasks, hide_done)
            .into_iter()
            .map(|l| (l.depth, l.task.text.clone()))
            .collect()
    }

    const NOTE: &str = "\
- [ ] A
    - [x] B
        - [ ] B1
    - [ ] C
  - [ ] D (two spaces: still under A)
- [x] E
- [ ] F
";

    #[test]
    fn depth_follows_indentation() {
        let all = summary(NOTE, false);
        let depths: Vec<usize> = all.iter().map(|(d, _)| *d).collect();
        assert_eq!(depths, vec![0, 1, 2, 1, 1, 0, 0]);
    }

    #[test]
    fn hiding_done_tasks_hides_their_subtrees() {
        let texts: Vec<String> = summary(NOTE, true).into_iter().map(|(_, t)| t).collect();
        assert_eq!(texts, vec!["A", "C", "D (two spaces: still under A)", "F"]);
    }

    #[test]
    fn deeper_first_task_is_still_top_level() {
        assert_eq!(
            summary("    - [ ] indented\n- [ ] top", false),
            vec![(0, "indented".to_owned()), (0, "top".to_owned())]
        );
    }

    #[test]
    fn sanitize_clamps_width() {
        let mut settings = TaskPanelSettings {
            width: 50,
            hide_done: true,
        };
        assert_eq!(settings.sanitize().len(), 1);
        assert_eq!(settings.width, TaskPanelSettings::MIN_WIDTH);
        assert!(settings.sanitize().is_empty());
    }
}
