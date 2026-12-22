//! Changing a note's tasks from the task panel: adding, moving and deleting
//! them (plan.md 6.8).
//!
//! A task is edited together with its **subtree**: the task line and every
//! line after it that is indented more, up to the first non-blank line that
//! is not (blank lines inside are kept; blank lines at the end are not part
//! of it). Every edit names the tasks it touches by line number and the line
//! as it was read ([`TaskRef`]), and fails if the note changed meanwhile, as
//! ticking does ([`crate::tasks::set_task_done`]).
//!
//! Everything outside the lines added, moved or removed is left byte for
//! byte as it was, including line endings.

use crate::tasks::{Task, lines_for_edit};
use std::fmt;

/// A task as the panel read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRef {
    /// Zero-based line number.
    pub line: usize,
    /// The whole line as read, without its line ending.
    pub raw: String,
}

impl From<&Task> for TaskRef {
    fn from(task: &Task) -> Self {
        Self {
            line: task.line,
            raw: task.raw.clone(),
        }
    }
}

/// Where a task goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placement {
    /// After the note's last top-level task and everything under it; in a
    /// note without tasks, at the end.
    End,
    /// Just before the task, at its indentation.
    Before(TaskRef),
    /// After the task and its subtree, at its indentation (its next
    /// sibling).
    After(TaskRef),
    /// Straight after the task's line, one level deeper (its first subtask).
    FirstChildOf(TaskRef),
}

/// Why an edit was refused. Nothing is changed when one is returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// The note no longer has that line.
    LineMissing { line: usize },
    /// The line changed since it was read.
    LineChanged { line: usize },
    /// The line is not a task.
    NotATask { line: usize },
    /// A task cannot be moved into its own subtree.
    IntoItself,
    /// New tasks need some text, on one line.
    BadText,
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LineMissing { line } => write!(f, "line {} is no longer in the note", line + 1),
            Self::LineChanged { line } => {
                write!(f, "line {} changed since the note was read", line + 1)
            }
            Self::NotATask { line } => write!(f, "line {} is not a task", line + 1),
            Self::IntoItself => write!(f, "a task cannot be moved under itself"),
            Self::BadText => write!(f, "a task needs text on a single line"),
        }
    }
}

impl std::error::Error for EditError {}

/// Lines taken out of a note to be put in another one: a task and its
/// subtree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// The lines, without line endings.
    lines: Vec<String>,
    /// The first line's indentation width; the others keep theirs relative
    /// to it.
    indent: usize,
    /// The width of one nesting level in the note it came from, so a block
    /// moved from a note indented with tabs into one indented with two
    /// spaces keeps its levels, not its widths.
    step: usize,
}

/// Returns `content` with a new open task `text` at `placement`.
pub fn add_task(content: &str, placement: &Placement, text: &str) -> Result<String, EditError> {
    let text = text.trim();
    if text.is_empty() || text.contains(['\n', '\r']) {
        return Err(EditError::BadText);
    }
    let note = Note::new(content);
    let (at, indent) = note.resolve(placement)?;
    let bullet = note.bullet_near(placement);
    let block = Block {
        lines: vec![format!("{bullet} [ ] {text}")],
        indent: 0,
        step: 4,
    };
    Ok(note.splice(at, None, &note.reindent(&block, indent)))
}

/// Returns `content` without `task` and its subtree.
pub fn delete_task(content: &str, task: &TaskRef) -> Result<String, EditError> {
    let note = Note::new(content);
    let range = note.subtree(task)?;
    Ok(note.splice(range.start, Some(range), &[]))
}

/// Takes `task` and its subtree out of `content`, for [`insert_block`] in
/// another note. Returns the note without it, and the block.
pub fn take_task(content: &str, task: &TaskRef) -> Result<(String, Block), EditError> {
    let note = Note::new(content);
    let range = note.subtree(task)?;
    let block = note.block(range.clone());
    Ok((note.splice(range.start, Some(range), &[]), block))
}

/// Copies `task` and its subtree out of `content`, for [`insert_block`] in
/// another note, leaving `content` as it is. Returns the block and the lines
/// it was copied from.
pub fn copy_task(
    content: &str,
    task: &TaskRef,
) -> Result<(Block, std::ops::Range<usize>), EditError> {
    let note = Note::new(content);
    let range = note.subtree(task)?;
    Ok((note.block(range.clone()), range))
}

/// Returns `content` with `block` (from [`take_task`]) at `placement`,
/// re-indented to fit there.
pub fn insert_block(
    content: &str,
    placement: &Placement,
    block: &Block,
) -> Result<String, EditError> {
    let note = Note::new(content);
    let (at, indent) = note.resolve(placement)?;
    Ok(note.splice(at, None, &note.reindent(block, indent)))
}

/// Returns `content` with `task` and its subtree moved to `placement` in the
/// same note, re-indented to fit there.
pub fn move_task(
    content: &str,
    task: &TaskRef,
    placement: &Placement,
) -> Result<String, EditError> {
    let note = Note::new(content);
    let range = note.subtree(task)?;
    let (at, indent) = note.resolve(placement)?;
    let anchor = match placement {
        Placement::End => None,
        // Next to itself is allowed: it stays put, perhaps re-indented.
        Placement::Before(a) | Placement::After(a) => Some(a.line).filter(|&l| l != task.line),
        Placement::FirstChildOf(a) => Some(a.line),
    };
    if anchor.is_some_and(|line| range.contains(&line)) {
        return Err(EditError::IntoItself);
    }
    let moved = note.reindent(&note.block(range.clone()), indent);
    let mut segments: Vec<String> = Vec::with_capacity(note.segments.len());
    let keep = |from: usize, to: usize, out: &mut Vec<String>| {
        out.extend(note.segments[from..to].iter().map(|s| (*s).to_owned()));
    };
    if at <= range.start {
        keep(0, at, &mut segments);
        segments.extend(moved);
        keep(at, range.start, &mut segments);
        keep(range.end, note.segments.len(), &mut segments);
    } else {
        keep(0, range.start, &mut segments);
        keep(range.end, at, &mut segments);
        segments.extend(moved);
        keep(at, note.segments.len(), &mut segments);
    }
    Ok(note.join(segments))
}

/// A note split into lines for editing.
struct Note<'a> {
    content: &'a str,
    /// `content.split('\n')`: each line keeps a `\r` it ends with; a note
    /// ending in a line break has an empty last segment.
    segments: Vec<&'a str>,
    /// `\r\n` if the note uses it anywhere, else `\n`.
    crlf: bool,
    /// Tasks and other non-blank lines: (line, indent, is a task).
    lines: Vec<(usize, usize, bool)>,
    /// Indent with tabs (Obsidian's default) rather than spaces.
    tabs: bool,
    /// One nesting level in spaces, when not using tabs.
    step: usize,
}

impl<'a> Note<'a> {
    fn new(content: &'a str) -> Self {
        let segments: Vec<&str> = content.split('\n').collect();
        let lines = lines_for_edit(content);
        let indented: Vec<&str> = lines
            .iter()
            .filter(|&&(_, indent, task)| task && indent > 0)
            .map(|&(line, _, _)| segments[line])
            .collect();
        let tabs = indented.is_empty() || indented.iter().any(|line| line.starts_with('\t'));
        let step = lines
            .iter()
            .filter(|&&(_, indent, task)| task && indent > 0)
            .map(|&(_, indent, _)| indent)
            .min()
            .unwrap_or(4);
        Self {
            content,
            segments,
            crlf: content.contains("\r\n"),
            lines,
            tabs,
            step,
        }
    }

    fn text(&self, line: usize) -> Option<&'a str> {
        let segment = self.segments.get(line)?;
        Some(segment.strip_suffix('\r').unwrap_or(segment))
    }

    fn indent_of(&self, line: usize) -> usize {
        self.lines
            .iter()
            .find(|&&(number, _, _)| number == line)
            .map_or(0, |&(_, indent, _)| indent)
    }

    /// Checks `task` is still that task line.
    fn check(&self, task: &TaskRef) -> Result<(), EditError> {
        let line = task.line;
        // The empty segment after a final line break is not a line.
        let tail = self.content.ends_with('\n') && line + 1 == self.segments.len();
        let text = self
            .text(line)
            .filter(|_| !tail)
            .ok_or(EditError::LineMissing { line })?;
        if text != task.raw {
            return Err(EditError::LineChanged { line });
        }
        if !self
            .lines
            .iter()
            .any(|&(number, _, is_task)| number == line && is_task)
        {
            return Err(EditError::NotATask { line });
        }
        Ok(())
    }

    /// The lines of `task`'s subtree.
    fn subtree(&self, task: &TaskRef) -> Result<std::ops::Range<usize>, EditError> {
        self.check(task)?;
        Ok(self.subtree_of(task.line))
    }

    fn subtree_of(&self, line: usize) -> std::ops::Range<usize> {
        let indent = self.indent_of(line);
        let end = self
            .lines
            .iter()
            .skip_while(|&&(number, _, _)| number <= line)
            .take_while(|&&(_, other, _)| other > indent)
            .last()
            .map_or(line, |&(number, _, _)| number);
        line..end + 1
    }

    /// Where a placement puts new lines: the segment index to insert before,
    /// and the indentation width they get.
    fn resolve(&self, placement: &Placement) -> Result<(usize, usize), EditError> {
        match placement {
            Placement::End => {
                // The last task with no task above it indented less.
                let mut root = None;
                let mut ancestors: Vec<usize> = Vec::new();
                for &(line, indent, task) in &self.lines {
                    if !task {
                        continue;
                    }
                    while ancestors.last().is_some_and(|&a| a >= indent) {
                        ancestors.pop();
                    }
                    if ancestors.is_empty() {
                        root = Some((line, indent));
                    }
                    ancestors.push(indent);
                }
                Ok(match root {
                    Some((line, indent)) => (self.subtree_of(line).end, indent),
                    None => (self.end_of_text(), 0),
                })
            }
            Placement::Before(task) => {
                self.check(task)?;
                Ok((task.line, self.indent_of(task.line)))
            }
            Placement::After(task) => Ok((self.subtree(task)?.end, self.indent_of(task.line))),
            Placement::FirstChildOf(task) => {
                self.check(task)?;
                let indent = self.indent_of(task.line);
                // Line up with existing subtasks; otherwise one level in.
                let child = self
                    .lines
                    .iter()
                    .find(|&&(number, _, _)| number > task.line)
                    .filter(|&&(_, other, is_task)| is_task && other > indent)
                    .map_or(indent + self.unit(), |&(_, i, _)| i);
                Ok((task.line + 1, child))
            }
        }
    }

    /// The width of one nesting level.
    fn unit(&self) -> usize {
        if self.tabs { 4 } else { self.step }
    }

    /// The segment index after the last line of text.
    fn end_of_text(&self) -> usize {
        if self.content.is_empty() || self.content.ends_with('\n') {
            self.segments.len() - 1
        } else {
            self.segments.len()
        }
    }

    /// The bullet new tasks get: the one used by the task they go next to
    /// (or the note's first task), unless it is numbered.
    fn bullet_near(&self, placement: &Placement) -> char {
        let line = match placement {
            Placement::Before(task) | Placement::After(task) | Placement::FirstChildOf(task) => {
                Some(task.line)
            }
            Placement::End => self
                .lines
                .iter()
                .find(|&&(_, _, task)| task)
                .map(|&(line, _, _)| line),
        };
        line.and_then(|line| self.text(line))
            .and_then(|text| text.trim_start().chars().next())
            .filter(|c| matches!(c, '-' | '*' | '+'))
            .unwrap_or('-')
    }

    fn block(&self, range: std::ops::Range<usize>) -> Block {
        Block {
            indent: self.indent_of(range.start),
            step: self.unit(),
            lines: range
                .filter_map(|line| self.text(line))
                .map(str::to_owned)
                .collect(),
        }
    }

    /// The block's lines as segments for this note, its first line indented
    /// `indent` wide and the rest shifted with it. Blank lines stay blank.
    fn reindent(&self, block: &Block, indent: usize) -> Vec<String> {
        let ending = if self.crlf { "\r" } else { "" };
        block
            .lines
            .iter()
            .map(|line| {
                let body = line.trim_start();
                if body.is_empty() {
                    return ending.to_owned();
                }
                let relative = crate::tasks::indent_width(line).saturating_sub(block.indent);
                let width = indent + relative * self.unit() / block.step.max(1);
                let lead = if self.tabs {
                    format!("{}{}", "\t".repeat(width / 4), " ".repeat(width % 4))
                } else {
                    " ".repeat(width)
                };
                format!("{lead}{body}{ending}")
            })
            .collect()
    }

    /// Replaces `remove` (if any) with `insert`, which goes in at `at`.
    fn splice(
        &self,
        at: usize,
        remove: Option<std::ops::Range<usize>>,
        insert: &[String],
    ) -> String {
        let mut segments: Vec<String> = self.segments.iter().map(|s| (*s).to_owned()).collect();
        if let Some(range) = remove {
            segments.drain(range);
            return self.join(segments);
        }
        if at >= segments.len() {
            // After a last line with no line break: give it one.
            if let Some(last) = segments.last_mut()
                && self.crlf
            {
                last.push('\r');
            }
            segments.push(String::new());
            let at = segments.len() - 1;
            segments.splice(at..at, insert.iter().cloned());
        } else {
            segments.splice(at..at, insert.iter().cloned());
        }
        self.join(segments)
    }

    fn join(&self, mut segments: Vec<String>) -> String {
        // Removing the last lines of a note without a final line break can
        // leave the new last line with a stray `\r`.
        if !self.content.ends_with('\n')
            && let Some(last) = segments.last_mut()
            && last.ends_with('\r')
        {
            last.pop();
        }
        segments.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::parse_tasks;

    /// A reference to the task whose text is `text`.
    fn task(content: &str, text: &str) -> TaskRef {
        let tasks = parse_tasks(content);
        let found = tasks.iter().find(|t| t.text == text);
        TaskRef::from(found.unwrap_or_else(|| panic!("no task {text:?}")))
    }

    const NOTE: &str = "\
# Today
- [ ] A
\t- [x] A1
\t\tsome notes
\t- [ ] A2

- [ ] B
- [ ] C

## Later
Text.
";

    #[test]
    fn adds_at_the_end_of_the_task_list() {
        let added = add_task(NOTE, &Placement::End, "  New one ").unwrap();
        assert!(
            added.contains("- [ ] C\n- [ ] New one\n\n## Later"),
            "{added}"
        );
    }

    #[test]
    fn adds_after_the_last_top_level_task_with_its_subtasks() {
        let note = "- [ ] A\n- [ ] B\n    - [ ] B1\nEnd";
        assert_eq!(
            add_task(note, &Placement::End, "N").unwrap(),
            "- [ ] A\n- [ ] B\n    - [ ] B1\n- [ ] N\nEnd"
        );
    }

    #[test]
    fn adds_to_notes_without_tasks() {
        assert_eq!(add_task("", &Placement::End, "N").unwrap(), "- [ ] N\n");
        assert_eq!(
            add_task("# Day\n", &Placement::End, "N").unwrap(),
            "# Day\n- [ ] N\n"
        );
        assert_eq!(
            add_task("# Day", &Placement::End, "N").unwrap(),
            "# Day\n- [ ] N\n"
        );
        assert_eq!(
            add_task("# Day\r\nText", &Placement::End, "N").unwrap(),
            "# Day\r\nText\r\n- [ ] N\r\n"
        );
    }

    #[test]
    fn adds_subtasks_lined_up_with_existing_ones() {
        let parent = task(NOTE, "A");
        let added = add_task(NOTE, &Placement::FirstChildOf(parent), "A0").unwrap();
        assert!(
            added.contains("- [ ] A\n\t- [ ] A0\n\t- [x] A1\n"),
            "{added}"
        );

        let note = "* [ ] P\n  * [ ] Q\n";
        let added = add_task(note, &Placement::FirstChildOf(task(note, "Q")), "R").unwrap();
        assert_eq!(added, "* [ ] P\n  * [ ] Q\n    * [ ] R\n");
    }

    #[test]
    fn first_subtask_defaults_to_a_tab() {
        let note = "- [ ] P\n";
        let added = add_task(note, &Placement::FirstChildOf(task(note, "P")), "Q").unwrap();
        assert_eq!(added, "- [ ] P\n\t- [ ] Q\n");
    }

    #[test]
    fn numbered_bullets_are_not_copied() {
        let note = "1. [ ] one\n";
        assert_eq!(
            add_task(note, &Placement::End, "two").unwrap(),
            "1. [ ] one\n- [ ] two\n"
        );
    }

    #[test]
    fn refuses_bad_text_and_changed_anchors() {
        assert_eq!(
            add_task(NOTE, &Placement::End, "  "),
            Err(EditError::BadText)
        );
        assert_eq!(
            add_task(NOTE, &Placement::End, "a\nb"),
            Err(EditError::BadText)
        );
        let stale = TaskRef {
            line: 1,
            raw: "- [ ] Old A".into(),
        };
        assert_eq!(
            add_task(NOTE, &Placement::After(stale), "x"),
            Err(EditError::LineChanged { line: 1 })
        );
        let heading = TaskRef {
            line: 0,
            raw: "# Today".into(),
        };
        assert_eq!(
            delete_task(NOTE, &heading),
            Err(EditError::NotATask { line: 0 })
        );
        let gone = TaskRef {
            line: 40,
            raw: String::new(),
        };
        assert_eq!(
            delete_task(NOTE, &gone),
            Err(EditError::LineMissing { line: 40 })
        );
        // The empty "line" after the final line break is not a line.
        let tail = TaskRef {
            line: NOTE.split('\n').count() - 1,
            raw: String::new(),
        };
        assert!(matches!(
            delete_task(NOTE, &tail),
            Err(EditError::LineMissing { .. })
        ));
    }

    #[test]
    fn deletes_a_task_with_its_subtree() {
        let deleted = delete_task(NOTE, &task(NOTE, "A")).unwrap();
        assert_eq!(deleted, "# Today\n\n- [ ] B\n- [ ] C\n\n## Later\nText.\n");
        let deleted = delete_task(NOTE, &task(NOTE, "A1")).unwrap();
        assert!(deleted.contains("- [ ] A\n\t- [ ] A2\n"), "{deleted}");
    }

    #[test]
    fn deletes_the_last_line_without_a_line_break() {
        let note = "- [ ] A\r\n- [ ] B";
        assert_eq!(delete_task(note, &task(note, "B")).unwrap(), "- [ ] A");
        let note = "- [ ] A\r\n- [ ] B\r\n";
        assert_eq!(delete_task(note, &task(note, "B")).unwrap(), "- [ ] A\r\n");
    }

    #[test]
    fn moves_down_and_up_within_a_note() {
        let moved = move_task(NOTE, &task(NOTE, "A"), &Placement::After(task(NOTE, "C")));
        assert_eq!(
            moved.unwrap(),
            "# Today\n\n- [ ] B\n- [ ] C\n- [ ] A\n\t- [x] A1\n\t\tsome notes\n\t- [ ] A2\n\n## Later\nText.\n"
        );
        let moved = move_task(NOTE, &task(NOTE, "C"), &Placement::Before(task(NOTE, "A")));
        assert_eq!(
            moved.unwrap(),
            "# Today\n- [ ] C\n- [ ] A\n\t- [x] A1\n\t\tsome notes\n\t- [ ] A2\n\n- [ ] B\n\n## Later\nText.\n"
        );
    }

    #[test]
    fn moves_under_another_task_and_out_again() {
        let moved = move_task(
            NOTE,
            &task(NOTE, "A"),
            &Placement::FirstChildOf(task(NOTE, "B")),
        )
        .unwrap();
        assert_eq!(
            moved,
            "# Today\n\n- [ ] B\n\t- [ ] A\n\t\t- [x] A1\n\t\t\tsome notes\n\t\t- [ ] A2\n- [ ] C\n\n## Later\nText.\n"
        );
        // A subtask moved after its parent becomes its sibling.
        let out = move_task(NOTE, &task(NOTE, "A2"), &Placement::After(task(NOTE, "A"))).unwrap();
        assert!(out.contains("\t\tsome notes\n- [ ] A2\n\n- [ ] B"), "{out}");
    }

    #[test]
    fn moving_with_spaces_keeps_relative_indentation() {
        let note = "- [ ] A\n  - [ ] A1\n    - [ ] A1a\n- [ ] B\n";
        let moved = move_task(
            note,
            &task(note, "A1"),
            &Placement::FirstChildOf(task(note, "B")),
        )
        .unwrap();
        assert_eq!(moved, "- [ ] A\n- [ ] B\n  - [ ] A1\n    - [ ] A1a\n");
    }

    #[test]
    fn refuses_to_move_a_task_into_itself() {
        assert_eq!(
            move_task(
                NOTE,
                &task(NOTE, "A"),
                &Placement::FirstChildOf(task(NOTE, "A2"))
            ),
            Err(EditError::IntoItself)
        );
        // Where it already is: nothing changes.
        assert_eq!(
            move_task(NOTE, &task(NOTE, "B"), &Placement::Before(task(NOTE, "C"))).unwrap(),
            NOTE
        );
    }

    #[test]
    fn moves_between_notes_keeping_each_notes_style() {
        let week = "# Week\r\n- [ ] W\r\n  - [ ] W1\r\n";
        let (rest, block) = take_task(NOTE, &task(NOTE, "A")).unwrap();
        assert_eq!(rest, "# Today\n\n- [ ] B\n- [ ] C\n\n## Later\nText.\n");
        let moved = insert_block(week, &Placement::FirstChildOf(task(week, "W")), &block).unwrap();
        assert_eq!(
            moved,
            "# Week\r\n- [ ] W\r\n  - [ ] A\r\n    - [x] A1\r\n      some notes\r\n    - [ ] A2\r\n  - [ ] W1\r\n"
        );
    }

    #[test]
    fn keeps_blank_lines_inside_a_subtree() {
        let note = "- [ ] A\n    - [ ] A1\n\n    - [ ] A2\n- [ ] B\n";
        let moved = move_task(note, &task(note, "A"), &Placement::After(task(note, "B"))).unwrap();
        assert_eq!(moved, "- [ ] B\n- [ ] A\n    - [ ] A1\n\n    - [ ] A2\n");
    }

    #[test]
    fn code_blocks_and_front_matter_are_not_tasks() {
        let note = "---\n- [ ] x\n---\n```\n- [ ] code\n```\n";
        let code = TaskRef {
            line: 4,
            raw: "- [ ] code".into(),
        };
        assert_eq!(
            delete_task(note, &code),
            Err(EditError::NotATask { line: 4 })
        );
        assert_eq!(
            add_task(note, &Placement::End, "N").unwrap(),
            format!("{note}- [ ] N\n")
        );
    }
}
