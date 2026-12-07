//! Ticking and unticking tasks in a note from the task panel (plan.md 6.8).

use std::path::Path;
use tasuki_core::tasks::set_task_done;

const BOM: &[u8] = b"\xEF\xBB\xBF";

/// Marks the task on `line` of `path` done or open, changing only its
/// checkbox. The file is re-read first; if the line is no longer exactly
/// `expected_raw` (the note was edited meanwhile), nothing is written.
pub fn set_done(path: &Path, line: usize, expected_raw: &str, done: bool) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|error| format!("could not read it: {error}"))?;
    let (bom, body) = match bytes.strip_prefix(BOM) {
        Some(body) => (true, body),
        None => (false, bytes.as_slice()),
    };
    // Rewriting text that is not valid UTF-8 would damage it.
    let content = std::str::from_utf8(body)
        .map_err(|_| "it is not UTF-8 text, so it was left alone".to_owned())?;
    let updated = set_task_done(content, line, expected_raw, done).map_err(|error| {
        format!("it changed since it was read ({error:?}); nothing was written")
    })?;
    let mut out = Vec::with_capacity(updated.len() + BOM.len());
    if bom {
        out.extend_from_slice(BOM);
    }
    out.extend_from_slice(updated.as_bytes());
    // Written in place (not replaced) so editors watching the file see an
    // ordinary change.
    std::fs::write(path, out).map_err(|error| format!("could not write it: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_note(name: &str, content: &[u8]) -> std::path::PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp/test-task-write");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        path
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
        assert!(set_done(&path, 0, "- [ ] original", true).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"- [ ] edited meanwhile\n");

        let path = temp_note("latin1.md", b"- [ ] caf\xE9\n");
        assert!(set_done(&path, 0, "- [ ] caf\u{e9}", true).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"- [ ] caf\xE9\n");
    }
}
