//! Markdown tasks in notes: `- [ ] open` and `- [x] done` (plan.md 6.4,
//! 6.5, 6.8).
//!
//! A task line is optional indentation, a bullet (`-`, `*`, `+`, `•`, or a
//! number followed by `.` or `)`), optional spaces, then `[c]` and the task
//! text. `c` is a space (open), `x` or `X` (done), or another character
//! (another status, for example `-` or `/` used by some Obsidian themes).
//! Indentation counts a tab as four spaces. Lines in YAML front matter or
//! fenced code blocks are never tasks.

use std::fmt;

/// A task's checkbox state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    Open,
    Done,
    /// Any other character in the box.
    Other(char),
}

/// One task line in a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// Zero-based line number in the note.
    pub line: usize,
    /// Indentation width (a tab counts as four).
    pub indent: usize,
    pub status: TaskStatus,
    /// The task text, trimmed.
    pub text: String,
    /// The whole line as it was read, without its line ending. Pass it back to
    /// [`set_task_done`] so the change is only made if the line is unchanged.
    pub raw: String,
}

/// What a non-blank line is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum LineKind {
    Task {
        status: TaskStatus,
        text: String,
        /// Byte offset of the status character within the line.
        status_at: usize,
    },
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Line<'a> {
    number: usize,
    indent: usize,
    kind: LineKind,
    raw: &'a str,
}

/// Lines without their endings (`\n` or `\r\n`).
fn raw_lines(content: &str) -> impl Iterator<Item = &str> {
    content
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
}

/// The note's non-blank lines, classified, skipping front matter and marking
/// fenced code as non-task lines.
fn lines(content: &str) -> Vec<Line<'_>> {
    let mut result = Vec::new();
    let mut in_front_matter = false;
    let mut fence: Option<(char, usize)> = None;
    for (number, raw) in raw_lines(content).enumerate() {
        if number == 0 && raw.trim_end() == "---" {
            in_front_matter = true;
            continue;
        }
        if in_front_matter {
            if raw.trim_end() == "---" {
                in_front_matter = false;
            }
            continue;
        }
        let trimmed = raw.trim_start();
        if trimmed.is_empty() {
            continue;
        }
        let indent = indent_width(raw);
        let fence_marker = fence_marker(trimmed);
        let kind = match (fence, fence_marker) {
            (None, Some(marker)) => {
                fence = Some(marker);
                LineKind::Other
            }
            (Some((c, len)), Some((mc, mlen))) if c == mc && mlen >= len => {
                fence = None;
                LineKind::Other
            }
            (Some(_), _) => LineKind::Other,
            (None, None) => classify(raw),
        };
        result.push(Line {
            number,
            indent,
            kind,
            raw,
        });
    }
    result
}

/// A code fence opener or closer: three or more backticks or tildes.
fn fence_marker(trimmed: &str) -> Option<(char, usize)> {
    let c = trimmed.chars().next()?;
    if c != '`' && c != '~' {
        return None;
    }
    let len = trimmed.chars().take_while(|&next| next == c).count();
    (len >= 3).then_some((c, len))
}

/// The note's non-blank lines outside front matter, for
/// [`crate::task_edit`]: line number, indentation width, and whether it is a
/// task.
pub(crate) fn lines_for_edit(content: &str) -> Vec<(usize, usize, bool)> {
    lines(content)
        .into_iter()
        .map(|line| {
            let task = matches!(line.kind, LineKind::Task { .. });
            (line.number, line.indent, task)
        })
        .collect()
}

pub(crate) fn indent_width(line: &str) -> usize {
    line.chars()
        .take_while(|c| c.is_whitespace())
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum()
}

fn classify(raw: &str) -> LineKind {
    let start = raw.len() - raw.trim_start().len();
    let rest = &raw[start..];
    let after_bullet = if let Some(r) = rest.strip_prefix(['-', '*', '+', '•']) {
        r
    } else {
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        match rest[digits..].strip_prefix(['.', ')']) {
            Some(r) if digits > 0 => r,
            _ => return LineKind::Other,
        }
    };
    let after_space = after_bullet.trim_start();
    let Some(inside) = after_space.strip_prefix('[') else {
        return LineKind::Other;
    };
    let mut chars = inside.chars();
    let (Some(mark), Some(']')) = (chars.next(), chars.next()) else {
        return LineKind::Other;
    };
    let text = chars.as_str().trim();
    if text.is_empty() {
        return LineKind::Other;
    }
    let status = match mark {
        ' ' => TaskStatus::Open,
        'x' | 'X' => TaskStatus::Done,
        other => TaskStatus::Other(other),
    };
    LineKind::Task {
        status,
        text: text.to_owned(),
        status_at: raw.len() - inside.len(),
    }
}

/// All tasks in a note, in order.
pub fn parse_tasks(content: &str) -> Vec<Task> {
    lines(content)
        .into_iter()
        .filter_map(|line| match line.kind {
            LineKind::Task { status, text, .. } => Some(Task {
                line: line.number,
                indent: line.indent,
                status,
                text,
                raw: line.raw.to_owned(),
            }),
            LineKind::Other => None,
        })
        .collect()
}

/// The current task as text: [`current_task_chain`] joined with ` -> `, for
/// example `Write report -> Introduction -> Find sources`.
pub fn current_task(content: &str) -> Option<String> {
    current_task_chain(content).map(|chain| chain.join(" -> "))
}

/// The current task: the first open task with no indentation, followed by the
/// first open task at each deeper level beneath it.
///
/// Behaviour from: original TodayTaskViewModel.ExtractFirstUncheckedTask
/// (done tasks and other lines below the chain are skipped with everything
/// nested under them).
pub fn current_task_chain(content: &str) -> Option<Vec<String>> {
    let lines = lines(content);
    let is_open = |line: &Line<'_>| {
        matches!(
            line.kind,
            LineKind::Task {
                status: TaskStatus::Open,
                ..
            }
        )
    };
    let text = |line: &Line<'_>| match &line.kind {
        LineKind::Task { text, .. } => text.clone(),
        LineKind::Other => String::new(),
    };

    let first = lines
        .iter()
        .position(|line| line.indent == 0 && is_open(line))?;
    let mut chain = vec![text(&lines[first])];
    let mut level = lines[first].indent;
    let mut i = first + 1;
    while i < lines.len() {
        let line = &lines[i];
        if line.indent <= level {
            break;
        }
        if is_open(line) {
            chain.push(text(line));
            level = line.indent;
            i += 1;
        } else {
            let skipped = line.indent;
            i += 1;
            while i < lines.len() && lines[i].indent > skipped {
                i += 1;
            }
        }
    }
    Some(chain)
}

/// Why a task could not be ticked or unticked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToggleError {
    /// The note no longer has that line.
    LineMissing { line: usize },
    /// The line changed since it was read.
    LineChanged { line: usize },
    /// The line is not a task.
    NotATask { line: usize },
}

impl fmt::Display for ToggleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LineMissing { line } => write!(f, "line {} is no longer in the note", line + 1),
            Self::LineChanged { line } => {
                write!(f, "line {} changed since the note was read", line + 1)
            }
            Self::NotATask { line } => write!(f, "line {} is not a task", line + 1),
        }
    }
}

impl std::error::Error for ToggleError {}

/// Returns `content` with the task on `line` marked done (`[x]`) or open
/// (`[ ]`), changing nothing else. Fails if the line is no longer exactly
/// `expected_raw`, so an edit made in the meantime is never overwritten.
pub fn set_task_done(
    content: &str,
    line: usize,
    expected_raw: &str,
    done: bool,
) -> Result<String, ToggleError> {
    set_task_mark(content, line, expected_raw, if done { 'x' } else { ' ' })
}

/// Returns `content` with `mark` in the box of the task on `line` (for
/// example `>` for a task carried forward), changing nothing else. Fails as
/// [`set_task_done`] does.
pub fn set_task_mark(
    content: &str,
    line: usize,
    expected_raw: &str,
    mark: char,
) -> Result<String, ToggleError> {
    let mut offset = 0;
    let mut found = None;
    for (number, segment) in content.split('\n').enumerate() {
        if number == line {
            found = Some(segment.strip_suffix('\r').unwrap_or(segment));
            break;
        }
        offset += segment.len() + 1;
    }
    let raw = found.ok_or(ToggleError::LineMissing { line })?;
    if raw != expected_raw {
        return Err(ToggleError::LineChanged { line });
    }
    // Front matter and code fences need the whole note to recognise.
    let classified = lines(content)
        .into_iter()
        .find(|l| l.number == line)
        .map(|l| l.kind);
    let Some(LineKind::Task { status_at, .. }) = classified else {
        return Err(ToggleError::NotATask { line });
    };
    let at = offset + status_at;
    let mark_len = content[at..].chars().next().map_or(1, char::len_utf8);
    let mut result = String::with_capacity(content.len());
    result.push_str(&content[..at]);
    result.push(mark);
    result.push_str(&content[at + mark_len..]);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_task_syntax() {
        let note = "\
- [ ] dash
* [x] star
+ [X] plus
• [ ] bullet
1. [ ] numbered
2) [-] cancelled
-[ ] no space
\t- [ ] tabbed
    - [ ]   spaced text
- [ ]
- [] not a task
- plain bullet
[ ] no bullet
text - [ ] inside";
        let tasks = parse_tasks(note);
        let summary: Vec<_> = tasks
            .iter()
            .map(|t| (t.line, t.indent, t.status, t.text.as_str()))
            .collect();
        assert_eq!(
            summary,
            vec![
                (0, 0, TaskStatus::Open, "dash"),
                (1, 0, TaskStatus::Done, "star"),
                (2, 0, TaskStatus::Done, "plus"),
                (3, 0, TaskStatus::Open, "bullet"),
                (4, 0, TaskStatus::Open, "numbered"),
                (5, 0, TaskStatus::Other('-'), "cancelled"),
                (6, 0, TaskStatus::Open, "no space"),
                (7, 4, TaskStatus::Open, "tabbed"),
                (8, 4, TaskStatus::Open, "spaced text"),
            ]
        );
    }

    #[test]
    fn skips_front_matter_and_code_fences() {
        let note = "\
---
tags:
- [ ] not a task
---
- [ ] real
```
- [ ] code
~~~
- [ ] still code
```
- [ ] after";
        let texts: Vec<_> = parse_tasks(note).into_iter().map(|t| t.text).collect();
        assert_eq!(texts, vec!["real", "after"]);
    }

    #[test]
    fn handles_crlf() {
        let tasks = parse_tasks("- [ ] one\r\n- [x] two\r\n");
        assert_eq!(tasks[0].raw, "- [ ] one");
        assert_eq!(tasks[1].text, "two");
    }

    #[test]
    fn current_task_follows_the_first_open_chain() {
        let note = "\
# Today
- [x] Done already
- [ ] Write report
    - [x] Outline
        - [ ] hidden under a done task
    - [ ] Introduction

        - [ ] Find sources
        - [ ] Draft
    - [ ] Conclusion
- [ ] Next top-level task";
        assert_eq!(
            current_task(note).as_deref(),
            Some("Write report -> Introduction -> Find sources")
        );
    }

    #[test]
    fn current_task_skips_plain_lines_and_their_children() {
        let note = "\
- [ ] Parent
    Some notes
        - [ ] under the notes
    - [ ] Child";
        assert_eq!(current_task(note).as_deref(), Some("Parent -> Child"));
    }

    #[test]
    fn current_task_needs_a_top_level_open_task() {
        assert_eq!(current_task(""), None);
        assert_eq!(current_task("- [x] all done\n    - [ ] orphan"), None);
        assert_eq!(current_task("  - [ ] indented only"), None);
        assert_eq!(current_task("- [ ] solo").as_deref(), Some("solo"));
    }

    #[test]
    fn current_task_with_tabs() {
        let note = "- [ ] A\n\t- [ ] B\n\t\t- [ ] C";
        assert_eq!(current_task(note).as_deref(), Some("A -> B -> C"));
    }

    #[test]
    fn ticks_and_unticks_preserving_everything_else() {
        let note = "# Day\r\n- [ ] one\r\n    - [x] two\r\n";
        let tasks = parse_tasks(note);
        let ticked = set_task_done(note, tasks[0].line, &tasks[0].raw, true).unwrap();
        assert_eq!(ticked, "# Day\r\n- [x] one\r\n    - [x] two\r\n");
        let unticked = set_task_done(&ticked, tasks[1].line, &tasks[1].raw, false).unwrap();
        assert_eq!(unticked, "# Day\r\n- [x] one\r\n    - [ ] two\r\n");
    }

    #[test]
    fn ticks_other_statuses_and_unicode() {
        let note = "• [/] café ☕";
        let task = &parse_tasks(note)[0];
        assert_eq!(
            set_task_done(note, 0, &task.raw, true).unwrap(),
            "• [x] café ☕"
        );
    }

    #[test]
    fn refuses_changed_or_non_task_lines() {
        let note = "- [ ] one\nplain\n```\n- [ ] code\n```";
        assert_eq!(
            set_task_done(note, 0, "- [ ] uno", true),
            Err(ToggleError::LineChanged { line: 0 })
        );
        assert_eq!(
            set_task_done(note, 1, "plain", true),
            Err(ToggleError::NotATask { line: 1 })
        );
        assert_eq!(
            set_task_done(note, 3, "- [ ] code", true),
            Err(ToggleError::NotATask { line: 3 })
        );
        assert_eq!(
            set_task_done(note, 9, "", true),
            Err(ToggleError::LineMissing { line: 9 })
        );
    }
}
