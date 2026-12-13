//! Obsidian URIs for opening notes (plan.md 6.6).
//!
//! From Obsidian's URI documentation (obsidian.md/help/uri): values must be
//! URI-encoded, with `/` as `%2F` and spaces as `%20`; `open` takes an
//! absolute `path`; `daily` creates or opens today's daily note and needs the
//! Daily notes core plugin.

use std::path::Path;

/// Percent-encodes everything except RFC 3986's unreserved characters, so
/// `/`, `:`, spaces and non-ASCII text are all encoded.
pub fn encode_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `obsidian://open?path=...` for a note's absolute path. Backslashes become
/// `/`, as in the original.
///
/// Behaviour from: original ObsidianLauncher.OpenNoteInObsidian.
pub fn open_uri(note: &Path) -> String {
    let path = note.to_string_lossy().replace('\\', "/");
    format!("obsidian://open?path={}", encode_component(&path))
}

/// `obsidian://daily?vault=...`: Obsidian opens today's daily note,
/// creating it with the user's own template and plugins if it is missing.
/// Only works with the Daily notes core plugin on (see
/// [`daily_notes_enabled`]).
pub fn daily_uri(vault_name: &str) -> String {
    format!("obsidian://daily?vault={}", encode_component(vault_name))
}

/// Where a vault lists its core plugins, relative to the vault folder.
pub const CORE_PLUGINS_FILE: &str = ".obsidian/core-plugins.json";

/// Whether the Daily notes core plugin is on, from the vault's
/// [`CORE_PLUGINS_FILE`]. Without it, `obsidian://daily` does nothing (for
/// example in vaults using the Periodic Notes community plugin instead).
/// Obsidian has written the file two ways: an object of plugin ids to
/// on/off, and (older versions) an array of the ids that are on. Anything
/// else counts as off.
pub fn daily_notes_enabled(core_plugins: &str) -> bool {
    const ID: &str = "daily-notes";
    match serde_json::from_str::<serde_json::Value>(core_plugins) {
        Ok(serde_json::Value::Object(plugins)) => {
            plugins.get(ID).and_then(serde_json::Value::as_bool) == Some(true)
        }
        Ok(serde_json::Value::Array(enabled)) => enabled.iter().any(|id| id.as_str() == Some(ID)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_reserved_and_non_ascii() {
        assert_eq!(encode_component("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(encode_component("my vault/x"), "my%20vault%2Fx");
        assert_eq!(encode_component("C:&?#+%"), "C%3A%26%3F%23%2B%25");
        assert_eq!(encode_component("襷"), "%E8%A5%B7");
    }

    #[test]
    fn builds_uris() {
        assert_eq!(
            open_uri(Path::new(r"D:\Notes\Daily\2026-12-07.md")),
            "obsidian://open?path=D%3A%2FNotes%2FDaily%2F2026-12-07.md"
        );
        assert_eq!(daily_uri("My Notes"), "obsidian://daily?vault=My%20Notes");
    }

    #[test]
    fn reads_whether_daily_notes_is_on() {
        // Current format: ids to on/off.
        assert!(daily_notes_enabled(
            r#"{"file-explorer": true, "daily-notes": true}"#
        ));
        assert!(!daily_notes_enabled(
            r#"{"file-explorer": true, "daily-notes": false}"#
        ));
        assert!(!daily_notes_enabled(r#"{"file-explorer": true}"#));
        // Older format: the ids that are on.
        assert!(daily_notes_enabled(r#"["file-explorer", "daily-notes"]"#));
        assert!(!daily_notes_enabled(r#"["file-explorer"]"#));
        // Unreadable: treated as off, so Tasuki creates the note itself.
        assert!(!daily_notes_enabled("not json"));
        assert!(!daily_notes_enabled(r#"{"daily-notes": "yes"}"#));
    }
}
