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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::parse_tasks;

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
