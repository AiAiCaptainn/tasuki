//! Changing notes from the task panel: ticking, adding, moving and deleting
//! tasks, and undoing those changes (plan.md 6.8).
//!
//! Every change re-reads the note first and is refused if the lines it
//! touches are no longer as the panel read them; then nothing is written.
//! Undo is as careful: it puts a note back only if it is still exactly as
//! Tasuki left it.

use std::fmt;
use std::path::{Path, PathBuf};
use tasuki_core::carry_forward;
use tasuki_core::task_edit::{self, EditError, Placement, TaskRef};
use tasuki_core::tasks::set_task_done;

const BOM: &[u8] = b"\xEF\xBB\xBF";

/// A change the user made in the task panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskEdit {
    /// Tick (`done`) or untick a task.
    Toggle {
        path: PathBuf,
        task: TaskRef,
        done: bool,
    },
    Add {
        path: PathBuf,
        placement: Placement,
        text: String,
    },
    /// Delete a task with its subtasks.
    Delete { path: PathBuf, task: TaskRef },
    /// Move a task with its subtasks, within a note or to another one.
    Move {
        from: PathBuf,
        task: TaskRef,
        to: PathBuf,
        placement: Placement,
    },
}

/// Why a change was not (fully) made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// A short sentence for the panel.
    pub summary: &'static str,
    /// The particulars, for the log.
    pub detail: String,
}

impl Failure {
    pub fn new(summary: &'static str, detail: impl Into<String>) -> Self {
        Self {
            summary,
            detail: detail.into(),
        }
    }

    /// A refused edit: the note no longer matches what the panel showed,
    /// or the edit makes no sense.
    fn edit(path: &Path, error: &EditError) -> Self {
        let summary = match error {
            EditError::IntoItself => "A task cannot go under itself.",
            EditError::BadText => "A task needs some text.",
            EditError::LineMissing { .. }
            | EditError::LineChanged { .. }
            | EditError::NotATask { .. } => {
                "The note changed since it was shown, so nothing was written."
            }
        };
        Self::new(
            summary,
            format!("{}: {error}; nothing was written", path.display()),
        )
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

/// One note as Tasuki wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub path: PathBuf,
    bom: bool,
    before: String,
    /// The new text, without a byte-order mark.
    pub after: String,
    /// Tasuki created the note just before writing it, so undoing the
    /// change deletes it rather than leaving it behind (see
    /// [`Change::created`]).
    created: bool,
}

/// The notes a change wrote, in the order they were written. Kept for
/// undoing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub notes: Vec<Written>,
}

impl Change {
    /// Records that Tasuki created the note at `path` for this change, from
    /// its template, so that undoing the change deletes it again.
    pub fn created(&mut self, path: &Path) {
        for note in self.notes.iter_mut().filter(|note| note.path == path) {
            note.created = true;
        }
    }
}

/// Makes the change.
pub fn apply(edit: &TaskEdit) -> Result<Change, Failure> {
    let one = |written: Written| Change {
        notes: vec![written],
    };
    match edit {
        TaskEdit::Toggle { path, task, done } => edit_note(path, |content| {
            // Every reason it can fail means the line is not as it was.
            set_task_done(content, task.line, &task.raw, *done)
                .map_err(|_| EditError::LineChanged { line: task.line })
        })
        .map(one),
        TaskEdit::Add {
            path,
            placement,
            text,
        } => edit_note(path, |content| {
            task_edit::add_task(content, placement, text)
        })
        .map(one),
        TaskEdit::Delete { path, task } => {
            edit_note(path, |content| task_edit::delete_task(content, task)).map(one)
        }
        TaskEdit::Move {
            from,
            task,
            to,
            placement,
        } if from == to => edit_note(from, |content| {
            task_edit::move_task(content, task, placement)
        })
        .map(one),
        TaskEdit::Move {
            from,
            task,
            to,
            placement,
        } => move_between(from, task, to, placement),
    }
}

/// Puts back the notes `change` wrote, if each is still exactly as it left
/// it; otherwise writes nothing. A note Tasuki created for the change is
/// deleted. Returns the change that does that (whose `after` is the
/// restored text; deleted notes are left out).
pub fn undo(change: &Change) -> Result<Change, Failure> {
    let mut current = Vec::with_capacity(change.notes.len());
    for written in &change.notes {
        let note = read(&written.path)?;
        if note.text != written.after {
            return Err(Failure::new(
                "The note changed since, so this cannot be undone.",
                format!(
                    "{} changed since Tasuki wrote it; not undone",
                    written.path.display()
                ),
            ));
        }
        current.push(note);
    }
    // In reverse: a move between notes was added to its new note first, so
    // it goes back into the old one first, and a failure halfway leaves it
    // in both notes rather than neither.
    let mut notes = Vec::with_capacity(change.notes.len());
    for (written, note) in change.notes.iter().zip(current).rev() {
        if written.created {
            // Still exactly as Tasuki made and wrote it (checked above).
            std::fs::remove_file(&written.path).map_err(|error| {
                Failure::new(
                    "Could not delete the note made for this change.",
                    format!("could not delete {}: {error}", written.path.display()),
                )
            })?;
            tracing::info!(
                "deleted {}, made for the change undone",
                written.path.display()
            );
            continue;
        }
        write(&written.path, note.bom, &written.before)?;
        notes.push(Written {
            path: written.path.clone(),
            bom: note.bom,
            before: note.text,
            after: written.before.clone(),
            created: false,
        });
    }
    Ok(Change { notes })
}

/// Carries the open tasks of the note `from`, whose period has ended, to the
/// end of the note `to` and marks them `[>]` in `from` (plan.md 6.15).
/// `create_target` is called first if there is anything to carry, to make
/// sure `to` exists. As with a move, `to` is written first, so a failure in
/// between leaves the tasks open in both notes rather than lost. Returns how
/// many open tasks were carried.
pub fn carry_forward(
    from: &Path,
    to: &Path,
    create_target: impl FnOnce() -> std::io::Result<()>,
) -> Result<usize, Failure> {
    let source = read(from)?;
    let Some(carried) =
        carry_forward::carry_out(&source.text).map_err(|error| Failure::edit(from, &error))?
    else {
        return Ok(0);
    };
    create_target().map_err(|error| {
        Failure::new(
            "Could not create the note.",
            format!("could not create {}: {error}", to.display()),
        )
    })?;
    let target = read(to)?;
    let added = carry_forward::carry_in(&target.text, &carried.blocks)
        .map_err(|error| Failure::edit(to, &error))?;
    write(to, target.bom, &added)?;
    write(from, source.bom, &carried.source).map_err(|error| {
        Failure::new(
            "The tasks were copied to the next note but could not be marked here.",
            error.detail,
        )
    })?;
    Ok(carried.open)
}

/// Moves a task to another note. Both notes are checked before either is
/// written; the task is added to the new note before it is removed from the
/// old one, so a failure in between leaves it in both rather than neither.
fn move_between(
    from: &Path,
    task: &TaskRef,
    to: &Path,
    placement: &Placement,
) -> Result<Change, Failure> {
    let source = read(from)?;
    let target = read(to)?;
    let (rest, block) =
        task_edit::take_task(&source.text, task).map_err(|error| Failure::edit(from, &error))?;
    let moved = task_edit::insert_block(&target.text, placement, &block)
        .map_err(|error| Failure::edit(to, &error))?;
    write(to, target.bom, &moved)?;
    if let Err(error) = write(from, source.bom, &rest) {
        return Err(Failure::new(
            "The task was copied to the other note but could not be removed here.",
            error.detail,
        ));
    }
    Ok(Change {
        notes: vec![
            Written {
                path: to.to_owned(),
                bom: target.bom,
                before: target.text,
                after: moved,
                created: false,
            },
            Written {
                path: from.to_owned(),
                bom: source.bom,
                before: source.text,
                after: rest,
                created: false,
            },
        ],
    })
}

struct Note {
    bom: bool,
    text: String,
}

fn read(path: &Path) -> Result<Note, Failure> {
    let bytes = std::fs::read(path).map_err(|error| {
        Failure::new(
            "Could not read the note.",
            format!("could not read {}: {error}", path.display()),
        )
    })?;
    let (bom, body) = match bytes.strip_prefix(BOM) {
        Some(body) => (true, body),
        None => (false, bytes.as_slice()),
    };
    // Rewriting text that is not valid UTF-8 would damage it.
    let text = String::from_utf8(body.to_vec()).map_err(|_| {
        Failure::new(
            "The note is not UTF-8 text, so Tasuki leaves it alone.",
            format!("{} is not UTF-8 text, so it was left alone", path.display()),
        )
    })?;
    Ok(Note { bom, text })
}

fn write(path: &Path, bom: bool, text: &str) -> Result<(), Failure> {
    let mut out = Vec::with_capacity(text.len() + BOM.len());
    if bom {
        out.extend_from_slice(BOM);
    }
    out.extend_from_slice(text.as_bytes());
    // Written in place (not replaced) so editors watching the file see an
    // ordinary change.
    std::fs::write(path, out).map_err(|error| {
        Failure::new(
            "Could not save the note.",
            format!("could not write {}: {error}", path.display()),
        )
    })
}

/// Re-reads the note, applies `change` and writes the result.
fn edit_note(
    path: &Path,
    change: impl FnOnce(&str) -> Result<String, EditError>,
) -> Result<Written, Failure> {
    let note = read(path)?;
    let after = change(&note.text).map_err(|error| Failure::edit(path, &error))?;
    write(path, note.bom, &after)?;
    Ok(Written {
        path: path.to_owned(),
        bom: note.bom,
        before: note.text,
        after,
        created: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_note(name: &str, content: &[u8]) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/test-task-write");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    fn task(path: &Path, text: &str) -> TaskRef {
        let content = std::fs::read_to_string(path).unwrap();
        let tasks = tasuki_core::tasks::parse_tasks(content.trim_start_matches('\u{feff}'));
        TaskRef::from(tasks.iter().find(|t| t.text == text).unwrap())
    }

    fn set_done(path: &Path, line: usize, raw: &str, done: bool) -> Result<Change, Failure> {
        let task = TaskRef {
            line,
            raw: raw.to_owned(),
        };
        apply(&TaskEdit::Toggle {
            path: path.to_owned(),
            task,
            done,
        })
    }

    #[test]
    fn ticks_a_task_keeping_bom_and_line_endings() {
        let path = temp_note("bom.md", b"\xEF\xBB\xBF# Day\r\n- [ ] one\r\n- [ ] two\r\n");
        set_done(&path, 2, "- [ ] two", true).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"\xEF\xBB\xBF# Day\r\n- [ ] one\r\n- [x] two\r\n"
        );
    }

    #[test]
    fn refuses_when_the_line_changed_or_text_is_not_utf8() {
        let path = temp_note("changed.md", b"- [ ] edited meanwhile\n");
        let refused = set_done(&path, 0, "- [ ] original", true).unwrap_err();
        assert!(
            refused.summary.starts_with("The note changed"),
            "{refused:?}"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"- [ ] edited meanwhile\n");

        let path = temp_note("latin1.md", b"- [ ] caf\xE9\n");
        let refused = set_done(&path, 0, "- [ ] caf\u{e9}", true).unwrap_err();
        assert!(refused.summary.contains("UTF-8"), "{refused:?}");
        assert_eq!(std::fs::read(&path).unwrap(), b"- [ ] caf\xE9\n");
    }

    #[test]
    fn adds_and_deletes_keeping_the_bom() {
        let path = temp_note("add.md", b"\xEF\xBB\xBF- [ ] one\n");
        let change = apply(&TaskEdit::Add {
            path: path.clone(),
            placement: Placement::End,
            text: "two".into(),
        })
        .unwrap();
        assert_eq!(change.notes[0].after, "- [ ] one\n- [ ] two\n");
        apply(&TaskEdit::Delete {
            path: path.clone(),
            task: task(&path, "one"),
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"\xEF\xBB\xBF- [ ] two\n");
    }

    #[test]
    fn moves_between_notes() {
        let day = temp_note("move-day.md", b"- [ ] A\n\t- [ ] A1\n- [ ] B\n");
        let week = temp_note("move-week.md", b"- [ ] W\n");
        let edit = TaskEdit::Move {
            from: day.clone(),
            task: task(&day, "A"),
            to: week.clone(),
            placement: Placement::After(task(&week, "W")),
        };
        apply(&edit).unwrap();
        assert_eq!(std::fs::read(&day).unwrap(), b"- [ ] B\n");
        assert_eq!(
            std::fs::read(&week).unwrap(),
            b"- [ ] W\n- [ ] A\n\t- [ ] A1\n"
        );
        // The same request again finds the task gone and writes nothing.
        assert!(apply(&edit).is_err());
        assert_eq!(std::fs::read(&day).unwrap(), b"- [ ] B\n");
    }

    #[test]
    fn carries_open_tasks_forward_once() {
        let day = temp_note("carry-day.md", b"\xEF\xBB\xBF- [ ] A\n- [x] B\n");
        let week = day.with_file_name("carry-week.md");
        let _ = std::fs::remove_file(&week);
        let create = || std::fs::write(&week, "# Week\n");
        assert_eq!(carry_forward(&day, &week, create).unwrap(), 1);
        assert_eq!(
            std::fs::read(&day).unwrap(),
            b"\xEF\xBB\xBF- [>] A\n- [x] B\n"
        );
        assert_eq!(std::fs::read(&week).unwrap(), b"# Week\n- [ ] A\n");
        // Nothing left to carry: the next note is not touched or created.
        let untouched = || -> std::io::Result<()> { panic!("nothing to create") };
        assert_eq!(carry_forward(&day, &week, untouched).unwrap(), 0);
        assert_eq!(std::fs::read(&week).unwrap(), b"# Week\n- [ ] A\n");
    }

    #[test]
    fn undoes_a_delete_keeping_the_bom() {
        let original = b"\xEF\xBB\xBF- [ ] A\r\n\t- [ ] A1\r\n- [ ] B\r\n";
        let path = temp_note("undo-delete.md", original);
        let change = apply(&TaskEdit::Delete {
            path: path.clone(),
            task: task(&path, "A"),
        })
        .unwrap();
        let undone = undo(&change).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(
            undone.notes[0].after,
            "- [ ] A\r\n\t- [ ] A1\r\n- [ ] B\r\n"
        );
        // Undoing the undo redoes it.
        undo(&undone).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"\xEF\xBB\xBF- [ ] B\r\n");
    }

    #[test]
    fn undoes_a_move_between_notes() {
        let day = temp_note("undo-day.md", b"- [ ] A\n- [ ] B\n");
        let week = temp_note("undo-week.md", b"- [ ] W\n");
        let change = apply(&TaskEdit::Move {
            from: day.clone(),
            task: task(&day, "A"),
            to: week.clone(),
            placement: Placement::End,
        })
        .unwrap();
        let undone = undo(&change).unwrap();
        assert_eq!(std::fs::read(&day).unwrap(), b"- [ ] A\n- [ ] B\n");
        assert_eq!(std::fs::read(&week).unwrap(), b"- [ ] W\n");
        // Restored in reverse order: the old note first.
        assert_eq!(undone.notes[0].path, day);
    }

    #[test]
    fn undoing_a_move_deletes_the_note_made_for_it() {
        let day = temp_note("undo-created-day.md", b"- [ ] A\n- [ ] B\n");
        // As if created from a template just before the move.
        let month = temp_note("undo-created-month.md", b"# Month\n");
        let mut change = apply(&TaskEdit::Move {
            from: day.clone(),
            task: task(&day, "A"),
            to: month.clone(),
            placement: Placement::End,
        })
        .unwrap();
        change.created(&month);
        let undone = undo(&change).unwrap();
        assert!(!month.exists());
        assert_eq!(std::fs::read(&day).unwrap(), b"- [ ] A\n- [ ] B\n");
        assert_eq!(undone.notes.len(), 1);
    }

    #[test]
    fn a_created_note_changed_since_is_kept() {
        let day = temp_note("undo-kept-day.md", b"- [ ] A\n");
        let month = temp_note("undo-kept-month.md", b"");
        let mut change = apply(&TaskEdit::Move {
            from: day.clone(),
            task: task(&day, "A"),
            to: month.clone(),
            placement: Placement::End,
        })
        .unwrap();
        change.created(&month);
        std::fs::write(&month, b"- [ ] A\n- [ ] typed in Obsidian\n").unwrap();
        assert!(undo(&change).is_err());
        assert!(month.exists());
    }

    #[test]
    fn refuses_to_undo_after_the_note_changed() {
        let day = temp_note("undo-changed-day.md", b"- [ ] A\n- [ ] B\n");
        let week = temp_note("undo-changed-week.md", b"- [ ] W\n");
        let change = apply(&TaskEdit::Move {
            from: day.clone(),
            task: task(&day, "A"),
            to: week.clone(),
            placement: Placement::End,
        })
        .unwrap();
        // Edited elsewhere meanwhile: neither note is touched.
        std::fs::write(&day, b"- [ ] B\n- [ ] typed in Obsidian\n").unwrap();
        let refused = undo(&change).unwrap_err();
        assert!(refused.summary.contains("cannot be undone"), "{refused:?}");
        assert_eq!(
            std::fs::read(&day).unwrap(),
            b"- [ ] B\n- [ ] typed in Obsidian\n"
        );
        assert_eq!(std::fs::read(&week).unwrap(), b"- [ ] W\n- [ ] A\n");
    }
}
